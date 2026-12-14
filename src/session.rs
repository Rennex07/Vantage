use crate::render_backend::{
    FrameShaderExt, PixelProgram, RendererShaderExt, SceneError, SceneFrame, SceneRenderer,
    SceneTarget, SceneTexture, ShaderParameters, is_retryable,
};
use std::{
    error::Error,
    ffi::OsString,
    os::fd::AsFd,
    sync::Arc,
    time::{Duration, Instant},
};

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, Frame, Offscreen, Renderer, Texture,
            element::{
                Element, Id,
                utils::{Relocate, RelocateRenderElement},
            },
            gles::{Uniform, UniformName, UniformType},
            sync::SyncPoint,
            utils::draw_render_elements,
        },
    },
    input::pointer::CursorImageStatus,
    reexports::{
        calloop::{
            Interest, LoopHandle, Mode, PostAction,
            channel::{self, Sender},
            generic::Generic,
            timer::{TimeoutAction, Timer},
        },
        wayland_server::{Display, DisplayHandle},
    },
    utils::{Logical, Physical, Rectangle, Size, Transform},
    wayland::socket::ListeningSocketSource,
};

use crate::{
    palette::Mode as ColorMode,
    preferences::{Aod, Effects, WallpaperChoice, WallpaperMotion},
    shell::{
        dock::{Dock, DockFrame},
        glass::{FrostedWindow, Glass, GlassStyle},
        launch::{self, Target},
        lockscreen::LockScreen,
        notifications as notification_ui,
        status::{self, Panel, StatusBar},
        theme,
        timeline::{Animation, Ease, progress},
    },
    wallpaper::{self, Wallpaper},
    wayland::{ClientState, State, WindowScene, overview},
};

const LIVE_WALLPAPER_INTERVAL: Duration = Duration::from_millis(33);

type OverviewStyle = (crate::palette::Theme, usize, [usize; 3]);

pub struct Server {
    display: Display<State>,
    pub socket: OsString,
    pub app_exits: Sender<launch::Exit>,
}

impl Server {
    pub fn new<T: AsMut<State> + 'static>(
        handle: &LoopHandle<'_, T>,
    ) -> Result<Self, Box<dyn Error>> {
        let display = Display::<State>::new()?;
        let listener = ListeningSocketSource::new_auto()?;
        let socket = listener.socket_name().to_owned();
        let mut clients = display.handle();
        handle.insert_source(listener, move |stream, _, _| {
            if let Err(error) = clients.insert_client(stream, Arc::new(ClientState::default())) {
                eprintln!("Could not register Wayland client: {error}");
            }
        })?;
        let client_events = Generic::new(
            display.as_fd().try_clone_to_owned()?,
            Interest::READ,
            Mode::Level,
        );
        handle.insert_source(client_events, |_, _, data| {
            data.as_mut().pending_clients = true;
            Ok(PostAction::Continue)
        })?;
        let (app_exits, exit_events) = channel::channel();
        handle.insert_source(exit_events, |event, _, data| {
            if let channel::Event::Msg(exit) = event {
                data.as_mut().launch_exited(exit);
            }
        })?;
        let interval = Duration::from_secs(1);
        handle.insert_source(Timer::from_duration(interval), move |_, _, data| {
            data.as_mut().refresh_status();
            TimeoutAction::ToDuration(interval)
        })?;
        let preferences_interval = Duration::from_millis(220);
        handle.insert_source(
            Timer::from_duration(preferences_interval),
            move |_, _, data| {
                data.as_mut().refresh_preferences();
                TimeoutAction::ToDuration(preferences_interval)
            },
        )?;
        Ok(Self {
            display,
            socket,
            app_exits,
        })
    }

    pub fn handle(&self) -> DisplayHandle {
        self.display.handle()
    }

    pub fn dispatch(&mut self, state: &mut State) -> Result<(), Box<dyn Error>> {
        if std::mem::take(&mut state.pending_clients) {
            self.display.dispatch_clients(state)?;
        }
        Ok(())
    }

    pub fn flush(&mut self) -> Result<(), Box<dyn Error>> {
        self.display.flush_clients()?;
        Ok(())
    }
}

#[derive(Default)]
struct PanelMotion {
    visible: Panel,
    motion: Animation,
    switch: Animation,
    sliders: status::SliderMotion,
}

type AlertAppearance = (
    crate::palette::Theme,
    bool,
    Option<status::Action>,
    Option<status::Action>,
);
type AlertTexture = (u64, usize, AlertAppearance, SceneTexture);

impl PanelMotion {
    fn amount(&mut self, target: Panel, now: Instant, reduce_motion: bool) -> f64 {
        if target.open() {
            self.visible = target;
        }
        let duration = if reduce_motion {
            Duration::ZERO
        } else {
            status::SWITCH_DURATION
        };
        self.motion
            .retarget(f64::from(target.open()), now, duration, Ease::Out);
        self.motion.finish_frame(now);
        self.motion.value(now)
    }
}

// Only cursor-only frames use this fast path. The retained base excludes the
// cursor and is discarded on lock, modeset, animation or any uncertain draw.
#[derive(Default)]
struct CursorDamage {
    previous: std::collections::VecDeque<Option<Rectangle<i32, Physical>>>,
}
impl CursorDamage {
    fn regions(
        &self,
        age: u8,
        current: Option<Rectangle<i32, Physical>>,
        bounds: Rectangle<i32, Physical>,
    ) -> Vec<Rectangle<i32, Physical>> {
        let Some(old) = age
            .checked_sub(1)
            .and_then(|index| self.previous.get(index as usize))
        else {
            return vec![bounds];
        };
        [*old, current]
            .into_iter()
            .flatten()
            .filter_map(|rect| rect.intersection(bounds))
            .collect()
    }
    fn record(&mut self, current: Option<Rectangle<i32, Physical>>) {
        self.previous.push_front(current);
        self.previous.truncate(8);
    }
}

struct RetainedScene {
    base: SceneTexture,
    damage: CursorDamage,
}

// One bounded GPU-owned snapshot, never a client buffer or a composite
// containing other applications. A closing texture is not an input target.
struct CloseSnapshot {
    id: Id,
    workspace: usize,
    bounds: Rectangle<i32, Physical>,
    texture: SceneTexture,
    dependencies: Vec<(Id, u64, Rectangle<i32, Physical>)>,
    captured: Instant,
    theme: crate::palette::Theme,
}

struct ClosingWindow {
    snapshot: CloseSnapshot,
    started: Instant,
}

fn capture_closing_window(
    renderer: &mut SceneRenderer,
    windows: &WindowScene,
    bounds: Rectangle<i32, Physical>,
    reuse: Option<SceneTexture>,
    frost: Option<crate::palette::Theme>,
) -> Result<SceneTexture, Box<dyn Error>> {
    let candidate = windows
        .close_candidate
        .as_ref()
        .ok_or("Missing window snapshot candidate")?;
    let local = Rectangle::from_size(bounds.size);
    let mut texture = match reuse {
        Some(texture) if texture.size().w == bounds.size.w && texture.size().h == bounds.size.h => {
            texture
        }
        _ => renderer.create_buffer(Fourcc::Abgr8888, (bounds.size.w, bounds.size.h).into())?,
    };
    let elements: Vec<_> = windows.elements[..candidate.count]
        .iter()
        .map(|element| {
            RelocateRenderElement::from_element(
                element,
                (-bounds.loc.x, -bounds.loc.y),
                Relocate::Relative,
            )
        })
        .collect();
    {
        let mut target = renderer.bind(&mut texture)?;
        let mut frame = renderer.render(&mut target, bounds.size, Transform::Normal)?;
        frame.clear([0.0, 0.0, 0.0, 0.0].into(), &[local])?;
        // Frost is approximated by the current theme surface; do not bake
        // other applications or wallpaper into a snapshot.
        if let Some(theme) = frost {
            let (r, g, b) = theme.colors().surface;
            frame.draw_solid(local, &[local], [r as f32, g as f32, b as f32, 1.0].into())?;
        }
        draw_render_elements(&mut frame, 1.0, &elements, &[local])?;
        crate::render_backend::finish_offscreen(frame)?;
    }
    Ok(texture)
}

type DockMenuTexture = (
    Vec<String>,
    crate::palette::Theme,
    Size<i32, Physical>,
    Option<usize>,
    SceneTexture,
);

pub struct DrawGeometry {
    pub size: Size<i32, Physical>,
    pub transform: Transform,
    pub scale: f64,
}

pub struct NativeDamage {
    pub age: u8,
    pub cursor_only: bool,
    pub animating: bool,
}

