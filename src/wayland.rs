use std::time::{Duration, Instant};

use smithay::{
    delegate_compositor, delegate_output, delegate_shm, delegate_viewporter,
    desktop::{PopupManager, Space, Window},
    input::{
        SeatState,
        keyboard::{KeyboardHandle, XkbConfig},
        pointer::{CursorImageStatus, PointerHandle},
    },
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::wayland_server::{
        Client, DisplayHandle,
        backend::ClientData,
        protocol::{wl_buffer::WlBuffer, wl_surface::WlSurface},
    },
    utils::{Logical, Physical, Point, Rectangle, Size, Transform},
    wayland::{
        buffer::BufferHandler,
        compositor::{CompositorClientState, CompositorHandler, CompositorState},
        output::OutputHandler,
        selection::data_device::DataDeviceState,
        shell::xdg::XdgShellState,
        shm::{ShmHandler, ShmState},
        viewporter::ViewporterState,
    },
};

use crate::{
    preferences::Appearance,
    shell::{
        dock::{Action as DockAction, DockHits},
        launch::{self, App, Exit, Target},
        motion::{LAUNCH_TIMEOUT, Launch, Opening, WindowPlacement},
        status::{self, Action, Panel, Status},
        workspaces::{WORKSPACE_COUNT, Workspaces},
    },
};

mod clipboard;
mod dmabuf;
mod input;
mod lock;
pub(crate) mod overview;
mod windows;

pub use input::Shortcut;
pub use windows::WindowScene;

#[derive(Default)]
pub struct ClientState {
    compositor: CompositorClientState,
}

impl ClientData for ClientState {}

pub struct State {
    compositor: CompositorState,
    shm: ShmState,
    dmabuf: dmabuf::Buffers,
    display: DisplayHandle,
    data_device: DataDeviceState,
    output: Output,
    spaces: [Space<Window>; WORKSPACE_COUNT],
    opening_windows: Vec<(Window, Opening)>,
    placement_motion: Vec<(Window, WindowPlacement)>,
    minimize_motion: Vec<(Window, crate::shell::timeline::Animation)>,
    minimize_anchors: Vec<(Window, Point<f64, Logical>)>,
    dragged_window: Option<windows::WindowDrag>,
    resizing_window: Option<Window>,
    overview: overview::Overview,
    switching_windows: bool,
    minimized_windows: Vec<Window>,
    dock_cycle: Vec<Window>,
    pending_launches: [Option<Launch>; App::ALL.len()],
    pending_desktop: std::collections::HashMap<String, (Instant, usize)>,
    installed_desktop_ids: std::collections::HashSet<String>,
    pub notice: Option<(String, &'static str, Instant)>,
    pub status_panel: Panel,
    pub status_hovered: Option<Action>,
    pub status_focus: Option<Action>,
    pub desktop_controls: crate::preferences::DesktopControls,
    pub panel_swipe: Option<status::Swipe>,
    pub panel_mix: f64,
    pub panel_settle: Option<Duration>,
    status_pressed: Option<Action>,
    pub status_slider: Option<(status::SliderKind, u8)>,
    pub pending_sliders: [Option<(u8, Instant)>; 2],
    pub tray_request: Option<u64>,
    tray_sequence: u64,
    pub tray_path: Vec<i32>,
    pub tray_page: usize,
    pub status_error: Option<&'static str>,
    pub native_session: bool,
    pub notifications: std::rc::Rc<std::cell::RefCell<crate::notifications::Center>>,
    pub notifications_available: bool,
    pub notification_page: usize,
    pub notification_hits: crate::shell::notifications::Hits,
    lock: lock::Lock,
    pub status_hits: Option<(Rectangle<i32, Physical>, Rectangle<i32, Physical>)>,
    desktop_hidden: [Vec<Window>; WORKSPACE_COUNT],
    super_pending: bool,
    pub taskbar_revealed: bool,
    pub taskbar_height: i32,
    pub(crate) host_focused: bool,
    last_activity: Instant,
    idle_lock_minutes: u64,
    pub workspaces: Workspaces,
    workspace_swipe: crate::shell::workspaces::Swipe,
    overview_pinch: crate::shell::workspaces::Pinch,
    popups: PopupManager,
    xdg_shell: XdgShellState,
    seat_state: SeatState<Self>,
    keyboard: KeyboardHandle<Self>,
    pointer: PointerHandle<Self>,
    cursor: CursorImageStatus,
    intercepted_keys: std::collections::HashSet<u32>,
    pub redraw: bool,
    pub cursor_redraw: bool,
    pub surface_epoch: u64,
    pub close_event: Option<(smithay::backend::renderer::element::Id, usize, Instant)>,
    pub surface_epochs: std::collections::HashMap<smithay::backend::renderer::element::Id, u64>,
    pub closed: bool,
    pub pending_clients: bool,
    pub dock_hits: Option<DockHits>,
    pub dock_reserve: i32,
    pub dock_pressed: Option<DockAction>,
    pub dock_menu: Option<crate::shell::dock_menu::Menu>,
    dock_menu_press: Option<Option<usize>>,
    dock_right_pressed: bool,
    pub dock_pins: Vec<crate::preferences::DockPin>,
    pub status: Status,
    pub controls: Option<crate::system_controls::Controls>,
    pub control_snapshot: crate::system_controls::Snapshot,
    pub display_brightness: u8,
    pub overlay: crate::shell::overlay::Overlay,
    held_control: Option<(u32, crate::system_controls::Action, Instant)>,
    pub appearance: Appearance,
}

impl State {
    pub fn new(
        display: &DisplayHandle,
        size: Size<i32, Physical>,
    ) -> Result<Self, smithay::input::keyboard::Error> {
        Self::with_output(
            display,
            "Vantage-Nested".into(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "Vantage".into(),
                model: "Nested window".into(),
            },
            Mode {
                size,
                refresh: 60_000,
            },
        )
    }

