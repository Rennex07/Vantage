use crate::render_backend::SceneRenderer;
#[cfg(feature = "native-vulkan")]
use crate::render_backend::SceneTexture;
#[cfg(not(feature = "native-vulkan"))]
use smithay::backend::egl::{EGLContext, EGLDisplay};
#[cfg(feature = "native-vulkan")]
use smithay::{
    backend::{
        allocator::{
            Buffer, Modifier,
            dmabuf::{Dmabuf, DmabufSyncFlags},
        },
        renderer::{ExportMem, Offscreen, Texture},
    },
    reexports::rustix::{
        fs::{SeekFrom, seek},
        mm::{MapFlags, ProtFlags, mmap, munmap},
    },
    utils::Rectangle,
};
#[cfg(feature = "native-vulkan")]
use std::os::fd::AsFd;
use std::{
    cmp::Reverse,
    error::Error,
    io,
    os::unix::net::UnixStream,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

use signal_hook::{
    consts::{SIGINT, SIGTERM},
    low_level::pipe,
};
use smithay::{
    backend::{
        allocator::{
            Format, Fourcc,
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
        },
        drm::{
            DrmDevice, DrmDeviceFd, DrmDeviceNotifier, DrmEvent, DrmEventTime, GbmBufferedSurface,
        },
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        renderer::Bind,
        session::{
            Event as SessionEvent, Session,
            libseat::{LibSeatSession, LibSeatSessionNotifier},
        },
        udev::{all_gpus, primary_gpu},
    },
    output::{Mode, PhysicalProperties, Subpixel},
    reexports::{
        calloop::{
            Dispatcher, EventLoop, Interest, Mode as PollMode, PostAction,
            generic::Generic,
            timer::{TimeoutAction, Timer},
        },
        drm::control::{Device, Mode as DrmMode, ModeTypeFlags, connector, crtc},
        input::{Device as InputDevice, Libinput},
        rustix::fs::OFlags,
    },
    utils::DeviceFd,
};

use crate::{
    display_control::{self, ModeKey, Request},
    frame_metrics::FrameMetrics,
    graphics::Profile,
    session::{NativeDamage, Scene, Server},
    shell::launch,
    wayland::{Shortcut, State},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Scanout = GbmBufferedSurface<GbmAllocator<DrmDeviceFd>, ()>;

fn lightdm_authenticated() -> bool {
    // LightDM records automatic sign-ins as lightdm-autologin instead.
    Command::new("/usr/bin/loginctl")
        .args(["show-session", "self", "--property=Service", "--value"])
        .output()
        .is_ok_and(|output| output.status.success() && output.stdout == b"lightdm\n")
}

fn wait_for_seat(
    session: &LibSeatSession,
    notifier: LibSeatSessionNotifier,
) -> Result<LibSeatSessionNotifier> {
    if session.is_active() {
        return Ok(notifier);
    }
    // LightDM may spawn the compositor before switching away from the greeter VT.
    let mut events = EventLoop::try_new()?;
    let handle = events.handle();
    let dispatcher = Dispatcher::new(notifier, |_, _, _: &mut ()| ());
    let token = handle.register_dispatcher(dispatcher.clone())?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !session.is_active() {
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            return Err("Start Vantage from an active local TTY login".into());
        };
        events.dispatch(remaining, &mut ())?;
    }
    handle.remove(token);
    Ok(dispatcher.into_source_inner())
}

fn configure_touchpad(mut device: InputDevice) {
    if device.config_tap_finger_count() == 0 {
        return;
    }
    let results = [
        device.config_tap_set_enabled(true),
        if device.config_dwt_is_available() {
            device.config_dwt_set_enabled(true)
        } else {
            Ok(())
        },
        if device.config_scroll_has_natural_scroll() {
            device.config_scroll_set_natural_scroll_enabled(true)
        } else {
            Ok(())
        },
    ];
    if results.iter().any(|result| result.is_err()) {
        eprintln!("Could not apply all touchpad defaults to {}", device.name());
    }
}

pub fn run() -> Result<()> {
    let requested_size = match std::env::var("VANTAGE_DISPLAY_SIZE") {
        Ok(value) => parse_display_size(&value).or_else(|| {
            eprintln!("Ignoring invalid VANTAGE_DISPLAY_SIZE: expected WIDTHxHEIGHT");
            None
        }),
        Err(std::env::VarError::NotPresent) => None,
        Err(std::env::VarError::NotUnicode(_)) => {
            eprintln!("Ignoring invalid VANTAGE_DISPLAY_SIZE: expected WIDTHxHEIGHT");
            None
        }
    };
    let (mut session, session_events) = LibSeatSession::new()?;
    let session_events = wait_for_seat(&session, session_events)?;
    let seat = session.seat();
    let mut outputs = all_gpus(&seat)?;
    if let Some(primary) = primary_gpu(&seat)?
        && let Some(index) = outputs.iter().position(|path| *path == primary)
    {
        outputs.swap(0, index);
    }
    let (kms, drm_events) = outputs
        .iter()
        .find_map(|path| match Kms::open(&mut session, path, requested_size) {
            Ok(output) => Some(output),
            Err(error) => {
                eprintln!("Could not use {}: {error}", path.display());
                None
            }
        })
        .ok_or("No DRM device with a usable connected output on the active seat")?;

    if let Some((width, height)) = requested_size
        && kms.mode.size() != (width, height)
    {
        eprintln!("Could not use requested display size {width}x{height}; using a fallback mode");
    }

    let mut input = Libinput::new_with_udev(LibinputSessionInterface::from(session.clone()));
    input
        .udev_assign_seat(&seat)
        .map_err(|()| io::Error::other("Could not assign libinput seat"))?;

    let mut event_loop = EventLoop::<Native>::try_new()?;
    let handle = event_loop.handle();
    let mut server = Server::new(&handle)?;
    let mut state = State::with_output(
        &server.handle(),
        kms.name.clone(),
        kms.properties(),
        kms.mode.into(),
    )?;
    state.advertise_dmabuf(&kms.renderer);
    state.native_session = true;
    let authenticated = lightdm_authenticated();
    if !authenticated {
        state.start_boot_locker()?;
    }
    let (feedback, events) = smithay::reexports::calloop::channel::channel();
    handle.insert_source(events, |event, _, native| {
        if let smithay::reexports::calloop::channel::Event::Msg(event) = event {
            native.state.control_feedback(event);
        }
    })?;
    state.controls = Some(crate::system_controls::Controls::start(feedback));
    match crate::notification_bus::Service::start(state.notifications.clone()) {
        Ok(service) => {
            state.notifications_available = true;
            let interval = std::time::Duration::from_millis(80);
            handle.insert_source(Timer::from_duration(interval), move |_, _, native| {
                let state = &mut native.state;
                let now = Instant::now();
                let private = state.notifications_private(now);
                let privacy_changed = state.notifications.borrow_mut().set_private(private);
                let changed = service.dispatch(&state.notifications, now);
                let fading = !state.reduced_feedback()
                    && state
                        .notifications
                        .borrow()
                        .banner_times()
                        .is_some_and(|(_, end)| {
                            end.saturating_duration_since(now) <= Duration::from_millis(180)
                        });
                if (changed || privacy_changed || fading) && !private {
                    state.redraw = true;
                }
                TimeoutAction::ToDuration(interval)
            })?;
        }
        Err(error) => eprintln!("Notifications unavailable: {error}"),
    }
    let x11 = match crate::desktop::x11::X11::start(&server.socket) {
        Ok(x11) => Some(x11),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => {
            eprintln!("Could not start Xwayland: {error}");
            None
        }
    };
    let _services = crate::desktop::Services::start(&server.socket, x11.as_ref());
    let metrics = FrameMetrics::new("native DRM", Some(Mode::from(kms.mode).refresh));
    let display_control = match display_control::Server::new(&server.socket) {
        Ok(control) => Some(control),
        Err(error) => {
            eprintln!("Live display controls unavailable: {error}");
            None
        }
    };
    let mut native = Native {
        kms,
        state,
        session,
        input: input.clone(),
        metrics,
        vt_deadline: None,
        pending_flip: false,
        pending_lock_frame: false,
        display_control,
        mode_preview: None,
        mode_preview_presented: false,
        automatic_preview: false,
        last_mode_probe: Instant::now(),
        x11,
        error: None,
    };
    #[cfg(feature = "native-vulkan")]
    native.kms.renderer.install_completion_wakeup(&handle)?;
    native.publish_display("Choose a supported display mode.");
    let mut first_run =
        (authenticated && crate::preferences::first_run_pending()).then(|| server.socket.clone());
    let display_interval = std::time::Duration::from_millis(200);
    handle.insert_source(
        Timer::from_duration(display_interval),
        move |_, _, native| {
            if let Err(error) = native.update_display() {
                native.error = Some(error);
            }
            TimeoutAction::ToDuration(display_interval)
        },
    )?;
    handle.insert_source(drm_events, move |event, metadata, native| match event {
        DrmEvent::VBlank(crtc) if crtc == native.kms.scanout.crtc() && native.pending_flip => {
            native.pending_flip = false;
            match native.kms.scanout.frame_submitted() {
                Ok(Some(())) => {
                    if native.mode_preview.is_some()
                        && native.kms.scanout.current_mode() == native.kms.mode
                    {
                        native.mode_preview_presented = true;
                        if native.automatic_preview {
                            native.mode_preview = None;
                            native.mode_preview_presented = false;
                            native.automatic_preview = false;
                            native.publish_display("Virtual display size updated.");
                        }
                    }
                    let now = Instant::now();
                    let monotonic_now: std::time::Duration =
                        smithay::utils::Clock::<smithay::utils::Monotonic>::new()
                            .now()
                            .into();
                    let flip = metadata.as_ref().and_then(|m| match &m.time {
                        DrmEventTime::Monotonic(stamp)
                            if !stamp.is_zero() && *stamp <= monotonic_now =>
                        {
                            Some(*stamp)
                        }
                        _ => None,
                    });
                    let presented = flip
                        .and_then(|stamp| now.checked_sub(monotonic_now - stamp))
                        .unwrap_or(now);
                    native
                        .state
                        .frame_presented(presented, native.pending_lock_frame, flip);
                    native
                        .metrics
                        .presented(metadata.as_ref().map(|m| m.sequence), flip);
                    if !native.state.lock_active()
                        && let Some(socket) = first_run.take()
                        && let Err(error) = crate::desktop::Tool::FirstRun.open(&socket)
                    {
                        eprintln!("Could not open first-run setup: {error}");
                    }
                }
                Ok(None) => native.metrics.cancel_pending(),
                Err(error) => native.error = Some(error.into()),
            }
        }
        DrmEvent::Error(error) => native.error = Some(error.into()),
        _ => (),
    })?;
    handle.insert_source(session_events, |event, _, native| {
        if let Err(error) = native.session_event(event) {
            native.error = Some(error);
        }
    })?;
    let socket = server.socket.clone();
    let app_exits = server.app_exits.clone();
    let (power, power_events) = smithay::reexports::calloop::channel::channel();
    handle.insert_source(power_events, |event, _, native| {
        if let smithay::reexports::calloop::channel::Event::Msg(()) = event
            && native.session.is_active()
            && !native.state.lock_active()
        {
            native.state.status_panel = crate::shell::status::Panel::Power;
            native.state.redraw = true;
        }
    })?;
    handle.insert_source(LibinputInputBackend::new(input), move |event, _, native| {
        if let smithay::backend::input::InputEvent::DeviceAdded { device } = &event {
            configure_touchpad(device.clone());
        }
        if !native.session.is_active() {
            return;
        }
        let mut vt = None;
        let x11 = native.x11.as_ref();
        native.state.input(
            event,
            (
                |app, started| launch::open(app, started, &socket, &app_exits, x11),
                |tool: crate::desktop::Tool| tool.open_with_x11(&socket, x11, Some(power.clone())),
            ),
            Some(&mut |shortcut| match shortcut {
                Shortcut::SwitchVt(number) => vt = Some(number),
            }),
        );
        if let Some(vt) = vt {
            match native.session.change_vt(vt) {
                // DRM ownership can be revoked before libseat delivers PauseSession.
                // A request for the current VT may produce no event at all.
                Ok(()) => native.vt_deadline = Some(Instant::now() + Duration::from_millis(500)),
                Err(error) => eprintln!("Could not switch to VT {vt}: {error}"),
            }
        }
    })?;
    let (exit_reader, exit_writer) = UnixStream::pair()?;
    pipe::register(SIGINT, exit_writer.try_clone()?)?;
    pipe::register(SIGTERM, exit_writer)?;
    handle.insert_source(
        Generic::new(exit_reader, Interest::READ, PollMode::Level),
        |_, _, native| {
            native.state.closed = true;
            Ok(PostAction::Remove)
        },
    )?;

    println!(
        "Vantage on {seat}, {} {} at {:.2} Hz ({}), {} logical CPUs available",
        native.kms.name,
        native.kms.mode.name().to_string_lossy(),
        f64::from(Mode::from(native.kms.mode).refresh) / 1000.0,
        native.kms.renderer_name,
        std::thread::available_parallelism().map_or(1, |count| count.get()),
    );
    println!("WAYLAND_DISPLAY={}", server.socket.to_string_lossy());
    let mut effects_status = crate::graphics::EffectsStatus::new(&server.socket);
    while !native.state.closed {
        if let Some(error) = native.error.take() {
            return Err(error);
        }
        server.dispatch(&mut native.state)?;
        #[cfg(feature = "native-vulkan")]
        native.kms.renderer.poll_preparation()?;
        native
            .state
            .import_pending_dmabufs(&mut native.kms.renderer);
        server.flush()?;
        if let Some(deadline) = native.vt_deadline {
            if let Some(wait) = deadline.checked_duration_since(Instant::now()) {
                event_loop.dispatch(Some(wait), &mut native)?;
                continue;
            }
            native.vt_deadline = None;
        }
        native.state.tick_controls(Instant::now());
        let animating = native.kms.scene.is_animating(&native.state);
        let wallpaper_due = native
            .kms
            .scene
            .wallpaper_wait(&native.state, Instant::now())
            .is_some_and(|wait| wait.is_zero());
        if !native.pending_flip {
            native
                .metrics
                .animation_frame(animating && native.session.is_active());
        }
        if native.session.is_active()
            && !native.pending_flip
            && (native.state.redraw || native.state.cursor_redraw || animating || wallpaper_due)
        {
            let cursor_only =
                native.state.cursor_redraw && !native.state.redraw && !animating && !wallpaper_due;
            native.state.redraw = false;
            native.state.cursor_redraw = false;
            native.pending_lock_frame = native.state.lock_active();
            match native.kms.draw(
                &mut native.state,
                &mut native.metrics,
                cursor_only,
                animating,
            ) {
                Ok(()) => {
                    native.pending_flip = true;
                    effects_status
                        .publish(native.kms.scene.effects_status(), native.state.appearance);
                }

                #[cfg(feature = "native-vulkan")]
                Err(error)
                    if error
                        .downcast_ref::<smithay_renderer_vulkan::NativeError>()
                        .is_some_and(
                            smithay_renderer_vulkan::NativeRenderer::is_render_deferred,
                        ) =>
                {
                    // Asynchronous shader/format preparation and client producer fences may defer a frame.
                    // Do not queue an incomplete buffer or treat normal backpressure as a fatal error.
                    native.state.redraw = true;
                }
                Err(error) if native.mode_preview.is_some() => {
                    eprintln!("Preview frame failed: {error}");
                    native.revert_display("Preview failed; restored previous mode.")?;
                }
                Err(error) => return Err(error),
            }
        }
        // Page flips pace animation and coalesce bursts of client or input activity.
        let wait = if native.session.is_active() && !native.pending_flip {
            native
                .kms
                .scene
                .wallpaper_wait(&native.state, Instant::now())
        } else {
            None
        };

        let wait = if native.session.is_active() && !native.pending_flip && native.state.redraw {
            Some(wait.map_or(Duration::from_millis(16), |w| {
                w.min(Duration::from_millis(16))
            }))
        } else {
            wait
        };
        let wait = wait
            .into_iter()
            .chain(
                native
                    .state
                    .control_deadline()
                    .map(|due| due.saturating_duration_since(Instant::now())),
            )
            .min();
        event_loop.dispatch(wait, &mut native)?;
    }
    Ok(())
}

struct Native {
    kms: Kms,
    state: State,
    session: LibSeatSession,
    input: Libinput,
    metrics: FrameMetrics,
    vt_deadline: Option<Instant>,
    pending_flip: bool,
    pending_lock_frame: bool,
    display_control: Option<display_control::Server>,
    mode_preview: Option<(DrmMode, Instant)>,
    mode_preview_presented: bool,
    automatic_preview: bool,
    last_mode_probe: Instant,
    x11: Option<crate::desktop::x11::X11>,
    error: Option<Box<dyn Error>>,
}

impl AsMut<State> for Native {
    fn as_mut(&mut self) -> &mut State {
        &mut self.state
    }
}

impl Native {
    fn publish_display(&self, notice: &str) {
        if let Some(control) = &self.display_control {
            let modes = self
                .kms
                .modes
                .iter()
                .copied()
                .map(mode_key)
                .collect::<Vec<_>>();
            if let Err(error) = control.publish(
                &modes,
                mode_key(self.kms.mode),
                self.mode_preview.is_some(),
                notice,
            ) {
                eprintln!("Could not publish display state: {error}");
            }
        }
    }
    fn change_display(&mut self, mode: DrmMode) -> Result<()> {
        self.kms.scene.invalidate_retained();
        self.kms.scene.invalidate_window_snapshots();
        self.kms.scanout.use_mode(mode)?;
        self.kms.mode = mode;
        let output = Mode::from(mode);
        self.state.resize_output(output.size, output.refresh);
        self.metrics = FrameMetrics::new("native DRM", Some(output.refresh));
        self.state.redraw = true;
        Ok(())
    }
    fn revert_display(&mut self, notice: &str) -> Result<()> {
        if let Some((mode, _)) = self.mode_preview {
            self.change_display(mode)?;
            self.mode_preview = None;
            self.mode_preview_presented = false;
            self.automatic_preview = false;
            self.publish_display(notice);
        }
        Ok(())
    }
    fn refresh_display_modes(&mut self) {
        let connector = match self.kms.drm.get_connector(self.kms.connector, true) {
            Ok(connector) if connector.state() == connector::State::Connected => connector,
            _ => return,
        };
        let mut modes = connector.modes().to_vec();
        if modes.is_empty() {
            return;
        }
        let preferred = modes
            .iter()
            .filter(|mode| mode.mode_type().contains(ModeTypeFlags::PREFERRED))
            .copied()
            .max_by_key(|mode| mode_priority((*mode).into(), true));
        modes.sort_by_key(|mode| Reverse(mode_key(*mode)));
        modes.dedup_by_key(|mode| mode_key(*mode));
        let preferred_changed = preferred != self.kms.preferred_mode;
        self.kms.preferred_mode = preferred;
        let changed = self.kms.modes != modes;
        self.kms.modes = modes;
        // Virtual display hosts can change the preferred mode when their
        // window is resized. Do not override a fixed startup size or a
        // manually selected mode merely because the list was refreshed.
        if preferred_changed
            && self.kms.follow_host_mode
            && let Some(mode) = preferred
            && mode != self.kms.mode
        {
            let previous = self.kms.mode;
            match self.change_display(mode) {
                Ok(()) => {
                    self.mode_preview = Some((
                        previous,
                        Instant::now() + Duration::from_secs(display_control::PREVIEW_SECONDS),
                    ));
                    self.mode_preview_presented = false;
                    self.automatic_preview = true;
                    self.publish_display("Applying virtual display size.");
                }
                Err(error) => {
                    eprintln!("Virtual display resize rejected: {error}");
                    self.publish_display("Virtual display resize rejected.");
                }
            }
        } else if changed {
            self.publish_display("Available display modes updated.");
        }
    }

    fn update_display(&mut self) -> Result<()> {
        if self.vt_deadline.is_some() || !self.session.is_active() || self.pending_flip {
            return Ok(());
        }
        let private = self.state.notifications_private(Instant::now());
        if !private
            && self.mode_preview.is_none()
            && self.last_mode_probe.elapsed() >= Duration::from_secs(1)
        {
            self.last_mode_probe = Instant::now();
            self.refresh_display_modes();
        }
        if self
            .mode_preview
            .is_some_and(|(_, deadline)| Instant::now() >= deadline || private)
        {
            self.revert_display("Previous mode restored.")?;
        }
        let Some(request) = self
            .display_control
            .as_ref()
            .and_then(|control| control.receive())
        else {
            return Ok(());
        };
        if private {
            return Ok(());
        }
        match request {
            Request::Preview(key) if self.mode_preview.is_none() => {
                let Some(mode) = self
                    .kms
                    .modes
                    .iter()
                    .copied()
                    .find(|mode| mode_key(*mode) == key)
                else {
                    self.publish_display("Unsupported display mode.");
                    return Ok(());
                };
                if mode == self.kms.mode {
                    self.publish_display("This mode is already selected.");
                    return Ok(());
                }
                let previous = self.kms.mode;
                match self.change_display(mode) {
                    Ok(()) => {
                        self.mode_preview_presented = false;
                        self.mode_preview = Some((
                            previous,
                            Instant::now()
                                + std::time::Duration::from_secs(display_control::PREVIEW_SECONDS),
                        ));
                        self.publish_display(
                            "Preview: keep this mode within 15 seconds, or it will revert.",
                        );
                    }
                    Err(error) => {
                        eprintln!("Mode rejected: {error}");
                        self.publish_display("Display mode change rejected.");
                    }
                }
            }
            Request::Keep
                if self.mode_preview.is_some()
                    && self.mode_preview_presented
                    && self.kms.scanout.current_mode() == self.kms.mode =>
            {
                self.mode_preview = None;
                self.mode_preview_presented = false;
                self.publish_display("Mode kept for this session.");
            }
            Request::Revert => self.revert_display("Previous mode restored.")?,
            _ => {}
        }
        Ok(())
    }
    fn session_event(&mut self, event: SessionEvent) -> Result<()> {
        self.vt_deadline = None;
        match event {
            SessionEvent::PauseSession => {
                self.mode_preview_presented = false;
                self.input.suspend();
                self.kms.drm.pause();
                self.state.host_focus(false);
            }
            SessionEvent::ActivateSession => {
                self.kms.drm.activate(true)?;
                // A page flip pending before the VT switch may never arrive.
                if self.pending_flip {
                    self.kms.scanout.frame_submitted()?;
                    self.pending_flip = false;
                    self.metrics.cancel_pending();
                }
                self.kms.scene.invalidate_retained();
                self.kms.scene.invalidate_window_snapshots();
                self.state.close_event = None;
                self.kms.scanout.reset_buffers();
                self.input
                    .resume()
                    .map_err(|()| io::Error::other("Could not resume libinput"))?;
                self.state.host_focus(true);
                self.state.redraw = true;
            }
        }
        Ok(())
    }
}

struct Kms {
    scanout: Scanout,
    scene: Scene,
    renderer: SceneRenderer,
    drm: DrmDevice,
    mode: DrmMode,
    modes: Vec<DrmMode>,
    connector: connector::Handle,
    preferred_mode: Option<DrmMode>,
    follow_host_mode: bool,
    name: String,
    dimensions: (i32, i32),
    renderer_name: String,
    #[cfg(feature = "native-vulkan")]
    copy_scanout: Option<CopyScanout>,
}

#[cfg(feature = "native-vulkan")]
#[derive(Default)]
struct CopyScanout {
    texture: Option<SceneTexture>,
}

#[cfg(feature = "native-vulkan")]
impl CopyScanout {
    fn write_frame(
        drm: &DrmDeviceFd,
        renderer: &mut SceneRenderer,
        texture: &SceneTexture,
        buffer: &Dmabuf,
    ) -> Result<()> {
        let format = buffer.format().code;
        let size = texture.size();
        let mapping = renderer.copy_texture(texture, Rectangle::from_size(size), format)?;
        let pixels = renderer.map_texture(&mapping)?;
        let stride = buffer.strides().next().ok_or("Missing scanout stride")? as usize;
        let row_size = size.w as usize * 4;
        let height = size.h as usize;
        let plane = buffer.handles().next().ok_or("Missing scanout plane")?;
        let plane_offset = buffer.offsets().next().ok_or("Missing scanout offset")? as usize;
        let length = plane_offset + stride * height;
        if buffer.num_planes() != 1
            || stride < row_size
            || seek(plane, SeekFrom::End(0))? < length as u64
            || pixels.len() != row_size * height
        {
            return Err("Invalid linear scanout buffer layout".into());
        }
        // GBM allocated the buffer on this DRM file. PRIME looks up the
        // existing handle, which is still owned by the GBM swapchain.
        let handle = drm.prime_fd_to_buffer(plane)?;
        // GBM can export a read-only DMA-BUF. Map its backing object through
        // the DRM device, which has write access to the scanout buffer.
        let mapping = drm_ffi::mode::dumbbuffer::map(drm.as_fd(), handle.into(), 0, 0)?;
        buffer.sync_plane(0, DmabufSyncFlags::START | DmabufSyncFlags::WRITE)?;
        // SAFETY: The driver supplied this object's mapping offset on the DRM fd.
        let result = unsafe {
            mmap(
                std::ptr::null_mut(),
                length,
                ProtFlags::WRITE,
                MapFlags::SHARED,
                drm,
                mapping.offset,
            )
        };
        let address = match result {
            Ok(address) => address,
            Err(error) => {
                let _ = buffer.sync_plane(0, DmabufSyncFlags::END | DmabufSyncFlags::WRITE);
                return Err(error.into());
            }
        };
        // SAFETY: The swapchain reserves the buffer until it is handed to KMS.
        // The single-plane layout and mapping length cover each destination row.
        let output = unsafe {
            std::slice::from_raw_parts_mut(address.cast::<u8>().add(plane_offset), stride * height)
        };
        for (dst, src) in output
            .chunks_exact_mut(stride)
            .zip(pixels.chunks_exact(row_size))
        {
            dst[..row_size].copy_from_slice(src);
        }
        // SAFETY: The mapped slice is no longer in use.
        let unmapped = unsafe { munmap(address, length) };
        buffer.sync_plane(0, DmabufSyncFlags::END | DmabufSyncFlags::WRITE)?;
        unmapped?;
        Ok(())
    }
}

impl Kms {
    fn open(
        session: &mut LibSeatSession,
        path: &Path,
        requested_size: Option<(u16, u16)>,
    ) -> Result<(Self, DrmDeviceNotifier)> {
        let fd = session.open(path, OFlags::RDWR | OFlags::CLOEXEC | OFlags::NONBLOCK)?;
        let fd = DrmDeviceFd::new(DeviceFd::from(fd));
        let (mut drm, events) = DrmDevice::new(fd.clone(), false)?;
        let gbm = GbmDevice::new(fd)?;

        let driver = crate::graphics::drm_driver(path).unwrap_or_else(|| "unknown".into());
        let virtual_display = crate::graphics::virtual_display_driver(&driver);
        #[cfg(feature = "native-vulkan")]
        let (mut renderer, renderer_name, copy_scanout) = {
            use smithay::backend::drm::DrmNode;
            use smithay_renderer_vulkan::VulkanRenderer;
            let node = DrmNode::from_path(path)?;
            let mut vulkan = VulkanRenderer::new();
            let copy_scanout = match vulkan.init_from_drm_node(Some(&node)) {
                Ok(()) => false,
                Err(error) => {
                    // Without a matching Vulkan device, render on any Vulkan device
                    // (usually llvmpipe) and copy frames to the display.
                    eprintln!(
                        "{driver} display has no usable direct Vulkan rendering ({error}); using copied scanout"
                    );
                    vulkan.init_from_drm_node(None)?;
                    true
                }
            };
            let name = format!("Vulkan: {}", vulkan.info.device_name);
            let mut renderer = SceneRenderer::new(vulkan)?;
            if copy_scanout {
                renderer.set_completion_export_required(false);
            }
            (renderer, name, copy_scanout.then(CopyScanout::default))
        };
        #[cfg(not(feature = "native-vulkan"))]
        let (mut renderer, renderer_name) = {
            // The EGL display retains the GBM device. This thread owns its GL context.
            let display = unsafe { EGLDisplay::new(gbm.clone())? };
            let context = EGLContext::new(&display)?;
            let mut renderer = unsafe { SceneRenderer::new(context)? };
            let name = crate::render_backend::renderer_name(&mut renderer)?;
            (renderer, format!("GLES: {name}"))
        };
        let profile = Profile::from_environment();
        let safe_graphics = profile.safe(&driver, &renderer_name);
        let software_renderer = Profile::Auto.safe("", &renderer_name);
        let scene = Scene::new(&mut renderer, true, safe_graphics, software_renderer)?;

        let colors = [Fourcc::Xrgb8888, Fourcc::Argb8888];
        #[cfg(feature = "native-vulkan")]
        let copying = copy_scanout.is_some();
        #[cfg(not(feature = "native-vulkan"))]
        let copying = false;
        let mut gbm_flags = GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT;
        if copying {
            gbm_flags |= GbmBufferFlags::LINEAR;
        }
        #[cfg(feature = "native-vulkan")]
        let formats: Vec<Format> = if copying {
            colors
                .into_iter()
                .map(|code| Format {
                    code,
                    modifier: Modifier::Linear,
                })
                .collect()
        } else {
            <SceneRenderer as Bind<Dmabuf>>::supported_formats(&renderer)
                .ok_or("Vulkan renderer did not advertise DMA-BUF render targets")?
                .iter()
                .copied()
                .collect()
        };
        #[cfg(not(feature = "native-vulkan"))]
        let formats: Vec<Format> = renderer
            .egl_context()
            .display()
            .dmabuf_render_formats()
            .iter()
            .copied()
            .collect();
        let mut failure = None;
        for (connector, crtc, mode) in connected_outputs(&drm, requested_size)? {
            let surface = match drm.create_surface(crtc, mode, &[connector.handle()]) {
                Ok(surface) => surface,
                Err(error) => {
                    failure = Some(Box::new(error) as Box<dyn Error>);
                    continue;
                }
            };
            let allocator = GbmAllocator::new(gbm.clone(), gbm_flags);
            match GbmBufferedSurface::new(surface, allocator, &colors, formats.iter().copied()) {
                Ok(scanout) => {
                    let name = format!(
                        "{}-{}",
                        connector.interface().as_str(),
                        connector.interface_id()
                    );
                    let dimensions = connector
                        .size()
                        .filter(|_| !virtual_display)
                        .map_or((0, 0), |(w, h)| (w as i32, h as i32));
                    println!("DRM device: {}", path.display());
                    println!(
                        "DRM driver: {driver}; graphics profile: {profile:?} (safe effects: {safe_graphics})"
                    );
                    return Ok((
                        Self {
                            scanout,
                            scene,
                            renderer,
                            drm,
                            mode,
                            connector: connector.handle(),
                            preferred_mode: connector
                                .modes()
                                .iter()
                                .filter(|mode| mode.mode_type().contains(ModeTypeFlags::PREFERRED))
                                .copied()
                                .max_by_key(|mode| mode_priority((*mode).into(), true)),
                            follow_host_mode: driver == "vmwgfx" && requested_size.is_none(),
                            modes: {
                                let mut modes = connector.modes().to_vec();
                                modes.sort_by_key(|mode| Reverse(mode_key(*mode)));
                                modes.dedup_by_key(|mode| mode_key(*mode));
                                modes
                            },
                            name,
                            dimensions,
                            renderer_name,
                            #[cfg(feature = "native-vulkan")]
                            copy_scanout,
                        },
                        events,
                    ));
                }
                Err(error) => failure = Some(Box::new(error)),
            }
        }
        Err(failure
            .unwrap_or_else(|| "No connected DRM connector with an available mode and CRTC".into()))
    }

    fn properties(&self) -> PhysicalProperties {
        PhysicalProperties {
            size: self.dimensions.into(),
            subpixel: Subpixel::Unknown,
            make: "Vantage".into(),
            model: self.name.clone(),
        }
    }

    fn draw(
        &mut self,
        state: &mut State,
        metrics: &mut FrameMetrics,
        cursor_only: bool,
        animating: bool,
    ) -> Result<()> {
        let start = metrics.start();
        let (mut buffer, age) = self.scanout.next_buffer()?;

        #[cfg(feature = "native-vulkan")]
        let copying = self.copy_scanout.is_some();
        #[cfg(not(feature = "native-vulkan"))]
        let copying = false;
        #[cfg(feature = "native-vulkan")]
        let format = {
            let format = if copying {
                Fourcc::Argb8888
            } else {
                buffer.format().code
            };
            self.renderer.prepare_output_format(format)?;
            self.renderer.begin_scene();
            format
        };
        let draw_start = metrics.start();
        let size = Mode::from(self.mode).size;
        #[cfg(feature = "native-vulkan")]
        let mut target = if let Some(copy) = &mut self.copy_scanout {
            let texture_size = (size.w, size.h).into();
            if copy
                .texture
                .as_ref()
                .is_none_or(|texture| texture.size() != texture_size)
            {
                copy.texture = Some(self.renderer.create_buffer(format, texture_size)?);
            }
            self.renderer.bind(copy.texture.as_mut().unwrap())?
        } else {
            self.renderer.bind(&mut buffer)?
        };
        #[cfg(not(feature = "native-vulkan"))]
        let mut target = self.renderer.bind(&mut buffer)?;
        let sync = self.scene.draw_native(
            state,
            &mut self.renderer,
            &mut target,
            size,
            NativeDamage {
                age: if copying { 0 } else { age },
                cursor_only,
                animating,
            },
        )?;
        drop(target);
        #[cfg(feature = "native-vulkan")]
        if self.renderer.scene_was_deferred() {
            return Err(smithay_renderer_vulkan::NativeError::Busy(
                smithay_renderer_vulkan::native::NativeBusy::ProducerFence,
            )
            .into());
        }
        let submit_start = metrics.start();
        #[cfg(feature = "native-vulkan")]
        let sync = if let Some(copy) = &self.copy_scanout {
            sync.wait()?;
            CopyScanout::write_frame(
                self.drm.device_fd(),
                &mut self.renderer,
                copy.texture.as_ref().unwrap(),
                &buffer,
            )?;
            None
        } else {
            Some(sync)
        };
        #[cfg(not(feature = "native-vulkan"))]
        let sync = Some(sync);
        self.scanout.queue_buffer(sync, None, ())?;
        metrics.submitted(start, draw_start, submit_start);
        Ok(())
    }
}

fn connected_outputs(
    drm: &DrmDevice,
    requested_size: Option<(u16, u16)>,
) -> Result<Vec<(connector::Info, crtc::Handle, DrmMode)>> {
    let resources = drm.resource_handles()?;
    let mut outputs = Vec::new();
    for &handle in resources.connectors() {
        let connector = drm.get_connector(handle, true)?;
        if connector.state() != connector::State::Connected || connector.modes().is_empty() {
            continue;
        }
        let current_crtc = connector
            .current_encoder()
            .and_then(|encoder| drm.get_encoder(encoder).ok())
            .and_then(|encoder| encoder.crtc());
        let mut crtcs = Vec::new();
        crtcs.extend(current_crtc);
        for encoder in connector.encoders() {
            if let Ok(encoder) = drm.get_encoder(*encoder) {
                for crtc in resources.filter_crtcs(encoder.possible_crtcs()) {
                    if !crtcs.contains(&crtc) {
                        crtcs.push(crtc);
                    }
                }
            }
        }
        let mut modes = connector.modes().to_vec();
        modes.sort_by_cached_key(|mode| {
            Reverse(mode_priority(
                (*mode).into(),
                mode.mode_type().contains(ModeTypeFlags::PREFERRED),
            ))
        });
        for mode in modes {
            for &crtc in &crtcs {
                outputs.push((connector.clone(), crtc, mode));
            }
        }
    }
    if let Some(size) = requested_size {
        // Keep the normal connector and mode order within each group.
        outputs.sort_by_key(|(_, _, mode)| mode.size() != size);
    }
    Ok(outputs)
}

fn mode_key(mode: DrmMode) -> ModeKey {
    let mode = Mode::from(mode);
    [mode.size.w, mode.size.h, mode.refresh]
}

fn parse_display_size(value: &str) -> Option<(u16, u16)> {
    let (width, height) = value.split_once('x')?;
    let size = (width.parse().ok()?, height.parse().ok()?);
    (size.0 > 0 && size.1 > 0).then_some(size)
}

fn mode_priority(mode: Mode, preferred: bool) -> (bool, i64, i32) {
    (
        preferred,
        i64::from(mode.size.w) * i64::from(mode.size.h),
        mode.refresh,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_size_requires_two_positive_dimensions() {
        assert_eq!(parse_display_size("1920x1080"), Some((1920, 1080)));
        for value in ["1920", "1920x0", "-1x1080", "1920x1080@60", "65536x1080"] {
            assert_eq!(parse_display_size(value), None, "{value}");
        }
    }
    #[test]
    fn preferred_modes_rank_before_larger_modes() {
        let large = Mode {
            size: (3840, 2160).into(),
            refresh: 60_000,
        };
        let small = Mode {
            size: (1920, 1080).into(),
            refresh: 144_000,
        };
        assert!(mode_priority(small, true) > mode_priority(large, false));
    }

    #[test]
    fn refresh_breaks_size_ties_and_preferred_takes_priority() {
        let slow = Mode {
            size: (1920, 1080).into(),
            refresh: 60_000,
        };
        let fast = Mode {
            size: (1920, 1080).into(),
            refresh: 144_000,
        };
        assert!(mode_priority(fast, false) > mode_priority(slow, false));
        assert!(mode_priority(fast, true) > mode_priority(fast, false));
    }
}