pub struct Scene {
    wallpaper: Wallpaper,
    wallpaper_choices: (WallpaperChoice, WallpaperChoice),
    live_wallpaper_at: Option<Instant>,
    live_wallpaper_available: bool,
    retained: Option<RetainedScene>,
    close_snapshot: Option<CloseSnapshot>,
    closing: Option<ClosingWindow>,
    snapshot_failed: bool,
    snapshot_output: Option<Size<i32, Physical>>,
    glass: Option<Glass>,
    glass_failed: bool,
    lock_blur_failed: bool,
    dock: Dock,
    status: StatusBar,
    panel_motion: PanelMotion,
    overlay: crate::shell::overlay::Cache,
    snap_motion: Animation,
    fullscreen_motion: Animation,
    lockscreen: LockScreen,
    started: Instant,
    cursor: Option<SceneTexture>,
    launch_card: PixelProgram,
    notice: Option<(String, &'static str, SceneTexture)>,
    notification_panel: Option<AlertTexture>,
    notification_banner: Option<(u64, crate::palette::Theme, SceneTexture)>,
    dock_menu_texture: Option<DockMenuTexture>,
    label_theme: crate::palette::Theme,
    previous_bar: Option<(Size<i32, Physical>, SceneTexture)>,
    overview_labels: std::collections::HashMap<String, SceneTexture>,
    overview_controls: Option<(OverviewStyle, SceneTexture)>,
}

impl Scene {
    pub fn effects_status(&self) -> &'static str {
        if self.glass_failed {
            "failed"
        } else if self.glass.is_none() {
            "unavailable"
        } else {
            "available"
        }
    }
    pub fn new(
        renderer: &mut SceneRenderer,
        draw_cursor: bool,
        safe_graphics: bool,
        software_renderer: bool,
    ) -> Result<Self, Box<dyn Error>> {
        let live_wallpaper_available = !safe_graphics && !software_renderer;
        Ok(Self {
            wallpaper: Wallpaper::new(renderer)?,
            wallpaper_choices: Default::default(),
            live_wallpaper_at: None,
            live_wallpaper_available,
            retained: None,
            close_snapshot: None,
            closing: None,
            snapshot_failed: false,
            snapshot_output: None,
            glass: if safe_graphics {
                None
            } else {
                Some(Glass::new(renderer)?)
            },
            glass_failed: false,
            lock_blur_failed: false,
            dock: Dock::new(renderer)?,
            status: StatusBar::default(),
            panel_motion: PanelMotion::default(),
            overlay: Default::default(),
            snap_motion: Animation::default(),
            fullscreen_motion: Animation::default(),
            lockscreen: LockScreen::default(),
            started: Instant::now(),
            cursor: draw_cursor
                .then(|| load_cursor(renderer, 100))
                .transpose()?,
            launch_card: renderer.compile_shell_pixel(
                include_str!("shell/launch.frag"),
                &[
                    UniformName::new("accent", UniformType::_3f),
                    UniformName::new("surface", UniformType::_3f),
                    UniformName::new("raised", UniformType::_3f),
                ],
            )?,
            notice: None,
            notification_panel: None,
            notification_banner: None,
            dock_menu_texture: None,
            label_theme: Default::default(),
            previous_bar: None,
            overview_labels: Default::default(),
            overview_controls: None,
        })
    }

    fn live_wallpaper_enabled(&self, state: &State, now: Instant) -> bool {
        self.live_wallpaper_available
            && state.host_focused
            && !state.lock_active()
            && !state.fullscreen_visible(now)
            && !state.appearance.reduce_motion
            && state.appearance.effects != Effects::Reduced
            && state.control_snapshot.battery_saver != Some(true)
            && state.appearance.desktop_wallpaper == WallpaperChoice::Contours
            && state.appearance.wallpaper_motion != WallpaperMotion::Off
    }

    pub fn wallpaper_wait(&self, state: &State, now: Instant) -> Option<Duration> {
        if self.live_wallpaper_enabled(state, now) {
            Some(self.live_wallpaper_at.map_or(Duration::ZERO, |last| {
                LIVE_WALLPAPER_INTERVAL.saturating_sub(now.saturating_duration_since(last))
            }))
        } else {
            self.live_wallpaper_at.map(|_| Duration::ZERO)
        }
    }

    pub fn is_animating(&self, state: &State) -> bool {
        let now = Instant::now();
        if state.lock_active() {
            state.lock_animating(now) || self.wallpaper.animating(now)
        } else {
            self.dock.is_animating()
                || self.closing.is_some()
                || state.workspaces.is_animating()
                || state.windows_are_opening()
                || state.shell_is_animating()
                || state.overview_animating()
                || self.panel_motion.motion.is_animating()
                || self.panel_motion.switch.is_animating()
                || state.overlay.animating()
                || (self.notification_banner.is_some()
                    && !state.reduced_feedback()
                    && state
                        .notifications
                        .borrow()
                        .banner_times()
                        .is_some_and(|(start, end)| {
                            now < start + Duration::from_millis(150)
                                || now >= end - Duration::from_millis(180)
                        }))
                || self.panel_motion.sliders.is_animating()
                || self.snap_motion.is_animating()
                || self.fullscreen_motion.is_animating()
                || self.wallpaper.animating(now)
                || state.unlock_amount(now) > 0.0
                || (!state.appearance.reduce_motion
                    && progress(now, self.started, Duration::from_millis(520)) < 1.0)
        }
    }

    pub fn invalidate_window_snapshots(&mut self) {
        self.close_snapshot = None;
        self.closing = None;
    }

    fn update_closing_window(
        &mut self,
        state: &mut State,
        renderer: &mut SceneRenderer,
        windows: &WindowScene,
        bounds: Rectangle<i32, Physical>,
        now: Instant,
        eligible: bool,
    ) {
        let close = state.close_event.take();
        if self.snapshot_output != Some(bounds.size) {
            self.invalidate_window_snapshots();
            self.snapshot_output = Some(bounds.size);
        }
        if !eligible || self.snapshot_failed {
            self.invalidate_window_snapshots();
            return;
        }
        if self.closing.as_ref().is_some_and(|closing| {
            closing.snapshot.workspace != state.workspaces.active
                || now.saturating_duration_since(closing.started)
                    >= crate::shell::motion::CLOSE_DURATION
        }) {
            self.closing = None;
        }
        if let Some((id, workspace, event_time)) = close {
            // Do not replay an old event or animate a still-mapped/remapped window.
            if now.saturating_duration_since(event_time) <= Duration::from_millis(250)
                && windows
                    .close_candidate
                    .as_ref()
                    .is_none_or(|candidate| candidate.id != id)
                && self
                    .close_snapshot
                    .as_ref()
                    .is_some_and(|snapshot| snapshot.id == id && snapshot.workspace == workspace)
            {
                let snapshot = self.close_snapshot.take().unwrap();
                self.closing = Some(ClosingWindow {
                    snapshot,
                    started: now,
                });
            }
        }
        if self.closing.is_some() {
            return;
        }
        let Some(candidate) = windows.close_candidate.as_ref() else {
            self.close_snapshot = None;
            return;
        };
        let Some(rect) = candidate.bounds.intersection(bounds) else {
            self.close_snapshot = None;
            return;
        };
        // Bound snapshot memory to 16 MiB of RGBA pixels. Skip large surfaces.
        if i64::from(rect.size.w) * i64::from(rect.size.h) > 4_194_304 {
            self.close_snapshot = None;
            return;
        }
        let theme = state.appearance.theme;
        let dependencies: Vec<_> = windows.elements[..candidate.count]
            .iter()
            .map(|element| {
                (
                    element.id().clone(),
                    state
                        .surface_epochs
                        .get(element.id())
                        .copied()
                        .unwrap_or(state.surface_epoch),
                    element.geometry(1.0.into()),
                )
            })
            .collect();
        if self.close_snapshot.as_ref().is_some_and(|old| {
            old.id == candidate.id
                && old.workspace == candidate.workspace
                && old.bounds == rect
                && old.theme == theme
                && (old.dependencies == dependencies
                    || now.saturating_duration_since(old.captured) < Duration::from_millis(90))
        }) {
            return;
        }
        let reuse = self.close_snapshot.take().map(|old| old.texture);
        match capture_closing_window(renderer, windows, rect, reuse, candidate.frost) {
            Ok(texture) => {
                self.close_snapshot = Some(CloseSnapshot {
                    id: candidate.id.clone(),
                    workspace: candidate.workspace,
                    bounds: rect,
                    texture,
                    dependencies,
                    captured: now,
                    theme,
                })
            }
            Err(error) => {
                if error.downcast_ref::<SceneError>().is_some_and(is_retryable) {
                    self.invalidate_window_snapshots();
                    return;
                }
                eprintln!("Disabling window close snapshots after capture failed: {error}");
                self.snapshot_failed = true;
                self.invalidate_window_snapshots();
            }
        }
    }