    pub fn with_output(
        display: &DisplayHandle,
        name: String,
        properties: PhysicalProperties,
        mode: Mode,
    ) -> Result<Self, smithay::input::keyboard::Error> {
        let output = Output::new(name, properties);
        output.create_global::<Self>(display);
        output.change_current_state(
            None,
            Some(Transform::Normal),
            Some(Scale::Integer(1)),
            Some((0, 0).into()),
        );
        let spaces = std::array::from_fn(|_| {
            let mut space = Space::default();
            space.map_output(&output, (0, 0));
            space
        });
        let mut seat_state = SeatState::new();
        let mut seat = seat_state.new_wl_seat(display, "Vantage");
        let keyboard_file = std::fs::read_to_string("/etc/default/keyboard").unwrap_or_default();
        let [model, layout, variant, options] = keyboard_settings(&keyboard_file);
        let keyboard = seat
            .add_keyboard(
                XkbConfig {
                    model: &model,
                    layout: &layout,
                    variant: &variant,
                    options: (!options.is_empty()).then_some(options),
                    ..XkbConfig::default()
                },
                250,
                30,
            )
            .or_else(|error| {
                eprintln!("Could not use the system keyboard layout {layout:?}: {error}");
                seat.add_keyboard(XkbConfig::default(), 250, 30)
            })?;
        let pointer = seat.add_pointer();
        ViewporterState::new::<Self>(display);
        let mut state = Self {
            spaces,
            opening_windows: Vec::new(),
            placement_motion: Vec::new(),
            minimize_motion: Vec::new(),
            minimize_anchors: Vec::new(),
            dragged_window: None,
            resizing_window: None,
            overview: overview::Overview::default(),
            switching_windows: false,
            minimized_windows: Vec::new(),
            dock_cycle: Vec::new(),
            pending_launches: [None; App::ALL.len()],
            pending_desktop: Default::default(),
            installed_desktop_ids: launch::installed_desktop_ids(),
            notice: None,
            status_panel: Panel::Closed,
            status_hovered: None,
            status_focus: None,
            desktop_controls: crate::preferences::desktop_controls(),
            panel_swipe: None,
            panel_mix: 0.0,
            panel_settle: None,
            status_pressed: None,
            status_slider: None,
            pending_sliders: [None; 2],
            tray_request: None,
            tray_sequence: 0,
            tray_path: Vec::new(),
            tray_page: 0,
            status_error: None,
            native_session: false,
            notifications: Default::default(),
            notifications_available: false,
            notification_page: 0,
            notification_hits: Default::default(),
            lock: lock::Lock::new(),
            status_hits: None,
            desktop_hidden: Default::default(),
            super_pending: false,
            taskbar_revealed: false,
            taskbar_height: status::BAR_HEIGHT as i32,
            host_focused: true,
            last_activity: Instant::now(),
            idle_lock_minutes: crate::preferences::idle_lock_minutes(),
            workspaces: Workspaces::default(),
            workspace_swipe: Default::default(),
            overview_pinch: Default::default(),
            popups: PopupManager::default(),
            xdg_shell: XdgShellState::new::<Self>(display),
            seat_state,
            keyboard,
            pointer,
            cursor: CursorImageStatus::default_named(),
            intercepted_keys: Default::default(),
            compositor: CompositorState::new::<Self>(display),
            shm: ShmState::new::<Self>(display, Vec::new()),
            dmabuf: dmabuf::Buffers::new(),
            redraw: true,
            cursor_redraw: false,
            surface_epoch: 0,
            close_event: None,
            surface_epochs: Default::default(),
            closed: false,
            pending_clients: false,
            dock_hits: None,
            dock_reserve: status::BAR_HEIGHT as i32,
            dock_pressed: None,
            dock_menu: None,
            dock_menu_press: None,
            dock_right_pressed: false,
            dock_pins: crate::preferences::dock_pins(),
            status: Status::read(),
            controls: None,
            control_snapshot: Default::default(),
            display_brightness: crate::preferences::brightness(),
            overlay: Default::default(),
            held_control: None,
            appearance: crate::console::desktop_appearance(),
            display: display.clone(),
            data_device: DataDeviceState::new::<Self>(display),
            output,
        };
        state.set_output_mode(mode);
        Ok(state)
    }