    pub fn invalidate_retained(&mut self) {
        self.retained = None;
    }

    pub fn draw_native(
        &mut self,
        state: &mut State,
        renderer: &mut SceneRenderer,
        target: &mut SceneTarget<'_>,
        size: Size<i32, Physical>,
        damage: NativeDamage,
    ) -> Result<SyncPoint, Box<dyn Error>> {
        let NativeDamage {
            age,
            cursor_only,
            animating,
        } = damage;
        let geometry = DrawGeometry {
            size,
            transform: Transform::Normal,
            scale: 1.0,
        };
        // Experimental until compared against reference frames on the test VM.
        // The compositor owns the visible cursor; never retain private lock frames.
        let eligible = std::env::var_os("VANTAGE_PARTIAL_RENDER").is_some_and(|value| value == "1")
            && !animating
            && !state.lock_active()
            && self.cursor.is_some();
        if !eligible {
            self.invalidate_retained();
            return self.draw(state, renderer, target, geometry, true);
        }
        let bounds = Rectangle::from_size(size);
        let mut retained = match self.retained.take() {
            Some(retained)
                if retained.base.size().w == size.w && retained.base.size().h == size.h =>
            {
                retained
            }
            _ => match renderer.create_buffer(Fourcc::Abgr8888, (size.w, size.h).into()) {
                Ok(base) => RetainedScene {
                    base,
                    damage: CursorDamage::default(),
                },
                Err(error) => {
                    eprintln!("Partial rendering unavailable: {error}");
                    return self.draw(state, renderer, target, geometry, true);
                }
            },
        };
        let reuse = cursor_only && !retained.damage.previous.is_empty();
        if !reuse {
            retained.damage.previous.clear();
            let mut offscreen = renderer.bind(&mut retained.base)?;
            self.draw(state, renderer, &mut offscreen, geometry, false)?
                .wait()?;
        }
        let pointer = state.pointer_location().to_i32_round();
        let current = (!matches!(state.cursor(), CursorImageStatus::Hidden)).then(|| {
            Rectangle::new(
                (pointer.x, pointer.y).into(),
                scaled_cursor_size(state.appearance.desktop_scale).into(),
            )
        });
        let damage = retained.damage.regions(age, current, bounds);
        let mut frame = renderer.render(target, size, Transform::Normal)?;
        if !damage.is_empty() {
            Frame::render_texture_from_to(
                &mut frame,
                &retained.base,
                Rectangle::from_size(retained.base.size().to_f64()),
                bounds,
                &damage,
                &[],
                Transform::Normal,
                1.0,
            )?;
            if let (Some(rect), Some(cursor)) = (current, self.cursor.as_ref()) {
                draw_texture(&mut frame, cursor, rect, bounds)?;
            }
        }
        let sync = frame.finish()?;
        retained.damage.record(current);
        self.retained = Some(retained);
        Ok(sync)
    }

    pub fn draw(
        &mut self,
        state: &mut State,
        renderer: &mut SceneRenderer,
        target: &mut SceneTarget<'_>,
        geometry: DrawGeometry,
        include_cursor: bool,
    ) -> Result<SyncPoint, Box<dyn Error>> {
        let DrawGeometry {
            size,
            transform,
            scale,
        } = geometry;
        let scale = scale * f64::from(state.appearance.desktop_scale) / 100.0;
        let now = Instant::now();
        let palette_wallpaper = self.wallpaper.texture(
            renderer,
            size,
            state.appearance.theme,
            now,
            state.appearance.reduce_motion,
        )?;
        let appearance = state.appearance;
        let choices = (appearance.desktop_wallpaper, appearance.lock_wallpaper);
        if self.wallpaper_choices != choices {
            self.wallpaper_choices = choices;
            self.wallpaper.reset_custom();
            if let Some(glass) = &mut self.glass {
                glass.invalidate_backdrop();
                glass.invalidate_lock_blur();
            }
        }
        let mut wallpaper = self
            .wallpaper
            .override_texture(renderer, choices.0)
            .unwrap_or_else(|| palette_wallpaper.clone());
        let was_live = self.live_wallpaper_at.take().is_some();
        if self.live_wallpaper_enabled(state, now) {
            let local_minutes = match appearance.wallpaper_motion {
                WallpaperMotion::ContoursDayNight => state.status.local_minutes,
                _ => None,
            };
            match self.wallpaper.live_contours(
                renderer,
                size,
                now.saturating_duration_since(self.started),
                local_minutes,
            ) {
                Ok(texture) => {
                    self.live_wallpaper_at = Some(now);
                    wallpaper = texture;
                }
                Err(error) if is_retryable(&error) => return Err(error.into()),
                Err(error) => {
                    self.live_wallpaper_available = false;
                    eprintln!("Using the still Contours wallpaper after animation failed: {error}");
                }
            }
        }
        if was_live != self.live_wallpaper_at.is_some()
            && let Some(glass) = &mut self.glass
        {
            glass.invalidate_backdrop();
        }
        let lock_art = self
            .wallpaper
            .override_texture(renderer, choices.1)
            .unwrap_or(palette_wallpaper);
        let bounds = Rectangle::from_size(size);
        let cursor_size = scaled_cursor_size(state.appearance.desktop_scale);
        if let Some(cursor) = &mut self.cursor
            && cursor.size() != cursor_size.into()
        {
            *cursor = load_cursor(renderer, state.appearance.desktop_scale)?;
        }
        let light = state.appearance.theme.mode == ColorMode::Light;
        let lock_art_light = match choices.1 {
            WallpaperChoice::Palette => light,
            WallpaperChoice::Opal | WallpaperChoice::Custom(_) => true,
            WallpaperChoice::Contours => false,
        };
        let lock_wallpaper = if matches!(choices.1, WallpaperChoice::Custom(_)) {
            0.42
        } else if lock_art_light {
            0.56
        } else {
            0.94
        };
        let unlocking = state.unlock_amount(now);
        let sign_bounds = crate::shell::lockscreen::sign_bounds(size.w, size.h);
        let solid_lock =
            state.appearance.reduce_transparency || state.appearance.effects == Effects::Reduced;
        if state.lock_active() && state.lock_ambient_blank() {
            let mut frame = renderer.render(target, size, transform)?;
            frame.clear([0.0, 0.0, 0.0, 1.0].into(), &[bounds])?;
            return Ok(frame.finish()?);
        }
        let (reveal, dim, sign) = state.lock_amounts(now);
        let blur_amount = if state.lock_active() { sign } else { unlocking };
        let lock_blur = if blur_amount > 0.0 && !solid_lock && !self.lock_blur_failed {
            if let Some(glass) = self.glass.as_mut() {
                match glass.lock_blur(
                    renderer,
                    &lock_art,
                    size,
                    state.appearance.theme,
                    self.wallpaper.animating(now),
                ) {
                    Ok(texture) => Some(texture),
                    Err(error) if is_retryable(&error) => return Err(error.into()),
                    Err(error) => {
                        self.lock_blur_failed = true;
                        eprintln!("Using a solid lock prompt after backdrop blur failed: {error}");
                        None
                    }
                }
            } else {
                None
            }
        } else {
            None
        };
        let show_sign_clock = size.h >= 460;
        let lock_clock = if state.lock_active() || (show_sign_clock && unlocking > 0.0) {
            let date = appearance
                .lock_date
                .then_some(state.status.date.as_str())
                .filter(|date| !date.is_empty());
            let battery = state.status.battery.filter(|_| appearance.lock_battery);
            Some(
                self.lockscreen
                    .clock(
                        renderer,
                        size,
                        &state.status.clock,
                        (date.unwrap_or_default(), battery),
                        appearance.lock_clock,
                        state.lock_raster_shift(),
                    )?
                    .clone(),
            )
        } else {
            None
        };
        if state.lock_active() {
            state.close_event = None;
            self.invalidate_window_snapshots();
            self.dock.reset_motion();
            if let Some(glass) = &mut self.glass {
                glass.invalidate_backdrop();
            }
            self.snap_motion = Animation::default();
            self.panel_motion = PanelMotion::default();
            self.notification_panel = None;
            self.notification_banner = None;
            let ambient = match state.appearance.aod {
                Aod::Wallpaper => {
                    if lock_art_light {
                        0.26
                    } else {
                        0.40
                    }
                }
                Aod::Classic => 0.0,
                Aod::Off => lock_wallpaper,
            };
            let clock_alpha = if show_sign_clock {
                reveal
            } else {
                reveal * (1.0 - sign)
            };
            let hint_alpha = reveal * (1.0 - dim) * (1.0 - sign);
            let sign_alpha = reveal * sign;
            let hint = if hint_alpha > 0.0 {
                Some(
                    self.lockscreen
                        .hint(renderer, state.appearance.theme)?
                        .clone(),
                )
            } else {
                None
            };
            let sign_texture = if sign_alpha > 0.0 {
                Some(
                    self.lockscreen
                        .sign_in(
                            renderer,
                            sign_bounds.size.w,
                            state.appearance.theme,
                            state.lock_sign_in(),
                            solid_lock || lock_blur.is_none(),
                        )?
                        .clone(),
                )
            } else {
                None
            };
            let mut frame = renderer.render(target, size, transform)?;
            wallpaper::draw(&mut frame, &lock_art, bounds, 1.0)?;
            if let Some(blur) = lock_blur.as_ref() {
                wallpaper::draw(&mut frame, blur, bounds, sign_alpha)?;
            }
            let brightness = lock_wallpaper + (ambient - lock_wallpaper) * dim;
            let scrim = reveal * (1.0 - brightness * (1.0 - 0.20 * sign));
            frame.draw_solid(bounds, &[bounds], [0.0, 0.0, 0.0, scrim].into())?;
            if let Some(clock) = &lock_clock {
                draw_texture_with_opacity(
                    &mut frame,
                    clock,
                    lock_clock_bounds(
                        clock,
                        bounds,
                        dim,
                        if show_sign_clock { sign } else { 0.0 },
                        appearance.lock_clock_placement.anchor(),
                    ),
                    bounds,
                    clock_alpha,
                )?;
            }
            if let Some(hint) = hint {
                let width = (f64::from(hint.size().w) * scale).round() as i32;
                let height = (f64::from(hint.size().h) * scale).round() as i32;
                let size_hint = (width, height).into();
                let hx = (size.w - width) / 2;
                let hy = size.h - height - (size.h / 10).max(12);
                draw_texture_with_opacity(
                    &mut frame,
                    &hint,
                    Rectangle::new((hx, hy).into(), size_hint),
                    bounds,
                    hint_alpha,
                )?;
            }
            if let Some(sign_texture) = sign_texture {
                let mut position = sign_bounds;
                position.loc.y += (18.0 * (1.0 - sign)).round() as i32;
                draw_texture_with_opacity(&mut frame, &sign_texture, position, bounds, sign_alpha)?;
                if let Some(cursor) = &self.cursor {
                    let pointer = state.pointer_location().to_i32_round();
                    draw_texture_with_opacity(
                        &mut frame,
                        cursor,
                        Rectangle::new((pointer.x, pointer.y).into(), cursor_size.into()),
                        bounds,
                        sign_alpha,
                    )?;
                }
            }
            let sync = frame.finish()?;
            state.finish_lock_frame(now);
            return Ok(sync);
        }
        state.finish_shell_frame(now);
        let running = state.running_dock_apps();
        let focused = state.focused_dock_app();
        let mut apps = state.dock_pins.clone();
        let mut unpinned: Vec<_> = running
            .iter()
            .filter_map(|target| match target {
                Target::Desktop(id) if !apps.iter().any(|pin| pin.id == *id) => Some(id),
                _ => None,
            })
            .collect();
        unpinned.sort_unstable();
        apps.extend(
            unpinned
                .into_iter()
                .take(6)
                .map(|id| crate::preferences::DockPin {
                    id: id.clone(),
                    icon: None,
                }),
        );
        self.dock
            .sync_apps(renderer, &apps, state.appearance.theme)?;
        let position = state.workspaces.position(now);
        let fullscreen = state.fullscreen_visible(now);
        let chrome_duration = if state.appearance.reduce_motion {
            Duration::ZERO
        } else {
            vantage::ui_motion::NAVIGATION
        };
        let taskbar = status::bounds(size, scale * state.desktop_controls.dock_size.scale());
        let auto = state.desktop_controls.auto_hide;
        let hidden = fullscreen
            || (auto
                && !state.taskbar_revealed
                && !state.status_panel.open()
                && !state.overview_open()
                && state.dock_menu.is_none()
                && state.dock_pressed.is_none()
                && !state.start_visible());
        self.fullscreen_motion
            .retarget(f64::from(hidden), now, chrome_duration, Ease::Out);
        self.fullscreen_motion.finish_frame(now);
        let chrome_opacity = 1.0 - self.fullscreen_motion.value(now) as f32;
        // Start reveals the bar even when maximized apps can use the full display.
        state.taskbar_height = taskbar.size.h;
        state.set_dock_reserve(if auto { 0 } else { taskbar.size.h });
        state.update_overview(now, (size.w, size.h).into(), taskbar.size.h);
        let overview = state.overview_amount(now);
        state.notification_hits = Default::default();
        {
            let mut center = state.notifications.borrow_mut();
            center.set_private(unlocking > 0.0);
            if unlocking == 0.0 && state.status_panel == Panel::Notifications {
                center.mark_read();
            }
        }
        let prior_panel = self.panel_motion.visible;
        let panel_amount =
            self.panel_motion
                .amount(state.status_panel, now, state.appearance.reduce_motion);
        let swipe = state
            .panel_swipe
            .as_ref()
            .filter(|_| state.status_panel.is_center());
        let switch = swipe.map_or(
            f64::from(self.panel_motion.visible == Panel::Notifications),
            status::Swipe::mix,
        );
        let settle = state.panel_settle.take();
        let duration = if state.appearance.reduce_motion
            || !prior_panel.is_center()
            || !self.panel_motion.visible.is_center()
            || swipe.is_some()
        {
            Duration::ZERO
        } else {
            settle.unwrap_or(status::SWITCH_DURATION)
        };
        self.panel_motion
            .switch
            .retarget(switch, now, duration, Ease::Smooth);
        self.panel_motion.switch.finish_frame(now);
        let mix = self.panel_motion.switch.value(now);
        state.panel_mix = mix;
        let mut panel_bounds =
            status::panel_bounds(size, taskbar, self.panel_motion.visible, scale);
        panel_bounds.loc.y += ((1.0 - panel_amount) * 8.0).round() as i32;
        state.status_hits = Some((
            if hidden {
                Rectangle::from_size((0, 0).into())
            } else {
                taskbar
            },
            panel_bounds,
        ));

        let solid = state.appearance.reduce_transparency
            || state.appearance.effects == Effects::Reduced
            || self.glass_failed
            || self.glass.is_none()
            || fullscreen;
        let mut status_view = status::View {
            theme: state.appearance.theme,
            solid,
            full: state.appearance.effects == Effects::Full,
            status: state.status.clone(),
            desktop_controls: state.desktop_controls.clone(),
            controls: state.control_snapshot.clone(),
            brightness: state.display_brightness,
            slider_preview: state.status_slider,
            slider_pixels: [None; 2],
            slider_pending: state
                .pending_sliders
                .map(|pending| pending.map(|(value, _)| value)),
            tray_request: state.tray_request,
            tray_path: state.tray_path.clone(),
            tray_page: state.tray_page,
            panel: state.status_panel,
            workspace: state.workspaces.active,
            occupied: state.occupied_workspaces(),
            hovered: state.status_hovered,
            focused: state.status_focus,
            overview: state.overview_open(),
            native: state.native_session,
            notifications: state.notifications_available && unlocking == 0.0,
            unread: state.notifications.borrow().unread(),
            quiet: state.notifications.borrow().quiet(),
            error: state.status_error,
        };
        self.panel_motion
            .sliders
            .update(&mut status_view, now, state.appearance.reduce_motion);
        let theme = state.appearance.theme;
        let appearance_amount = self.wallpaper.transition_amount(now);
        if self.label_theme != theme {
            if appearance_amount < 1.0 && !fullscreen {
                let mut previous = status_view.clone();
                previous.theme = self.label_theme;
                let old_bar = self
                    .status
                    .texture(renderer, taskbar.size, &previous)?
                    .clone();
                self.previous_bar = Some((taskbar.size, old_bar));
            }
            self.label_theme = theme;
            self.notice = None;
            self.overview_labels.clear();
        }
        if appearance_amount >= 1.0 {
            self.previous_bar = None;
        }
        let mut windows = state.window_elements(renderer, position, now);
        let close_eligible = !state.notifications_private(now)
            && !state.appearance.reduce_motion
            && !fullscreen
            && overview == 0.0
            && !state.workspaces.is_animating()
            && panel_amount == 0.0
            && state.dock_menu.is_none();
        self.update_closing_window(state, renderer, &windows, bounds, now, close_eligible);
        let notice = if let Some((name, message, _)) = &state.notice {
            if !self
                .notice
                .as_ref()
                .is_some_and(|(prev, text, _)| prev == name && text == message)
            {
                self.notice = Some((
                    name.clone(),
                    message,
                    notice_texture(renderer, name, message, theme.colors())?,
                ));
            }
            self.notice.as_ref().map(|(_, _, texture)| texture)
        } else {
            None
        };
        if panel_amount > 0.0 && !solid {
            windows.glass.insert(
                0,
                FrostedWindow {
                    behind: 0,
                    bounds: panel_bounds,
                    opacity: panel_amount as f32,
                    radius: status::panel_radius(panel_bounds),
                    theme: state.appearance.theme,
                },
            );
        }
        let glass_scene = if !solid
            && !windows.glass.is_empty()
            && let Some(glass) = &mut self.glass
        {
            match glass.compose(
                renderer,
                &wallpaper,
                size,
                &windows,
                GlassStyle {
                    overview: overview as f32,
                    full_effects: state.appearance.effects == Effects::Full,
                    theme,
                    wallpaper_moving: self.live_wallpaper_at.is_some()
                        || self.wallpaper.animating(now),
                    surface_epoch: state.surface_epoch,
                    surface_epochs: &state.surface_epochs,
                },
            ) {
                Ok(texture) => Some(texture),
                Err(error) if is_retryable(&error) => return Err(error.into()),
                Err(error) => {
                    eprintln!("Could not render frosted surfaces: {error}");
                    self.glass_failed = true;
                    self.previous_bar = None;
                    None
                }
            }
        } else {
            if let Some(glass) = &mut self.glass {
                glass.invalidate_backdrop();
            }
            None
        };
        status_view.solid |= self.glass_failed;
        let bar = if chrome_opacity == 0.0 {
            None
        } else {
            Some(
                self.status
                    .texture(renderer, taskbar.size, &status_view)?
                    .clone(),
            )
        };
        let (panel, alerts, banner) = {
            let center = state.notifications.borrow();
            let revision = center.revision();
            let center_panel = self.panel_motion.visible.is_center();
            let alerts = if unlocking == 0.0
                && panel_amount > 0.0
                && center_panel
                && (mix > 0.0 || state.status_panel == Panel::Notifications)
            {
                let pages = center.pages();
                let page = state.notification_page.min(pages - 1);
                state.notification_page = page;
                state.notification_hits.rows = center
                    .visible(page)
                    .map(|entry| {
                        let actions = if center.preview_hidden(&entry.app) {
                            0
                        } else {
                            entry.actions.len()
                        };
                        (entry.id, actions, !entry.app.is_empty())
                    })
                    .collect();
                state.notification_hits.any_muted = center.any_muted();
                state.notification_hits.revision = revision;
                state.notification_hits.page = page;
                state.notification_hits.pages = pages;
                if mix > 0.0 {
                    let focus = state.status_panel == Panel::Notifications;
                    let appearance = (
                        theme,
                        status_view.solid,
                        state.status_focus.filter(|_| focus),
                        state.status_hovered.filter(|_| focus),
                    );
                    if self.notification_panel.as_ref().is_none_or(
                        |(old, old_page, old_appearance, _)| {
                            (*old, *old_page, *old_appearance) != (revision, page, appearance)
                        },
                    ) {
                        self.notification_panel = Some((
                            revision,
                            page,
                            appearance,
                            notification_ui::panel(renderer, appearance, &center, page)?,
                        ));
                    }
                    self.notification_panel
                        .as_ref()
                        .map(|(_, _, _, texture)| texture.clone())
                } else {
                    None
                }
            } else {
                None
            };
            let panel = if panel_amount > 0.0 && (!center_panel || mix < 1.0) {
                let mut panel_view = status_view.clone();
                panel_view.panel = if center_panel {
                    Panel::Settings
                } else {
                    self.panel_motion.visible
                };
                if center_panel && state.status_panel != Panel::Settings {
                    panel_view.focused = None;
                    panel_view.hovered = None;
                }
                Some(self.status.panel(renderer, &panel_view)?.clone())
            } else {
                None
            };
            let banner = if panel_amount == 0.0
                && !fullscreen
                && overview == 0.0
                && unlocking == 0.0
                && let Some(entry) = center.banner()
            {
                if self
                    .notification_banner
                    .as_ref()
                    .is_none_or(|(old, old_theme, _)| (*old, *old_theme) != (revision, theme))
                {
                    self.notification_banner = Some((
                        revision,
                        theme,
                        notification_ui::banner(
                            renderer,
                            theme,
                            entry,
                            center.preview_hidden(&entry.app),
                        )?,
                    ));
                }
                self.notification_banner
                    .as_ref()
                    .map(|(_, _, texture)| (texture.clone(), entry.id))
            } else {
                self.notification_banner = None;
                None
            };
            (panel, alerts, banner)
        };
        let pointer = state.pointer_location().to_i32_round();
        if fullscreen || unlocking > 0.0 || overview > 0.0 {
            state.dock_menu = None;
        }
        let reduced = state.reduced_feedback();
        let overlay = if let Some((event, pixels, alpha)) = state.overlay.sample(now, reduced)
            && alpha > 0.
        {
            Some((self.overlay.texture(renderer, theme, event, pixels)?, alpha))
        } else {
            None
        };
        let (overview_cards, selected) = state.overview_cards();
        if overview > 0.0 {
            let style = (
                state.appearance.theme,
                state.workspaces.active,
                std::array::from_fn(|index| state.workspace_window_count(index)),
            );
            if self
                .overview_controls
                .as_ref()
                .is_none_or(|(cached, _)| *cached != style)
            {
                self.overview_controls = Some((style, overview_controls_texture(renderer, style)?));
            }
        }
        if overview >= 0.92 {
            self.overview_labels
                .retain(|title, _| overview_cards.iter().any(|card| &card.title == title));
            for card in overview_cards {
                if !card.title.is_empty() && !self.overview_labels.contains_key(&card.title) {
                    let texture = overview_label(renderer, &card.title, theme.colors())?;
                    self.overview_labels.insert(card.title.clone(), texture);
                }
            }
            if overview_cards.is_empty() && !self.overview_labels.contains_key("No open windows") {
                let texture = overview_label(renderer, "No open windows", theme.colors())?;
                self.overview_labels
                    .insert("No open windows".into(), texture);
            }
        }
        let unlock_sign = if unlocking > 0.0 {
            Some(
                self.lockscreen
                    .sign_in(
                        renderer,
                        sign_bounds.size.w,
                        state.appearance.theme,
                        state.lock_sign_in(),
                        solid_lock || lock_blur.is_none(),
                    )?
                    .clone(),
            )
        } else {
            None
        };
        if let Some(menu) = &state.dock_menu {
            let labels = menu.labels();
            let hovered = menu.hit(state.pointer_location());
            let colors = state.appearance.theme;
            if self
                .dock_menu_texture
                .as_ref()
                .is_none_or(|(old, theme, size, hover, _)| {
                    *old != labels
                        || *theme != colors
                        || *size != menu.bounds.size
                        || *hover != hovered
                })
            {
                self.dock_menu_texture = Some((
                    labels.clone(),
                    colors,
                    menu.bounds.size,
                    hovered,
                    crate::shell::dock_menu::texture(
                        renderer,
                        colors,
                        menu.bounds.size,
                        &labels,
                        hovered,
                    )?,
                ));
            }
        } else {
            self.dock_menu_texture = None;
        }
        let preview = if !hidden
            && unlocking == 0.
            && overview == 0.
            && !state.windows_are_opening()
            && !state.shell_is_animating()
            && !state.workspaces.is_animating()
        {
            state.taskbar_preview(renderer, size)
        } else {
            None
        };
        let mut frame = renderer.render(target, size, transform)?;
        if fullscreen {
            frame.clear([0.0, 0.0, 0.0, 1.0].into(), &[bounds])?;
            draw_render_elements(&mut frame, 1.0, &windows.elements, &[bounds])?;
        } else if let Some(scene) = glass_scene {
            draw_texture(&mut frame, scene, bounds, bounds)?;
        } else {
            wallpaper::draw(&mut frame, &wallpaper, bounds, 1.0)?;
            dim_wallpaper(&mut frame, bounds, overview as f32, theme)?;
            if status_view.solid {
                let mut remaining = windows.elements.len();
                for surface in windows
                    .glass
                    .iter()
                    .rev()
                    .filter(|surface| surface.behind > 0)
                {
                    let Some(visible) = surface.bounds.intersection(bounds) else {
                        continue;
                    };
                    draw_render_elements(
                        &mut frame,
                        1.0,
                        &windows.elements[surface.behind..remaining],
                        &[bounds],
                    )?;
                    remaining = surface.behind;
                    let alpha = surface.opacity;
                    let (r, g, b) = surface.theme.colors().surface;
                    frame.draw_solid(
                        visible,
                        &[Rectangle::from_size(visible.size)],
                        [r as f32 * alpha, g as f32 * alpha, b as f32 * alpha, alpha].into(),
                    )?;
                }
                draw_render_elements(&mut frame, 1.0, &windows.elements[..remaining], &[bounds])?;
            } else {
                draw_render_elements(&mut frame, 1.0, &windows.elements, &[bounds])?;
            }
        }
        if let Some(closing) = &self.closing {
            let original = Rectangle::new(
                (
                    f64::from(closing.snapshot.bounds.loc.x),
                    f64::from(closing.snapshot.bounds.loc.y),
                )
                    .into(),
                (
                    f64::from(closing.snapshot.bounds.size.w),
                    f64::from(closing.snapshot.bounds.size.h),
                )
                    .into(),
            );
            let pose = crate::shell::motion::closing_pose(original, closing.started, now);
            if pose.opacity > 0.0 {
                draw_texture_with_opacity(
                    &mut frame,
                    &closing.snapshot.texture,
                    pose.rect.to_i32_round().to_physical(1),
                    bounds,
                    pose.opacity,
                )?;
            }
        }
        if overview >= 0.92 {
            for (index, card) in overview_cards.iter().enumerate() {
                let thumbnail = card.thumbnail.to_i32_round().to_physical(1);
                if index == selected {
                    let x = thumbnail.loc.x - 3;
                    let y = thumbnail.loc.y - 3;
                    let w = thumbnail.size.w + 6;
                    let h = thumbnail.size.h + 6;
                    for (origin, size) in [
                        ((x, y), (w, 2)),
                        ((x, y + h - 2), (w, 2)),
                        ((x, y + 2), (2, h - 4)),
                        ((x + w - 2, y + 2), (2, h - 4)),
                    ] {
                        let rect = Rectangle::new(origin.into(), size.into());
                        frame.draw_solid(rect, &[Rectangle::from_size(rect.size)], {
                            let (r, g, b) = state.appearance.theme.colors().accent;
                            [r as f32, g as f32, b as f32, 1.0].into()
                        })?;
                    }
                }
                if let Some(label) = self.overview_labels.get(&card.title) {
                    let width = label.size().w.min(thumbnail.size.w);
                    let rect = Rectangle::new(
                        (
                            thumbnail.loc.x + (thumbnail.size.w - width) / 2,
                            thumbnail.loc.y + thumbnail.size.h + 4,
                        )
                            .into(),
                        (width, label.size().h).into(),
                    );
                    draw_texture(&mut frame, label, rect, bounds)?;
                }
            }
            if overview_cards.is_empty()
                && let Some(label) = self.overview_labels.get("No open windows")
            {
                let rect = Rectangle::new(
                    ((size.w - label.size().w) / 2, size.h / 2 - 14).into(),
                    (label.size().w, label.size().h).into(),
                );
                draw_texture(&mut frame, label, rect, bounds)?;
            }
        }
        if overview > 0.0
            && let Some((_, controls)) = &self.overview_controls
        {
            let rect =
                overview::controls_bounds((size.w, size.h).into(), taskbar.size.h).to_physical(1);
            draw_texture_with_opacity(&mut frame, controls, rect, bounds, overview as f32)?;
        }
        for (_app, rect, alpha) in state
            .launch_tiles(now)
            .chain(state.opening_tiles(position, now))
            .filter(|_| overview == 0.0 && !fullscreen)
        {
            draw_launch_card(
                &mut frame,
                &self.launch_card,
                bounds,
                theme.colors(),
                rect,
                alpha,
            )?;
        }
        let snap = state.snap_preview();
        let duration = if snap.is_none()
            || state.appearance.reduce_motion
            || state.control_snapshot.battery_saver == Some(true)
        {
            Duration::ZERO
        } else {
            vantage::ui_motion::CONTROL_FEEDBACK
        };
        self.snap_motion
            .retarget(f64::from(snap.is_some()), now, duration, Ease::Out);
        self.snap_motion.finish_frame(now);
        if let Some(area) = snap {
            let strength = 0.4 + 0.6 * self.snap_motion.value(now) as f32;
            frame.draw_solid(area, &[Rectangle::from_size(area.size)], {
                let (r, g, b) = theme.colors().accent;
                let a = 0.17 * strength;
                [r as f32 * a, g as f32 * a, b as f32 * a, a].into()
            })?;
            let edges = [
                Rectangle::new((0, 0).into(), (area.size.w, 2).into()),
                Rectangle::new((0, area.size.h - 2).into(), (area.size.w, 2).into()),
                Rectangle::new((0, 0).into(), (2, area.size.h).into()),
                Rectangle::new((area.size.w - 2, 0).into(), (2, area.size.h).into()),
            ];
            let (r, g, b) = theme.colors().accent;
            let a = 0.85 * strength;
            frame.draw_solid(
                area,
                &edges,
                [r as f32 * a, g as f32 * a, b as f32 * a, a].into(),
            )?;
        }
        if let Some(bar) = bar {
            if let Some((old_size, previous)) = &self.previous_bar
                && *old_size == taskbar.size
            {
                draw_texture_with_opacity(&mut frame, previous, taskbar, bounds, chrome_opacity)?;
                draw_texture_with_opacity(
                    &mut frame,
                    &bar,
                    taskbar,
                    bounds,
                    appearance_amount * chrome_opacity,
                )?;
            } else {
                draw_texture_with_opacity(&mut frame, &bar, taskbar, bounds, chrome_opacity)?;
            }
            if let Some(marker) = status::workspace_marker(taskbar, position) {
                let (r, g, b) = theme.colors().accent;
                let a = chrome_opacity;
                frame.draw_solid(
                    marker,
                    &[Rectangle::from_size(marker.size)],
                    [r as f32 * a, g as f32 * a, b as f32 * a, a].into(),
                )?;
            }
        }
        if let Some(panel) = panel {
            let mut position = panel_bounds;
            position.loc.x -= (mix * 20.0).round() as i32;
            draw_texture_with_opacity(
                &mut frame,
                &panel,
                position,
                panel_bounds,
                (panel_amount * (1.0 - mix)) as f32,
            )?;
        }
        if let Some(alerts) = alerts {
            let mut position = panel_bounds;
            position.loc.x += ((1.0 - mix) * 20.0).round() as i32;
            draw_texture_with_opacity(
                &mut frame,
                &alerts,
                position,
                panel_bounds,
                (panel_amount * mix) as f32,
            )?;
        }
        if let Some((banner, id)) = banner {
            let alpha = if !reduced
                && let Some((start, end)) = state.notifications.borrow().banner_times()
            {
                let enter = Ease::Out.sample(progress(now, start, Duration::from_millis(150)));
                let exit = Ease::Smooth.sample(progress(
                    now,
                    end - Duration::from_millis(180),
                    Duration::from_millis(180),
                ));
                enter.min(1. - exit)
            } else {
                1.
            };
            let (w, h) = notification_ui::BANNER_SIZE;
            let scale = (f64::from(taskbar.size.h) / status::BAR_HEIGHT)
                .min(f64::from((size.w - 16).max(1)) / f64::from(w));
            let width = (f64::from(w) * scale).round().max(1.0) as i32;
            let height = (f64::from(h) * scale).round().max(1.0) as i32;
            let position = Rectangle::new(
                (
                    (size.w - width - 8).max(0),
                    (taskbar.loc.y - height - 8).max(0),
                )
                    .into(),
                (width, height).into(),
            );
            let mut position = position;
            position.loc.y += ((1. - alpha) * 8. * scale).round() as i32;
            draw_texture_with_opacity(&mut frame, &banner, position, bounds, alpha as f32)?;
            if alpha > 0. {
                state.notification_hits.banner = Some((position, id));
            }
        }
        let dock_hits = if chrome_opacity == 0.0 {
            None
        } else {
            self.dock.draw(
                &mut frame,
                &wallpaper,
                bounds,
                DockFrame {
                    bar: taskbar,
                    pinned: state.dock_pins.len(),
                    alignment: state.desktop_controls.dock_alignment,
                    now,
                    pressed: state.dock_pressed.as_ref(),
                    pointer: state.pointer_location(),
                    launching: state.dock_launch_intensity(now),
                    running: &running,
                    focused: focused.as_ref(),
                    opacity: chrome_opacity,

                    reduce_motion: state.appearance.reduce_motion,
                    theme: state.appearance.theme,
                },
            )?
        };
        state.dock_hits = if hidden { None } else { dock_hits };
        if let Some(texture) = notice.filter(|_| !fullscreen) {
            let width = texture.size().w.min(size.w - 16).max(1);
            let rect = Rectangle::new(
                ((size.w - width) / 2, taskbar.size.h + 12).into(),
                (width, texture.size().h).into(),
            );
            draw_texture(&mut frame, texture, rect, bounds)?;
        } else if state.dock_menu.is_none()
            && state.dock_pressed.is_none()
            && !state.shell_is_animating()
            && !state.windows_are_opening()
            && let Some(dock) = &state.dock_hits
            && let Some(slot) = dock.slot_at(state.pointer_location())
        {
            let texture = self.dock.hint(slot);
            let anchor = dock.anchor(slot);
            let rect = Rectangle::new(
                (
                    (anchor.x.round() as i32 - texture.size().w / 2)
                        .clamp(0, (size.w - texture.size().w).max(0)),
                    dock.top().round() as i32 - texture.size().h - 8,
                )
                    .into(),
                (texture.size().w, texture.size().h).into(),
            );
            draw_texture(&mut frame, texture, rect, bounds)?;
        }
        if let Some((rect, preview)) = preview {
            let (r, g, b) = theme.colors().surface;
            frame.draw_solid(
                rect,
                &[Rectangle::from_size(rect.size)],
                [r as f32, g as f32, b as f32, 1.].into(),
            )?;
            draw_render_elements(&mut frame, 1., &preview.elements, &[rect])?;
        }
        if let Some(menu) = &state.dock_menu
            && let Some((_, _, _, _, texture)) = &self.dock_menu_texture
        {
            draw_texture(&mut frame, texture, menu.bounds, bounds)?;
        }
        if let Some(sign) = unlock_sign {
            let shade = unlocking * (1.0 - lock_wallpaper * 0.8);
            wallpaper::draw(
                &mut frame,
                lock_blur.as_ref().unwrap_or(&lock_art),
                bounds,
                (unlocking - shade) / (1.0 - shade),
            )?;
            frame.draw_solid(bounds, &[bounds], [0.0, 0.0, 0.0, shade].into())?;
            if let Some(clock) = &lock_clock {
                let position = lock_clock_bounds(
                    clock,
                    bounds,
                    0.0,
                    1.0,
                    appearance.lock_clock_placement.anchor(),
                );
                draw_texture_with_opacity(&mut frame, clock, position, bounds, unlocking)?;
            }
            draw_texture_with_opacity(&mut frame, &sign, sign_bounds, bounds, unlocking)?;
        }
        if !state.appearance.reduce_motion {
            let entrance =
                1.0 - Ease::Out.sample(progress(now, self.started, Duration::from_millis(520)));
            if entrance > 0.0 {
                let alpha = 0.88 * entrance as f32;
                frame.draw_solid(bounds, &[bounds], {
                    let (r, g, b) = theme.colors().base;
                    [r as f32 * alpha, g as f32 * alpha, b as f32 * alpha, alpha].into()
                })?;
            }
        }
        if let Some((texture, alpha)) = overlay {
            let (w, h) = crate::shell::overlay::SIZE;
            let factor = scale.min(f64::from((size.w - 16).max(1)) / f64::from(w));
            let width = (f64::from(w) * factor).round().max(1.) as i32;
            let height = (f64::from(h) * factor).round().max(1.) as i32;
            let bottom = if hidden { size.h } else { taskbar.loc.y };
            let gap = ((12. + 8. * f64::from(alpha)) * factor).round() as i32;
            let rect = Rectangle::new(
                ((size.w - width) / 2, (bottom - height - gap).max(0)).into(),
                (width, height).into(),
            );
            draw_texture_with_opacity(&mut frame, &texture, rect, bounds, alpha)?;
        }
        if state.display_brightness < 100 {
            let opacity = 1.0 - f32::from(state.display_brightness) / 100.0;
            frame.draw_solid(bounds, &[bounds], [0.0, 0.0, 0.0, opacity].into())?;
        }
        if include_cursor
            && let Some(cursor) = &self.cursor
            && !matches!(state.cursor(), CursorImageStatus::Hidden)
        {
            let target = Rectangle::new((pointer.x, pointer.y).into(), cursor_size.into());
            // Sample the complete native-resolution cursor.
            draw_texture(&mut frame, cursor, target, bounds)?;
        }
        let sync = frame.finish()?;
        self.dock.finish_frame(now);
        state.workspaces.finish_frame(now);
        state.finish_window_openings(now);
        Ok(sync)
    }
}