    fn start_app(&mut self, app: App, open: impl FnOnce(Target, Instant) -> std::io::Result<()>) {
        if self.focus_dock_window(&Target::BuiltIn(app))
            || self.pending_launches[app.index()].is_some()
        {
            return;
        }
        let Some(dock) = &self.dock_hits else {
            return;
        };
        let launch = Launch {
            app,
            started: Instant::now(),
            anchor: dock.anchor(app.index()),
            workspace: self.workspaces.active,
        };
        self.notice = None;
        match open(Target::BuiltIn(app), launch.started) {
            Ok(()) => self.pending_launches[app.index()] = Some(launch),
            Err(error) => {
                eprintln!("Could not open {}: {error}", app.name());
                self.show_notice(app.name().into(), "The app could not be started.");
            }
        }
        self.redraw = true;
    }

    fn start_pinned(
        &mut self,
        id: String,
        open: impl FnOnce(Target, Instant) -> std::io::Result<()>,
    ) {
        let target = Target::Desktop(id.clone());
        if self.focus_dock_window(&target) || self.pending_desktop.contains_key(&id) {
            return;
        }
        self.notice = None;
        let now = Instant::now();
        match open(target, now) {
            Ok(()) => {
                self.pending_desktop
                    .insert(id, (now, self.workspaces.active));
            }
            Err(error) => {
                eprintln!("Could not open {id}: {error}");
                self.show_notice(launch::desktop_name(&id), "The app could not be started.");
            }
        }
        self.redraw = true;
    }

    fn show_notice(&mut self, name: String, message: &'static str) {
        self.notice = Some((name, message, Instant::now() + Duration::from_secs(5)));
        self.redraw = true;
    }

    pub fn launch_exited(&mut self, exit: Exit) {
        match exit.target {
            Target::BuiltIn(app) => {
                let pending = &mut self.pending_launches[app.index()];
                if pending.is_some_and(|launch| launch.started == exit.started) {
                    *pending = None;
                    self.show_notice(app.name().into(), exit.message);
                }
            }
            Target::Desktop(id) => {
                if self
                    .pending_desktop
                    .get(&id)
                    .is_some_and(|(started, _)| *started == exit.started)
                {
                    self.pending_desktop.remove(&id);
                    self.show_notice(launch::desktop_name(&id), exit.message);
                }
            }
        }
    }