fn lock_clock_bounds(
    clock: &SceneTexture,
    bounds: Rectangle<i32, Physical>,
    dim: f32,
    signing_in: f32,
    anchor: f32,
) -> Rectangle<i32, Physical> {
    let scale = (0.86 + 0.14 * dim) * (1.0 - 0.66 * signing_in);
    let w = (clock.size().w as f32 * scale).round().max(1.0) as i32;
    let h = (clock.size().h as f32 * scale).round().max(1.0) as i32;
    let ambient_anchor = anchor + 0.085 * dim;
    let center = bounds.size.h as f32 * (ambient_anchor + (0.15 - ambient_anchor) * signing_in);
    Rectangle::new(
        ((bounds.size.w - w) / 2, center.round() as i32 - h / 2).into(),
        (w, h).into(),
    )
}

pub(crate) fn dim_wallpaper(
    frame: &mut SceneFrame<'_, '_>,
    bounds: Rectangle<i32, Physical>,
    strength: f32,
    theme: crate::palette::Theme,
) -> Result<(), SceneError> {
    if strength > 0.0 {
        frame.draw_solid(bounds, &[bounds], theme.overview_scrim(strength).into())?;
    }
    Ok(())
}

fn overview_label(
    renderer: &mut SceneRenderer,
    title: &str,
    colors: crate::palette::Palette,
) -> Result<SceneTexture, Box<dyn Error>> {
    use vte4::gtk::cairo::FontWeight;
    theme::texture(renderer, (230, 26).into(), |context| {
        theme::frost_surface(
            context,
            (1.0, 1.0, 228.0, 24.0),
            8.0,
            colors.surface,
            colors.text,
            0.98,
        )?;
        theme::font(context, 12.0, FontWeight::Bold);
        theme::ink(context, colors.text, 1.0);
        let mut title = title.to_owned();
        if context.text_extents(&title)?.x_advance() > 206.0 {
            while context.text_extents(&title)?.x_advance() > 191.0 && title.pop().is_some() {}
            title.push('…');
        }
        let width = context.text_extents(&title)?.x_advance();
        context.move_to((230.0 - width) / 2.0, 17.5);
        context.show_text(&title)
    })
}

fn draw_texture(
    frame: &mut SceneFrame<'_, '_>,
    texture: &SceneTexture,
    target: Rectangle<i32, Physical>,
    bounds: Rectangle<i32, Physical>,
) -> Result<(), SceneError> {
    draw_texture_with_opacity(frame, texture, target, bounds, 1.0)
}

fn draw_texture_with_opacity(
    frame: &mut SceneFrame<'_, '_>,
    texture: &SceneTexture,
    target: Rectangle<i32, Physical>,
    bounds: Rectangle<i32, Physical>,
    opacity: f32,
) -> Result<(), SceneError> {
    if let Some(visible) = target.intersection(bounds) {
        Frame::render_texture_from_to(
            frame,
            texture,
            Rectangle::from_size(texture.size().to_f64()),
            target,
            &[Rectangle::new(visible.loc - target.loc, visible.size)],
            &[],
            Transform::Normal,
            opacity,
        )?;
    }
    Ok(())
}

fn draw_launch_card(
    frame: &mut SceneFrame<'_, '_>,
    program: &PixelProgram,
    bounds: Rectangle<i32, Physical>,
    colors: crate::palette::Palette,
    rect: Rectangle<f64, Logical>,
    opacity: f32,
) -> Result<(), SceneError> {
    let rect = Rectangle::new(
        (rect.loc.x.round() as i32, rect.loc.y.round() as i32).into(),
        (rect.size.w.round() as i32, rect.size.h.round() as i32).into(),
    );
    if let Some(visible) = rect.intersection(bounds) {
        let rgb = |(r, g, b): crate::palette::Color| (r as f32, g as f32, b as f32);
        let size = (rect.size.w, rect.size.h).into();
        frame.render_shell_pixel(
            Rectangle::from_size((f64::from(rect.size.w), f64::from(rect.size.h)).into()),
            rect,
            size,
            Some(&[Rectangle::new(visible.loc - rect.loc, visible.size)]),
            ShaderParameters {
                program,
                alpha: opacity,
                uniforms: &[
                    Uniform::new("accent", rgb(colors.accent)),
                    Uniform::new("surface", rgb(colors.surface)),
                    Uniform::new("raised", rgb(colors.raised)),
                ],
            },
        )?;
    }
    Ok(())
}