    pub fn finish_shell_frame(&mut self, now: Instant) {
        let pending_before = self.pending_desktop.len();
        self.pending_desktop
            .retain(|_, (started, _)| now < *started + LAUNCH_TIMEOUT);
        self.redraw |= pending_before != self.pending_desktop.len();
        for app in App::ALL {
            let pending = &mut self.pending_launches[app.index()];
            if pending.is_some_and(|launch| now >= launch.started + LAUNCH_TIMEOUT) {
                *pending = None;
                self.show_notice(
                    app.name().into(),
                    "No window appeared. Click the taskbar icon to retry.",
                );
            }
        }
    }

    pub fn shell_is_animating(&self) -> bool {
        !self.appearance.reduce_motion && self.pending_launches.iter().any(Option::is_some)
    }

    pub fn dock_launch_intensity(&self, now: Instant) -> (f32, f32) {
        let strength = |app: App| {
            self.pending_launches[app.index()].map_or(0.0, |launch| {
                if self.appearance.reduce_motion {
                    return 0.8;
                }
                let elapsed = now.saturating_duration_since(launch.started).as_secs_f32();
                0.65 + 0.35 * (elapsed * 9.0).cos()
            })
        };
        (strength(App::Console), strength(App::Files))
    }

    pub fn launch_tiles(
        &self,
        now: Instant,
    ) -> impl Iterator<Item = (App, Rectangle<f64, Logical>, f32)> + '_ {
        self.pending_launches
            .iter()
            .flatten()
            .filter(|launch| {
                !self.appearance.reduce_motion && launch.workspace == self.workspaces.active
            })
            .map(move |launch| (launch.app, launch.tile(now), 1.0))
    }

    fn status_at(&self, point: Point<f64, Logical>) -> bool {
        self.notification_hits.banner_contains(point)
            || self.status_hits.is_some_and(|(bar, panel)| {
                bar.to_f64().to_logical(1.0).contains(point)
                    || (self.status_panel.open() && panel.to_f64().to_logical(1.0).contains(point))
            })
    }

    fn status_action_at(&self, point: Point<f64, Logical>) -> Option<Action> {
        if let Some(action) = self.notification_hits.banner_action(point) {
            return Some(action);
        }
        self.status_hits.and_then(|hits| {
            if self.status_panel == Panel::Notifications
                && let Some(action) = self.notification_hits.action_at(hits.1, point)
            {
                return Some(action);
            }
            let action = status::action_at(
                hits,
                point,
                self.status_panel,
                self.native_session,
                &self.desktop_controls,
            )?;
            match action {
                Action::TrayRow(index) => self
                    .control_snapshot
                    .items
                    .get(index)
                    .map(|(id, _)| Action::TrayOpen(*id)),
                Action::TrayMenuRow(index) => {
                    let (menu, entries) = status::tray_entries(
                        &self.control_snapshot,
                        self.tray_request,
                        &self.tray_path,
                    )?;
                    let entry = entries.get(self.tray_page * status::TRAY_PAGE_SIZE + index)?;
                    (entry.enabled && !entry.separator).then_some(Action::TrayEntry(
                        menu.request_id,
                        menu.generation,
                        entry.id,
                        entry.submenu,
                    ))
                }
                Action::TrayPage(delta) => {
                    let (_, entries) = status::tray_entries(
                        &self.control_snapshot,
                        self.tray_request,
                        &self.tray_path,
                    )?;
                    let next = self.tray_page.checked_add_signed(isize::from(delta))?;
                    (next * status::TRAY_PAGE_SIZE < entries.len()).then_some(action)
                }
                Action::Notifications | Action::NotificationQuiet
                    if !self.notifications_available =>
                {
                    None
                }
                Action::System(crate::system_controls::Action::Mute)
                    if self.control_snapshot.volume.is_none() =>
                {
                    None
                }
                Action::System(crate::system_controls::Action::BatterySaver)
                    if self.control_snapshot.battery_saver.is_none() =>
                {
                    None
                }
                other => Some(other),
            }
        })
    }

    pub fn notifications_private(&self, now: Instant) -> bool {
        self.lock_active() || self.unlock_amount(now) > 0.0
    }

    pub fn refresh_preferences(&mut self) {
        self.check_locker();
        if self.status_panel != Panel::TrayMenu && self.tray_request.is_some() {
            self.close_tray_menu();
        }
        if let Some(snapshot) = self
            .controls
            .as_ref()
            .and_then(|controls| controls.snapshot())
            && self.control_snapshot != snapshot
        {
            self.control_snapshot = snapshot;
            if let Some(request) = self.tray_request {
                if matches!(&self.control_snapshot.tray_menu,Some(crate::system_controls::TrayMenuState::Unavailable {request_id}) if *request_id == request)
                {
                    self.close_tray_menu();
                    self.status_panel = Panel::Tray;
                } else if let Some((_, entries)) =
                    status::tray_entries(&self.control_snapshot, self.tray_request, &self.tray_path)
                {
                    self.tray_page = self
                        .tray_page
                        .min(entries.len().saturating_sub(1) / status::TRAY_PAGE_SIZE);
                } else if self
                    .control_snapshot
                    .tray_menu
                    .as_ref()
                    .is_some_and(|menu| menu.request_id() == request)
                {
                    self.tray_path.clear();
                    self.tray_page = 0;
                }
            }
            self.redraw = true;
        }
        let timeout = crate::preferences::idle_lock_minutes();
        let now = Instant::now();
        for (kind, current, failed) in [
            (
                status::SliderKind::Brightness,
                self.control_snapshot.backlight,
                self.control_snapshot.backlight_error,
            ),
            (
                status::SliderKind::Volume,
                self.control_snapshot.volume,
                self.control_snapshot.volume_error,
            ),
        ] {
            let pending = &mut self.pending_sliders[kind.index()];
            if pending.is_some_and(|(value, sent)| {
                let elapsed = now.saturating_duration_since(sent);
                elapsed >= Duration::from_secs(2)
                    || (elapsed >= Duration::from_millis(150) && (failed || current == Some(value)))
            }) {
                *pending = None;
                self.redraw |= self.status_panel.has_sliders();
            }
        }
        if timeout != self.idle_lock_minutes {
            self.idle_lock_minutes = timeout;
            self.last_activity = now;
        }
        if self.native_session
            && self.host_focused
            && !self.lock_active()
            && crate::power::idle_due(self.last_activity, now, timeout)
        {
            // Never repeatedly attempt an unavailable PAM lock.
            self.last_activity = now;
            if lock::local_password_missing() {
                eprintln!("Automatic lock unavailable: no local password");
            } else if let Err(error) = self.start_locker() {
                eprintln!("Automatic lock unavailable: {error}");
            }
        }
        let pins = crate::preferences::dock_pins();
        if self.dock_pins != pins {
            self.dock_pins = pins;
            self.installed_desktop_ids = launch::installed_desktop_ids();
            self.dock_hits = None;
            self.dock_pressed = None;
            self.dock_menu = None;
            self.redraw = true;
        }
        let controls = crate::preferences::desktop_controls();
        if controls != self.desktop_controls {
            let tiles_changed = controls.tiles != self.desktop_controls.tiles;
            if self.desktop_controls.dock_alignment != controls.dock_alignment
                || self.desktop_controls.dock_size != controls.dock_size
            {
                self.dock_hits = None;
                self.dock_pressed = None;
                self.dock_menu = None;
                self.dock_menu_press = None;
            }
            if self.desktop_controls.auto_hide != controls.auto_hide {
                self.taskbar_revealed = false;
            }
            self.desktop_controls = controls;
            self.workspace_swipe.cancel();
            self.overview_pinch.cancel();
            self.panel_swipe = None;
            if tiles_changed && self.status_panel == Panel::Settings {
                self.status_focus = None;
                self.status_hovered = None;
                self.status_pressed = None;
                self.status_slider = None;
            }
            self.redraw = true;
        }
        let appearance = crate::preferences::display_appearance(self.status.local_minutes);
        if self.appearance != appearance {
            self.appearance = appearance;
            self.refresh_status();
            if appearance.reduce_motion {
                self.workspaces.settle();
                self.overview.settle();
                self.opening_windows.clear();
                self.placement_motion.clear();
                self.minimize_motion.clear();
                self.minimize_anchors.clear();
            }
            self.redraw = true;
        }
        self.finish_shell_frame(Instant::now());
        let brightness = crate::preferences::brightness();
        if self.display_brightness != brightness {
            self.display_brightness = brightness;
            self.redraw = true;
        }
    }