fn notice_texture(
    renderer: &mut SceneRenderer,
    name: &str,
    message: &str,
    colors: crate::palette::Palette,
) -> Result<SceneTexture, Box<dyn Error>> {
    use vte4::gtk::cairo::FontWeight;
    theme::texture(renderer, (376, 68).into(), |context| {
        theme::glass_surface(context, (1.0, 1.0, 374.0, 66.0), 10.0, colors.base, 0.95)?;
        theme::ink(context, colors.warning, 1.0);
        theme::dot(context, 19.0, 24.0, 3.0)?;
        theme::font(context, 14.0, FontWeight::Bold);
        theme::ink(context, colors.text, 1.0);
        context.move_to(31.0, 29.0);
        let name: String = name
            .chars()
            .filter(|ch| !ch.is_control())
            .take(36)
            .collect();
        context.show_text(&format!("Could not open {name}"))?;
        theme::font(context, 12.0, FontWeight::Normal);
        theme::ink(context, colors.muted, 1.0);
        context.move_to(17.0, 51.0);
        context.show_text(message)
    })
}

fn overview_controls_texture(
    renderer: &mut SceneRenderer,
    (theme, active, counts): OverviewStyle,
) -> Result<SceneTexture, Box<dyn Error>> {
    use vte4::gtk::cairo::FontWeight;
    let colors = theme.colors();
    theme::texture(renderer, overview::CONTROL_SIZE.into(), |context| {
        let search = overview::search_control().to_f64();
        theme::rounded(
            context,
            (1.0, 1.0, search.size.w - 2.0, search.size.h - 2.0),
            14.0,
        );
        theme::ink(context, colors.surface, 1.0);
        context.fill_preserve()?;
        theme::ink(context, colors.accent, 0.60);
        context.stroke()?;
        theme::ink(context, colors.text, 1.0);
        theme::font(context, 13.0, FontWeight::Bold);
        context.move_to(15.0, 22.0);
        context.show_text("Search applications")?;
        theme::ink(context, colors.muted, 1.0);
        theme::font(context, 11.0, FontWeight::Normal);
        let shortcut = "Super + S";
        let width = context.text_extents(shortcut)?.x_advance();
        context.move_to(search.size.w - width - 14.0, 22.0);
        context.show_text(shortcut)?;
        for (index, count) in counts.into_iter().enumerate() {
            let slot = overview::workspace_control(index).to_f64();
            let x = slot.loc.x + 1.0;
            let y = slot.loc.y + 1.0;
            let w = slot.size.w - 2.0;
            let h = slot.size.h - 2.0;
            theme::rounded(context, (x, y, w, h), 11.0);
            theme::ink(
                context,
                if index == active {
                    colors.selected
                } else {
                    colors.surface
                },
                1.0,
            );
            context.fill_preserve()?;
            theme::ink(
                context,
                colors.accent,
                if index == active { 1.0 } else { 0.42 },
            );
            context.stroke()?;
            theme::font(context, 13.0, FontWeight::Bold);
            theme::ink(context, colors.text, 1.0);
            context.move_to(x + 12.0, y + 22.0);
            context.show_text(&format!("Workspace {}", index + 1))?;
            theme::font(context, 11.0, FontWeight::Normal);
            theme::ink(context, colors.muted, 1.0);
            context.move_to(x + 12.0, y + 40.0);
            context.show_text(&format!(
                "{count} {}",
                if count == 1 { "window" } else { "windows" }
            ))?;
        }
        Ok(())
    })
}

fn scaled_cursor_size(percent: u16) -> (i32, i32) {
    let (w, h) = cursor_dimensions();
    let scale = |v: i32| (v * i32::from(percent) + 50) / 100;
    (scale(w), scale(h))
}

fn cursor_dimensions() -> (i32, i32) {
    (14, 20)
}

// Original vector artwork, with a compact footprint based on the host
// Windows standard arrow (12 x 18 visible pixels at the measured scale).
// Render at native resolution and retain the top-left pointer hotspot.
fn paint_cursor(ctx: &vte4::gtk::cairo::Context) -> Result<(), vte4::gtk::cairo::Error> {
    ctx.move_to(1.0, 1.0);
    ctx.line_to(1.0, 15.0);
    ctx.line_to(4.7, 11.5);
    ctx.line_to(8.0, 18.6);
    ctx.line_to(10.1, 17.4);
    ctx.line_to(7.1, 11.0);
    ctx.line_to(12.3, 11.0);
    ctx.close_path();
    ctx.set_line_width(2.0);
    ctx.set_line_join(vte4::gtk::cairo::LineJoin::Round);
    ctx.set_source_rgb(0.0, 0.0, 0.0);
    ctx.stroke_preserve()?;
    ctx.set_source_rgb(1.0, 1.0, 1.0);
    ctx.fill()
}

fn load_cursor(renderer: &mut SceneRenderer, percent: u16) -> Result<SceneTexture, Box<dyn Error>> {
    theme::texture(renderer, scaled_cursor_size(percent).into(), |ctx| {
        let factor = f64::from(percent) / 100.;
        ctx.scale(factor, factor);
        paint_cursor(ctx)
    })
}

#[cfg(test)]
mod cursor_damage_tests {
    use super::*;
    #[test]
    fn cursor_bounds_follow_desktop_scale() {
        assert_eq!(scaled_cursor_size(100), cursor_dimensions());
        assert_eq!(scaled_cursor_size(125), (18, 25));
        assert_eq!(scaled_cursor_size(135), (19, 27));
        assert_eq!(scaled_cursor_size(200), (28, 40));
    }
    #[test]
    fn cursor_remains_white_with_black_outline_on_both_backgrounds() {
        use vte4::gtk::cairo::{Context, Format, ImageSurface};
        for background in [0.0, 1.0] {
            let mut surface =
                ImageSurface::create(Format::ARgb32, cursor_dimensions().0, cursor_dimensions().1)
                    .unwrap();
            {
                let ctx = Context::new(&surface).unwrap();
                ctx.set_source_rgb(background, background, background);
                ctx.paint().unwrap();
                paint_cursor(&ctx).unwrap();
            }
            let stride = surface.stride() as usize;
            let pixels = surface.data().unwrap();
            let at = |x: usize, y: usize| {
                u32::from_ne_bytes(
                    pixels[y * stride + x * 4..y * stride + x * 4 + 4]
                        .try_into()
                        .unwrap(),
                )
            };
            assert_eq!(at(3, 7), 0xffff_ffff);
            assert_eq!(at(0, 7), 0xff00_0000);
            assert_eq!(
                at(13, 0),
                if background == 0.0 {
                    0xff00_0000
                } else {
                    0xffff_ffff
                }
            );
        }
    }

    #[test]
    fn cursor_damage_tracks_the_buffer_actually_reused() {
        let bounds = Rectangle::from_size((1920, 1080).into());
        let a = Rectangle::new((10, 10).into(), cursor_dimensions().into());
        let b = Rectangle::new((30, 30).into(), cursor_dimensions().into());
        let c = Rectangle::new((1915, 1075).into(), cursor_dimensions().into());
        let mut d = CursorDamage::default();
        assert_eq!(d.regions(1, Some(a), bounds), vec![bounds]);
        d.record(Some(a));
        d.record(Some(b));
        assert_eq!(
            d.regions(1, Some(c), bounds),
            vec![b, Rectangle::new((1915, 1075).into(), (5, 5).into())]
        );
        assert_eq!(d.regions(2, None, bounds), vec![a]);
        assert_eq!(d.regions(0, Some(c), bounds), vec![bounds]);
        assert_eq!(d.regions(3, Some(c), bounds), vec![bounds]);
    }
}