    pub fn refresh_status(&mut self) {
        if self
            .notice
            .as_ref()
            .is_some_and(|(_, _, until)| Instant::now() >= *until)
        {
            self.notice = None;
            self.redraw = true;
        }
        let status = Status::read();
        if status != self.status {
            self.status = status;
            self.redraw = true;
        }
    }

    pub fn resize_output(&mut self, size: Size<i32, Physical>, refresh: i32) {
        self.set_output_mode(Mode { size, refresh });
    }

    fn set_output_mode(&mut self, mode: Mode) {
        if mode.size.w <= 0 || mode.size.h <= 0 {
            return;
        }
        let previous = self.output.current_mode();
        if previous == Some(mode) {
            return;
        }
        self.dock_menu = None;
        self.status_slider = None;
        self.panel_swipe = None;
        self.output.set_preferred(mode);
        self.output
            .change_current_state(Some(mode), None, None, None);
        if let Some(previous) = previous {
            self.output.delete_mode(previous);
        }
        if previous.is_none_or(|previous| previous.size != mode.size) {
            self.center_windows();
        }
        self.redraw = true;
    }
}

impl AsMut<State> for State {
    fn as_mut(&mut self) -> &mut State {
        self
    }
}

impl CompositorHandler for State {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor
    }

    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        &client
            .get_data::<ClientState>()
            .expect("registered Vantage client")
            .compositor
    }

    fn commit(&mut self, surface: &WlSurface) {
        smithay::backend::renderer::utils::on_commit_buffer_handler::<Self>(surface);
        self.surface_committed(surface);
    }

    fn destroyed(&mut self, surface: &WlSurface) {
        self.surface_epochs
            .remove(&smithay::backend::renderer::element::Id::from_wayland_resource(surface));
        self.surface_epoch = self.surface_epoch.wrapping_add(1);
        self.redraw = true;
    }
}

impl BufferHandler for State {
    fn buffer_destroyed(&mut self, _: &WlBuffer) {}
}

impl ShmHandler for State {
    fn shm_state(&self) -> &ShmState {
        &self.shm
    }
}

impl OutputHandler for State {}

delegate_compositor!(State);
delegate_output!(State);
delegate_shm!(State);
delegate_viewporter!(State);

/// Reads XKB model, layout, variant and options from Debian's keyboard(5) file.
fn keyboard_settings(file: &str) -> [String; 4] {
    let mut values: [String; 4] = Default::default();
    for line in file.lines() {
        let Some((key, value)) = line.trim().split_once('=') else {
            continue;
        };
        let index = match key.trim() {
            "XKBMODEL" => 0,
            "XKBLAYOUT" => 1,
            "XKBVARIANT" => 2,
            "XKBOPTIONS" => 3,
            _ => continue,
        };
        values[index] = value.trim().trim_matches(['"', '\'']).to_owned();
    }
    values
}

#[cfg(test)]
mod tests {
    #[test]
    fn keyboard_settings_follow_the_installed_layout() {
        let file = "# KEYBOARD CONFIGURATION FILE\nXKBMODEL=\"pc105\"\nXKBLAYOUT=\"de,us\"\nXKBVARIANT=\"nodeadkeys,\"\nXKBOPTIONS='grp:alt_shift_toggle'\nBACKSPACE=\"guess\"\n";
        assert_eq!(
            super::keyboard_settings(file),
            ["pc105", "de,us", "nodeadkeys,", "grp:alt_shift_toggle"].map(String::from)
        );
        assert_eq!(super::keyboard_settings(""), <[String; 4]>::default());
    }
}
