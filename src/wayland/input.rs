use std::{
    io,
    time::{Duration, Instant},
};

use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, GestureBeginEvent,
        GestureEndEvent, GesturePinchUpdateEvent, GestureSwipeUpdateEvent, InputBackend,
        InputEvent, KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent,
        PointerMotionEvent,
    },
    delegate_seat,
    input::{
        Seat, SeatHandler, SeatState,
        keyboard::{FilterResult, keysyms},
        pointer::{AxisFrame, ButtonEvent, CursorImageStatus, MotionEvent},
    },
    reexports::wayland_server::{Resource, protocol::wl_surface::WlSurface},
    utils::{Logical, Point, SERIAL_COUNTER, Serial},
    wayland::selection::data_device::set_data_device_focus,
};

use crate::{
    desktop::Tool,
    preferences::HotCorner,
    shell::{
        dock::Action as DockAction,
        launch::Target,
        status::{self, Action, Panel, SliderKind},
    },
    system_controls::{Action as SystemAction, KeyboardBacklight},
};

use super::State;

pub(super) const BUTTON_LEFT: u32 = 0x110;
const BUTTON_RIGHT: u32 = 0x111;

#[derive(Clone, Copy)]
pub enum Shortcut {
    SwitchVt(i32),
}

fn laptop_hotkey(symbol: u32) -> Option<SystemAction> {
    match symbol {
        keysyms::KEY_XF86AudioLowerVolume => Some(SystemAction::Volume(-5)),
        keysyms::KEY_XF86AudioRaiseVolume => Some(SystemAction::Volume(5)),
        keysyms::KEY_XF86AudioMute => Some(SystemAction::Mute),
        keysyms::KEY_XF86AudioMicMute => Some(SystemAction::MicMute),
        keysyms::KEY_XF86MonBrightnessDown => Some(SystemAction::Backlight(-5)),
        keysyms::KEY_XF86MonBrightnessUp => Some(SystemAction::Backlight(5)),
        keysyms::KEY_XF86KbdBrightnessDown => {
            Some(SystemAction::KeyboardBacklight(KeyboardBacklight::Down))
        }
        keysyms::KEY_XF86KbdBrightnessUp => {
            Some(SystemAction::KeyboardBacklight(KeyboardBacklight::Up))
        }
        keysyms::KEY_XF86KbdLightOnOff => {
            Some(SystemAction::KeyboardBacklight(KeyboardBacklight::Cycle))
        }
        keysyms::KEY_XF86AudioPrev => Some(SystemAction::Previous),
        keysyms::KEY_XF86AudioPlay => Some(SystemAction::PlayPause),
        keysyms::KEY_XF86AudioPause => Some(SystemAction::Pause),
        keysyms::KEY_XF86AudioStop => Some(SystemAction::Stop),
        keysyms::KEY_XF86AudioNext => Some(SystemAction::Next),
        _ => None,
    }
}

impl State {
    pub fn pointer_location(&self) -> Point<f64, Logical> {
        self.pointer.current_location()
    }

    pub fn cursor(&self) -> &CursorImageStatus {
        &self.cursor
    }

    fn enter_overview_corner(&mut self, location: Point<f64, Logical>) {
        let corner = self.desktop_controls.overview_corner;
        if corner == HotCorner::Off
            || !self.host_focused
            || self.overview.open
            || self.pointer.is_grabbed()
            || self.status_panel.open()
            || self.dock_menu.is_some()
            || self.status_pressed.is_some()
            || self.dock_pressed.is_some()
            || self.dragged_window.is_some()
            || self.resizing_window.is_some()
            || self.fullscreen_visible(Instant::now())
        {
            return;
        }
        let Some(output) = self.spaces[self.workspaces.active].output_geometry(&self.output) else {
            return;
        };
        let in_corner = |point: Point<f64, Logical>| {
            let x = point.x - f64::from(output.loc.x);
            let y = point.y - f64::from(output.loc.y);
            let left = (0.0..4.0).contains(&x);
            let right = (f64::from(output.size.w - 4)..f64::from(output.size.w)).contains(&x);
            let top = (0.0..4.0).contains(&y);
            let bottom = (f64::from(output.size.h - 4)..f64::from(output.size.h)).contains(&y);
            match corner {
                HotCorner::Off => false,
                HotCorner::TopLeft => top && left,
                HotCorner::TopRight => top && right,
                HotCorner::BottomLeft => bottom && left,
                HotCorner::BottomRight => bottom && right,
            }
        };
        if in_corner(location) && !in_corner(self.pointer_location()) {
            self.set_overview(true);
        }
    }

    fn move_pointer(&mut self, location: Point<f64, Logical>, serial: Serial, time: u32) {
        let pointer = self.pointer.clone();
        if self.lock_active() {
            pointer.motion(
                self,
                None,
                &MotionEvent {
                    location,
                    serial,
                    time,
                },
            );
            pointer.frame(self);
            self.lock_pointer_moved();
            return;
        }
        if self.desktop_controls.auto_hide
            && let Some(mode) = self.output.current_mode()
        {
            let edge = location.y >= f64::from(mode.size.h - 2);
            let on_bar = self
                .status_hits
                .is_some_and(|(bar, _)| bar.to_f64().to_logical(1.).contains(location));
            let shown = edge || on_bar;
            self.redraw |= self.taskbar_revealed != shown;
            self.taskbar_revealed = shown;
        }
        self.redraw |= self
            .dock_hits
            .as_ref()
            .is_some_and(|dock| dock.slot_at(pointer.current_location()) != dock.slot_at(location));
        if let Some(menu) = &self.dock_menu {
            self.redraw |= menu.hit(pointer.current_location()) != menu.hit(location);
        }
        if matches!(
            self.dock_pressed,
            Some(DockAction::Launch(Target::Desktop(_)))
        ) {
            self.redraw |= pointer.current_location() != location;
        }
        if let Some((kind, old)) = self.status_slider
            && let Some((_, popup)) = self.status_hits
        {
            let value = status::slider_value(
                popup,
                location,
                kind,
                self.control_snapshot.backlight.is_some(),
            );
            self.redraw |= old != value;
            self.status_slider = Some((kind, value));
        }
        self.enter_overview_corner(location);
        self.move_dragged_window(location);
        self.resize_dragged_window(location);
        let hovered = self.status_action_at(location);
        if !matches!(hovered, Some(Action::Workspace(_))) {
            self.workspaces.reset_wheel();
        }
        self.redraw |= self.status_hovered != hovered;
        self.status_hovered = hovered;
        let on_dock = self
            .dock_hits
            .as_ref()
            .is_some_and(|dock| dock.contains(location));
        let surface = if self.overview.open
            || self.dock_menu.is_some()
            || self.dock_menu_press.is_some()
            || (!pointer.is_grabbed()
                && (on_dock
                    || self.status_at(location)
                    || self.dock_pressed.is_some()
                    || self.status_slider.is_some()))
        {
            None
        } else {
            self.surface_under(location)
        };
        pointer.motion(
            self,
            surface,
            &MotionEvent {
                location,
                serial,
                time,
            },
        );
        pointer.frame(self);
    }
    pub fn host_focus(&mut self, focused: bool) {
        self.host_focused = focused;
        self.workspace_swipe.cancel();
        self.overview_pinch.cancel();
        self.last_activity = Instant::now();
        if focused {
            let keyboard = self.keyboard.clone();
            if keyboard.current_focus().is_none() {
                self.focus_last_window();
            }
        } else {
            self.redraw |= self.dock_pressed.take().is_some();
            self.status_pressed = None;
            self.status_slider = None;
            self.redraw |= self.panel_swipe.take().is_some();
            if self.status_panel == Panel::TrayMenu {
                self.status_panel = Panel::Closed;
                self.close_tray_menu();
            }
            self.dock_menu = None;
            self.dock_menu_press = None;
            self.dock_right_pressed = false;
            if self.switching_windows {
                self.toggle_overview();
            }
            self.dragged_window = None;
            self.finish_resize();
            let keyboard = self.keyboard.clone();
            keyboard.set_focus(self, None, SERIAL_COUNTER.next_serial());
            // The host can deliver the releases to another window or VT.
            for key in keyboard.pressed_keys() {
                keyboard.input::<(), _>(
                    self,
                    key,
                    KeyState::Released,
                    SERIAL_COUNTER.next_serial(),
                    0,
                    |_, _, _| FilterResult::Forward,
                );
            }
            self.intercepted_keys.clear();
            self.held_control = None;
            self.overlay = Default::default();
            self.super_pending = false;
            self.cancel_lock_pointer_wake();
        }
    }

    pub fn input<I: InputBackend>(
        &mut self,
        input: InputEvent<I>,
        launchers: (
            impl FnOnce(Target, Instant) -> io::Result<()>,
            impl Fn(Tool) -> io::Result<()>,
        ),
        shortcut: Option<&mut dyn FnMut(Shortcut)>,
    ) {
        let keyboard = self.keyboard.clone();
        let pointer = self.pointer.clone();
        let serial = SERIAL_COUNTER.next_serial();
        let (open_app, open_tool) = launchers;
        if self.host_focused
            && matches!(
                &input,
                InputEvent::Keyboard { .. }
                    | InputEvent::PointerMotion { .. }
                    | InputEvent::PointerMotionAbsolute { .. }
                    | InputEvent::PointerButton { .. }
                    | InputEvent::PointerAxis { .. }
                    | InputEvent::GestureSwipeBegin { .. }
                    | InputEvent::GestureSwipeUpdate { .. }
                    | InputEvent::GestureSwipeEnd { .. }
                    | InputEvent::GesturePinchBegin { .. }
                    | InputEvent::GesturePinchUpdate { .. }
                    | InputEvent::GesturePinchEnd { .. }
            )
        {
            self.last_activity = Instant::now();
        }

        if self.lock_active()
            && !matches!(
                input,
                InputEvent::PointerMotion { .. } | InputEvent::PointerMotionAbsolute { .. }
            )
        {
            if let InputEvent::PointerButton { ref event } = input
                && self.host_focused
                && event.button_code() == BUTTON_LEFT
                && event.state() == ButtonState::Pressed
            {
                self.lock_click();
            }
            if let InputEvent::Keyboard { ref event } = input
                && self.host_focused
            {
                let state = event.state();
                let code = event.key_code();
                let key = keyboard.input(
                    self,
                    code,
                    state,
                    serial,
                    event.time_msec(),
                    |data, modifiers, key| {
                        let new_press = if state == KeyState::Pressed {
                            data.intercepted_keys.insert(code.raw())
                        } else {
                            data.intercepted_keys.remove(&code.raw());
                            false
                        };
                        let symbol = key.modified_sym();
                        let character = if modifiers.ctrl || modifiers.logo {
                            None
                        } else {
                            symbol.key_char()
                        };
                        let shortcut = modifiers.ctrl || modifiers.logo || modifiers.alt;
                        FilterResult::Intercept(new_press.then_some((
                            symbol.raw(),
                            character,
                            shortcut,
                        )))
                    },
                );
                if let Some(Some((symbol, character, shortcut))) = key {
                    self.lock_key(symbol, character, shortcut);
                }
            }
            return;
        }

        match input {
            InputEvent::GesturePinchBegin { event } => {
                self.workspace_swipe.cancel();
                self.overview_pinch.begin(
                    event.fingers(),
                    self.desktop_controls.overview_pinch
                        && self.host_focused
                        && !pointer.is_grabbed()
                        && !self.status_panel.open()
                        && self.dock_menu.is_none()
                        && self.dragged_window.is_none()
                        && self.resizing_window.is_none(),
                );
            }
            InputEvent::GesturePinchUpdate { event } => self.overview_pinch.update(event.scale()),
            InputEvent::GesturePinchEnd { event } => {
                let cancel = event.cancelled()
                    || !self.host_focused
                    || pointer.is_grabbed()
                    || self.status_panel.open()
                    || self.dock_menu.is_some()
                    || self.dragged_window.is_some()
                    || self.resizing_window.is_some();
                if let Some(open) = self.overview_pinch.end(cancel)
                    && open != self.overview.open
                {
                    self.set_overview(open);
                }
            }
            InputEvent::GestureSwipeBegin { event } => {
                self.overview_pinch.cancel();
                self.panel_swipe = None;
                if event.fingers() == 3
                    && self.desktop_controls.panel_swipe
                    && self.host_focused
                    && !pointer.is_grabbed()
                    && self.status_panel.is_center()
                    && self.notifications_available
                    && !self.appearance.reduce_motion
                    && self.status_slider.is_none()
                    && let Some((_, popup)) = self.status_hits
                    && popup
                        .to_f64()
                        .to_logical(1.0)
                        .contains(self.pointer_location())
                {
                    self.panel_swipe = Some(status::Swipe::new(
                        self.panel_mix,
                        popup.size.w,
                        Instant::now(),
                    ));
                    self.workspace_swipe.cancel();
                    return;
                }
                self.workspace_swipe.begin(
                    event.fingers(),
                    self.desktop_controls.workspace_swipe
                        && self.host_focused
                        && !pointer.is_grabbed()
                        && !self.status_panel.open()
                        && self.dock_menu.is_none()
                        && self.dragged_window.is_none()
                        && self.resizing_window.is_none(),
                );
            }
            InputEvent::GestureSwipeUpdate { event } => {
                if let Some(swipe) = &mut self.panel_swipe {
                    swipe.update(event.delta_x(), event.delta_y(), Instant::now());
                    self.redraw = true;
                } else {
                    self.workspace_swipe
                        .update(event.delta_x(), event.delta_y());
                }
            }
            InputEvent::GestureSwipeEnd { event } => {
                if let Some(swipe) = self.panel_swipe.take() {
                    let (next, duration) = swipe.end(
                        self.status_panel,
                        event.cancelled() || !self.host_focused,
                        Instant::now(),
                    );
                    if next != self.status_panel {
                        self.status_panel = next;
                        self.notification_page = 0;
                        self.status_focus = None;
                    }
                    self.panel_settle = Some(duration);
                    self.redraw = true;
                    return;
                }
                let cancel = event.cancelled()
                    || !self.host_focused
                    || pointer.is_grabbed()
                    || self.status_panel.open()
                    || self.dock_menu.is_some()
                    || self.dragged_window.is_some()
                    || self.resizing_window.is_some();
                use crate::shell::workspaces::SwipeAction;
                match self.workspace_swipe.end(cancel, self.workspaces.active) {
                    Some(SwipeAction::Workspace(index)) if !self.overview.open => {
                        self.select_workspace(index)
                    }
                    Some(SwipeAction::Up) if !self.overview.open => self.set_overview(true),
                    Some(SwipeAction::Down) if self.overview.open => self.set_overview(false),
                    Some(SwipeAction::Down) => self.show_desktop(),
                    _ => (),
                }
            }
            InputEvent::Keyboard { event } => {
                if !self.host_focused {
                    return;
                }
                let code = event.key_code();
                let state = event.state();
                let mut request_lock = false;
                let action = keyboard.input(
                    self,
                    code,
                    state,
                    serial,
                    event.time_msec(),
                    |data, modifiers, key| {
                        let logo = matches!(
                            key.modified_sym().raw(),
                            keysyms::KEY_Super_L | keysyms::KEY_Super_R
                        );
                        if state == KeyState::Pressed {
                            data.super_pending =
                                logo && !modifiers.alt && !modifiers.ctrl && !modifiers.shift;
                        } else if logo && std::mem::take(&mut data.super_pending) {
                            data.apply_status_action(Action::Launch(Tool::Apps), &open_tool);
                        }
                        if state == KeyState::Released && data.switching_windows && !modifiers.alt {
                            data.choose_overview(data.overview.selected);
                        }
                        if state == KeyState::Released
                            && data
                                .held_control
                                .is_some_and(|(key, _, _)| key == code.raw())
                        {
                            data.held_control = None;
                        }
                        if state == KeyState::Released && data.intercepted_keys.remove(&code.raw())
                        {
                            return FilterResult::Intercept(None);
                        }
                        if state == KeyState::Pressed {
                            let symbol = key.modified_sym().raw();
                            if data.native_session
                                && let Some(action) = laptop_hotkey(symbol)
                            {
                                if data.intercepted_keys.insert(code.raw()) {
                                    data.held_control = matches!(
                                        action,
                                        SystemAction::Volume(_)
                                            | SystemAction::Backlight(_)
                                            | SystemAction::KeyboardBacklight(
                                                KeyboardBacklight::Down | KeyboardBacklight::Up
                                            )
                                    )
                                    .then(|| {
                                        (
                                            code.raw(),
                                            action,
                                            Instant::now() + Duration::from_millis(360),
                                        )
                                    });
                                    data.hardware_control(action);
                                }
                                return FilterResult::Intercept(None);
                            }
                            let overview_shortcut = modifiers.logo
                                && !modifiers.ctrl
                                && !modifiers.alt
                                && symbol == keysyms::KEY_Tab;
                            let handled = if modifiers.logo
                                && !modifiers.ctrl
                                && !modifiers.alt
                                && symbol == keysyms::KEY_d
                            {
                                data.show_desktop();
                                true
                            } else if modifiers.ctrl
                                && modifiers.shift
                                && !modifiers.alt
                                && !modifiers.logo
                                && symbol == keysyms::KEY_Escape
                            {
                                if !data.intercepted_keys.contains(&code.raw()) {
                                    data.dock_menu = None;
                                    data.apply_status_action(
                                        Action::Launch(Tool::TaskManager),
                                        &open_tool,
                                    );
                                }
                                true
                            } else if data.dock_menu.is_some() && symbol == keysyms::KEY_Escape {
                                data.dock_menu = None;
                                data.redraw = true;
                                true
                            } else if modifiers.alt
                                && !modifiers.logo
                                && !modifiers.ctrl
                                && matches!(symbol, keysyms::KEY_Tab | keysyms::KEY_ISO_Left_Tab)
                            {
                                data.switch_window(if modifiers.shift { -1 } else { 1 });
                                true
                            } else if data.native_session
                                && !modifiers.ctrl
                                && !modifiers.alt
                                && ((modifiers.logo && symbol == keysyms::KEY_l)
                                    || (!modifiers.logo
                                        && !modifiers.shift
                                        && matches!(
                                            symbol,
                                            keysyms::KEY_F9 | keysyms::KEY_XF86ScreenSaver
                                        )))
                            {
                                request_lock = true;
                                true
                            } else if overview_shortcut {
                                data.toggle_overview();
                                true
                            } else if data.notifications_available
                                && modifiers.logo
                                && !modifiers.ctrl
                                && !modifiers.alt
                                && symbol == keysyms::KEY_n
                            {
                                data.apply_status_action(Action::Notifications, &open_tool);
                                data.focus_status();
                                true
                            } else if modifiers.logo
                                && !modifiers.ctrl
                                && !modifiers.alt
                                && matches!(symbol, keysyms::KEY_c | keysyms::KEY_a)
                            {
                                data.apply_status_action(Action::Toggle, &open_tool);
                                data.focus_status();
                                true
                            } else if modifiers.logo
                                && !modifiers.ctrl
                                && !modifiers.alt
                                && matches!(symbol, keysyms::KEY_s | keysyms::KEY_space)
                            {
                                data.apply_status_action(Action::Launch(Tool::Apps), &open_tool);
                                true
                            } else if !modifiers.logo
                                && !modifiers.ctrl
                                && !modifiers.alt
                                && data.status_key(symbol, modifiers.shift, &open_tool)
                            {
                                true
                            } else if modifiers.logo
                                && !modifiers.ctrl
                                && !modifiers.alt
                                && matches!(
                                    symbol,
                                    keysyms::KEY_Up
                                        | keysyms::KEY_Down
                                        | keysyms::KEY_Left
                                        | keysyms::KEY_Right
                                )
                            {
                                if modifiers.shift
                                    && !data.overview.open
                                    && matches!(symbol, keysyms::KEY_Up | keysyms::KEY_Down)
                                {
                                    data.snap_row(symbol == keysyms::KEY_Down);
                                } else if data.overview.open {
                                    data.place_overview_window(symbol);
                                } else {
                                    match symbol {
                                        keysyms::KEY_Up => data.toggle_maximized_window(),
                                        keysyms::KEY_Down => data.minimize_focused_window(),
                                        keysyms::KEY_Left => data.snap_focused_window(false),
                                        _ => data.snap_focused_window(true),
                                    }
                                }
                                true
                            } else if data.overview.open && !(modifiers.ctrl && modifiers.alt) {
                                match symbol {
                                    keysyms::KEY_Escape => data.toggle_overview(),
                                    keysyms::KEY_Return | keysyms::KEY_KP_Enter => {
                                        data.choose_overview(data.overview.selected)
                                    }
                                    keysyms::KEY_Left
                                    | keysyms::KEY_Up
                                    | keysyms::KEY_ISO_Left_Tab => data.step_overview(-1),
                                    keysyms::KEY_Right | keysyms::KEY_Down | keysyms::KEY_Tab => {
                                        data.step_overview(if modifiers.shift { -1 } else { 1 })
                                    }
                                    _ => (),
                                }
                                true
                            } else {
                                false
                            };
                            if handled {
                                data.intercepted_keys.insert(code.raw());
                                return FilterResult::Intercept(None);
                            }
                        }
                        if state == KeyState::Pressed
                            && data.status_panel.open()
                            && !modifiers.ctrl
                            && !modifiers.alt
                            && key.modified_sym().raw() == keysyms::KEY_Escape
                        {
                            data.status_panel = Panel::Closed;
                            data.status_focus = None;
                            data.panel_swipe = None;
                            data.redraw = true;
                            data.intercepted_keys.insert(code.raw());
                            return FilterResult::Intercept(None);
                        }
                        if state == KeyState::Pressed
                            && !modifiers.ctrl
                            && modifiers.alt
                            && key.modified_sym().raw() == keysyms::KEY_F4
                        {
                            data.close_focused_window();
                            data.intercepted_keys.insert(code.raw());
                            return FilterResult::Intercept(None);
                        }
                        if data.native_session
                            && state == KeyState::Pressed
                            && modifiers.ctrl
                            && modifiers.alt
                            && key.modified_sym().raw() == keysyms::KEY_Escape
                        {
                            data.status_panel = Panel::Logout;
                            data.redraw = true;
                            data.intercepted_keys.insert(code.raw());
                            return FilterResult::Intercept(None);
                        }
                        if shortcut.is_some()
                            && state == KeyState::Pressed
                            && modifiers.ctrl
                            && modifiers.alt
                        {
                            let action = match key.modified_sym().raw() {
                                sym @ keysyms::KEY_XF86Switch_VT_1
                                    ..=keysyms::KEY_XF86Switch_VT_12 => Some(Shortcut::SwitchVt(
                                    (sym - keysyms::KEY_XF86Switch_VT_1 + 1) as i32,
                                )),
                                sym @ keysyms::KEY_F1..=keysyms::KEY_F12 => {
                                    Some(Shortcut::SwitchVt((sym - keysyms::KEY_F1 + 1) as i32))
                                }
                                _ => None,
                            };
                            if action.is_some() {
                                data.intercepted_keys.insert(code.raw());
                                return FilterResult::Intercept(action);
                            }
                        }
                        FilterResult::Forward
                    },
                );
                if request_lock {
                    self.apply_status_action(Action::Lock, &open_tool);
                }
                if let (Some(Some(action)), Some(handle)) = (action, shortcut) {
                    handle(action);
                }
            }
            InputEvent::PointerMotionAbsolute { event } => {
                let Some(output) =
                    self.spaces[self.workspaces.active].output_geometry(&self.output)
                else {
                    return;
                };
                let location = event.position_transformed(output.size);
                self.move_pointer(location, serial, event.time_msec());
                self.cursor_redraw |= shortcut.is_some() && !self.lock_active();
            }
            InputEvent::PointerMotion { event } => {
                let Some(output) =
                    self.spaces[self.workspaces.active].output_geometry(&self.output)
                else {
                    return;
                };
                // Keep libinput acceleration and absolute tablet coordinates intact.
                let speed = f64::from(self.appearance.pointer_speed) / 100.0;
                let location = pointer.current_location() + event.delta().upscale(speed);
                let location = Point::from((
                    location.x.clamp(0.0, f64::from(output.size.w - 1)),
                    location.y.clamp(0.0, f64::from(output.size.h - 1)),
                ));
                self.move_pointer(location, serial, event.time_msec());
                self.cursor_redraw |= shortcut.is_some() && !self.lock_active();
            }
            InputEvent::PointerButton { event } => {
                let location = pointer.current_location();
                if event.state() == ButtonState::Pressed && !pointer.is_grabbed() {
                    self.super_pending = false;
                    if (self.status_at(location) || self.window_under(location).is_none())
                        && !matches!(
                            self.dock_hits
                                .as_ref()
                                .and_then(|dock| dock.action_at(location)),
                            Some(DockAction::Start)
                        )
                    {
                        self.dismiss_start();
                    }
                }
                if event.button_code() == BUTTON_RIGHT {
                    if event.state() == ButtonState::Released && self.dock_right_pressed {
                        self.dock_right_pressed = false;
                        return;
                    }
                    if event.state() == ButtonState::Pressed
                        && !pointer.is_grabbed()
                        && !self.overview.open
                    {
                        if self.status_panel == Panel::Tray
                            && let Some(Action::TrayOpen(id)) = self.status_action_at(location)
                        {
                            self.dock_right_pressed = true;
                            self.open_tray_menu(
                                id,
                                crate::system_controls::TrayMenuTrigger::Context,
                                event.time_msec(),
                            );
                            return;
                        }
                        if self.open_dock_menu(location) || self.dock_menu.take().is_some() {
                            self.dock_right_pressed = true;
                            self.redraw = true;
                            self.move_pointer(location, serial, event.time_msec());
                            return;
                        }
                    }
                }
                if event.button_code() == BUTTON_LEFT {
                    if event.state() == ButtonState::Pressed && self.dock_menu.is_some() {
                        self.dock_menu_press =
                            Some(self.dock_menu.as_ref().and_then(|menu| menu.hit(location)));
                        return;
                    }
                    if event.state() == ButtonState::Released
                        && let Some(pressed) = self.dock_menu_press.take()
                    {
                        if let Some(menu) = self.dock_menu.take()
                            && let Some(row) = pressed
                            && menu.hit(location) == Some(row)
                        {
                            self.choose_dock_menu(menu, row, open_app);
                        }
                        self.redraw = true;
                        self.move_pointer(location, serial, event.time_msec());
                        return;
                    }
                    if event.state() == ButtonState::Released
                        && let Some((kind, _)) = self.status_slider.take()
                    {
                        if self.status_panel.has_sliders()
                            && let Some((_, popup)) = self.status_hits
                        {
                            let value = status::slider_value(
                                popup,
                                location,
                                kind,
                                self.control_snapshot.backlight.is_some(),
                            );
                            self.apply_slider(kind, value);
                        }
                        self.redraw = true;
                        self.move_pointer(location, serial, event.time_msec());
                        return;
                    }
                    if event.state() == ButtonState::Released
                        && let Some(pressed) = self.status_pressed.take()
                    {
                        let action = self.status_action_at(location).or_else(|| {
                            self.overview
                                .open
                                .then(|| self.overview_action(location))
                                .flatten()
                        });
                        if action == Some(pressed) {
                            if let Action::TrayOpen(id) = pressed {
                                self.open_tray_menu(
                                    id,
                                    crate::system_controls::TrayMenuTrigger::Primary,
                                    event.time_msec(),
                                );
                            } else if let Action::TrayEntry(request, generation, id, submenu) =
                                pressed
                            {
                                self.tray_entry(
                                    request,
                                    generation,
                                    id,
                                    submenu,
                                    event.time_msec(),
                                );
                            } else {
                                self.apply_status_action(pressed, &open_tool);
                            }
                        }
                        self.move_pointer(location, serial, event.time_msec());
                        return;
                    }
                    if event.state() == ButtonState::Released {
                        self.finish_move(location);
                        self.finish_resize();
                        if self.overview.open && !self.status_at(location) {
                            let index = self.overview.hit(location).unwrap_or(usize::MAX);
                            self.choose_overview(index);
                            self.move_pointer(location, serial, event.time_msec());
                            return;
                        }
                    }
                    if event.state() == ButtonState::Pressed && !pointer.is_grabbed() {
                        if self.status_focus.take().is_some() {
                            self.redraw = true;
                        }
                        if let Some(action) = self.status_action_at(location) {
                            if let Action::Slider(kind) = action {
                                if (kind != SliderKind::Volume
                                    || self.control_snapshot.volume.is_some())
                                    && let Some((_, popup)) = self.status_hits
                                {
                                    self.status_slider = Some((
                                        kind,
                                        status::slider_value(
                                            popup,
                                            location,
                                            kind,
                                            self.control_snapshot.backlight.is_some(),
                                        ),
                                    ));
                                    self.redraw = true;
                                } else {
                                    self.status_pressed = Some(action);
                                }
                            } else {
                                self.status_pressed = Some(action);
                            }
                            return;
                        }
                        if self.status_panel.open() && !self.status_at(location) {
                            self.status_panel = Panel::Closed;
                            self.redraw = true;
                        }
                        if self.overview.open {
                            self.status_pressed = self.overview_action(location);
                            return;
                        }
                    }
                    let action = self
                        .dock_hits
                        .as_ref()
                        .and_then(|dock| dock.action_at(location));
                    if event.state() == ButtonState::Pressed
                        && !pointer.is_grabbed()
                        && let Some(action) = action
                    {
                        self.status_panel = Panel::Closed;
                        self.dock_pressed = Some(action.clone());
                        self.redraw = true;
                        return;
                    }
                    if event.state() == ButtonState::Released
                        && let Some(pressed) = self.dock_pressed.take()
                    {
                        self.redraw = true;
                        if let (
                            DockAction::Launch(Target::Desktop(from)),
                            Some(DockAction::Launch(Target::Desktop(to))),
                        ) = (&pressed, action)
                            && from != to
                            && self.dock_pins.iter().any(|pin| pin.id == *from)
                            && self.dock_pins.iter().any(|pin| pin.id == *to)
                        {
                            if let Err(error) = crate::preferences::reorder_dock_pin(from, to) {
                                eprintln!("Could not reorder taskbar pin: {error}");
                                self.show_notice("Taskbar".into(), "Could not save taskbar order.");
                            } else {
                                self.dock_pins = crate::preferences::dock_pins();
                            }
                        } else if action == Some(&pressed) {
                            match pressed {
                                DockAction::Launch(Target::BuiltIn(app)) => {
                                    self.start_app(app, open_app)
                                }
                                DockAction::Launch(Target::Desktop(id)) => {
                                    self.start_pinned(id, open_app)
                                }
                                DockAction::Start => {
                                    self.apply_status_action(Action::Launch(Tool::Apps), &open_tool)
                                }
                            }
                        }
                        self.move_pointer(location, serial, event.time_msec());
                        return;
                    }
                }
                if self.overview.open {
                    return;
                }
                if event.state() == ButtonState::Pressed && self.status_at(location) {
                    return;
                }
                if event.state() == ButtonState::Pressed && !pointer.is_grabbed() {
                    let blocked = self
                        .dock_hits
                        .as_ref()
                        .is_some_and(|dock| dock.contains(location));
                    if !blocked
                        && !self.status_at(location)
                        && let Some((window, _)) = self.window_under(location)
                    {
                        self.focus_window(Some(&window.clone()));
                    }
                    self.move_pointer(location, serial, event.time_msec());
                }
                pointer.button(
                    self,
                    &ButtonEvent {
                        button: event.button_code(),
                        state: event.state(),
                        serial,
                        time: event.time_msec(),
                    },
                );
                pointer.frame(self);
            }
            InputEvent::PointerAxis { event } => {
                if self.overview.open || self.dock_menu.is_some() {
                    return;
                }
                let source = event.source();
                if self.host_focused
                    && !pointer.is_grabbed()
                    && !self.status_panel.open()
                    && self.dragged_window.is_none()
                    && self.resizing_window.is_none()
                    && matches!(
                        self.status_action_at(pointer.current_location()),
                        Some(Action::Workspace(_))
                    )
                    && let Some(delta) = event.amount_v120(Axis::Vertical)
                {
                    if let Some(next) = self.workspaces.scroll(delta) {
                        self.select_workspace(next);
                        self.redraw = true;
                    }
                    return;
                }
                let mut axes = AxisFrame::new(event.time_msec()).source(source);
                for axis in [Axis::Horizontal, Axis::Vertical] {
                    let discrete = event.amount_v120(axis);
                    let amount = event
                        .amount(axis)
                        .unwrap_or_else(|| discrete.unwrap_or(0.0) / 8.0);
                    if amount != 0.0 {
                        axes = axes.value(axis, amount);
                        if let Some(discrete) = discrete {
                            axes = axes.v120(axis, discrete as i32);
                        }
                    } else if source == AxisSource::Finger && event.amount(axis) == Some(0.0) {
                        axes = axes.stop(axis);
                    }
                }
                pointer.axis(self, axes);
                pointer.frame(self);
            }
            _ => {}
        }
    }

    fn open_tray_menu(
        &mut self,
        id: u64,
        trigger: crate::system_controls::TrayMenuTrigger,
        time: u32,
    ) {
        use crate::system_controls::{Action as Sys, TrayMenuAction};
        self.close_tray_menu();
        self.tray_sequence = self.tray_sequence.wrapping_add(1);
        let request = self.tray_sequence;
        let point = self.pointer_location();
        if self.controls.as_ref().is_some_and(|controls| {
            controls.send(Sys::TrayMenu(TrayMenuAction::Open {
                item_id: id,
                request_id: request,
                trigger,
                x: point.x.round() as i32,
                y: point.y.round() as i32,
                timestamp: time,
            }))
        }) {
            self.tray_request = Some(request);
            self.status_panel = Panel::TrayMenu;
            self.redraw = true;
        }
    }

    pub(super) fn close_tray_menu(&mut self) {
        if let Some(request_id) = self.tray_request.take()
            && let Some(controls) = &self.controls
        {
            controls.send(crate::system_controls::Action::TrayMenu(
                crate::system_controls::TrayMenuAction::Close {
                    request_id,
                    timestamp: 0,
                },
            ));
        }
        self.tray_path.clear();
        self.tray_page = 0;
    }

    fn tray_entry(
        &mut self,
        request_id: u64,
        generation: u64,
        entry_id: i32,
        submenu: bool,
        timestamp: u32,
    ) {
        use crate::system_controls::{Action as Sys, TrayMenuAction, TrayMenuEvent};
        if self.tray_request != Some(request_id) || self.status_panel != Panel::TrayMenu {
            return;
        }
        let event = if submenu {
            TrayMenuEvent::OpenSubmenu
        } else {
            TrayMenuEvent::Activate
        };
        if self.controls.as_ref().is_some_and(|controls| {
            controls.send(Sys::TrayMenu(TrayMenuAction::Entry {
                request_id,
                generation,
                entry_id,
                event,
                timestamp,
            }))
        }) {
            if submenu {
                self.tray_path.push(entry_id);
                self.tray_page = 0;
            } else {
                self.close_tray_menu();
                self.status_panel = Panel::Tray;
            }
            self.redraw = true;
        }
    }

    pub fn reduced_feedback(&self) -> bool {
        self.appearance.reduce_motion || self.control_snapshot.battery_saver == Some(true)
    }

    pub fn control_feedback(&mut self, event: crate::system_controls::Feedback) {
        use crate::system_controls::Feedback;
        let now = Instant::now();
        if !self.host_focused || self.notifications_private(now) {
            return;
        }
        let previous = match event {
            Feedback::Volume(_, _) => self.control_snapshot.volume,
            Feedback::Brightness(_) => self.control_snapshot.backlight,
            _ => None,
        };
        self.overlay
            .show(event, previous, now, self.reduced_feedback());
        self.redraw = true;
    }

    fn hardware_control(&mut self, action: SystemAction) {
        if let SystemAction::Backlight(delta) = action
            && self.control_snapshot.backlight.is_none()
        {
            let old = self.display_brightness;
            let target = old.saturating_add_signed(delta).clamp(35, 100);
            if target != old {
                self.apply_slider(SliderKind::Brightness, target);
            }
            let value = (self.display_brightness == target).then_some(target);
            self.overlay.show(
                crate::system_controls::Feedback::Brightness(value),
                Some(old),
                Instant::now(),
                self.reduced_feedback(),
            );
            self.redraw = true;
        } else if !self
            .controls
            .as_ref()
            .is_some_and(|controls| controls.send(action))
        {
            self.held_control = None;
            self.show_notice("System controls".into(), "Control unavailable or busy.");
            self.redraw = true;
        }
    }

    pub fn control_deadline(&self) -> Option<Instant> {
        self.held_control
            .map(|(_, _, due)| due)
            .into_iter()
            .chain(self.overlay.deadline())
            .min()
    }

    pub fn tick_controls(&mut self, now: Instant) {
        if !self.host_focused || self.lock_active() {
            self.held_control = None;
            self.overlay = Default::default();
            return;
        }
        if let Some((key, action, due)) = self.held_control
            && now >= due
        {
            self.held_control = Some((key, action, now + Duration::from_millis(95)));
            self.hardware_control(action);
        }
        self.redraw |= self.overlay.expire(now, self.reduced_feedback());
    }

    fn apply_slider(&mut self, kind: SliderKind, value: u8) {
        use crate::system_controls::Action as Sys;
        let command = match kind {
            SliderKind::Brightness if self.control_snapshot.backlight.is_some() => {
                // Any leftover software dimming would sit on top of the
                // backlight and make the slider feel unresponsive.
                if self.display_brightness < 100 && crate::preferences::set_brightness(100).is_ok()
                {
                    self.display_brightness = 100;
                }
                Sys::SetBacklight(value)
            }
            SliderKind::Brightness => {
                if crate::preferences::set_brightness(value).is_ok() {
                    self.display_brightness = value;
                } else {
                    self.show_notice("Brightness".into(), "Could not save brightness.");
                }
                return;
            }
            SliderKind::Volume => {
                if self.control_snapshot.volume.is_none() {
                    return;
                }
                Sys::SetVolume(value)
            }
        };
        if self
            .controls
            .as_ref()
            .is_some_and(|controls| controls.send(command))
        {
            self.pending_sliders[kind.index()] = Some((value, Instant::now()));
        } else {
            self.show_notice("System controls".into(), "Control unavailable or busy.");
        }
    }

    fn status_actions(&self) -> Vec<Action> {
        match self.status_panel {
            Panel::Settings => status::control_order(&self.desktop_controls, self.native_session)
                .filter(|&action| {
                    status::control_action_available(
                        action,
                        self.native_session,
                        self.notifications_available,
                    ) && (action != Action::Slider(SliderKind::Volume)
                        || self.control_snapshot.volume.is_some())
                        && (action != Action::System(SystemAction::BatterySaver)
                            || self.control_snapshot.battery_saver.is_some())
                })
                .flat_map(|action| {
                    std::iter::once(action).chain(
                        (action == Action::Slider(SliderKind::Volume))
                            .then_some(Action::System(SystemAction::Mute)),
                    )
                })
                .chain(
                    self.notifications_available
                        .then_some(Action::Notifications),
                )
                .collect(),
            Panel::Notifications => self.notification_hits.actions().collect(),
            Panel::Power => status::POWER_ROWS.map(|entry| entry.0).to_vec(),
            Panel::Shutdown => vec![Action::Shutdown, Action::Cancel],
            Panel::Logout => vec![Action::Logout, Action::Cancel],
            Panel::Controls => {
                let mut actions = vec![Action::Slider(SliderKind::Brightness)];
                if self.control_snapshot.volume.is_some() {
                    actions.extend([
                        Action::Slider(SliderKind::Volume),
                        Action::System(SystemAction::Mute),
                    ]);
                }
                if self.control_snapshot.player.is_some() {
                    actions.extend([
                        Action::System(SystemAction::Previous),
                        Action::System(SystemAction::PlayPause),
                        Action::System(SystemAction::Next),
                    ]);
                }
                actions.extend([Action::Tray, Action::QuickBack]);
                actions
            }
            _ => Vec::new(),
        }
    }

    fn focus_status(&mut self) {
        self.status_focus = if self.status_panel == Panel::Notifications {
            Some(Action::NotificationQuiet)
        } else {
            self.status_actions().first().copied()
        };
        self.redraw = true;
    }

    fn status_key(
        &mut self,
        key: u32,
        shift: bool,
        open: impl FnOnce(Tool) -> io::Result<()>,
    ) -> bool {
        if !self.status_panel.open() {
            return false;
        }
        match key {
            keysyms::KEY_Left | keysyms::KEY_Right => {
                if let Some(Action::Slider(kind)) = self.status_focus {
                    let hardware = self.control_snapshot.backlight;
                    let (current, minimum) = match kind {
                        SliderKind::Volume => (self.control_snapshot.volume, 0),
                        SliderKind::Brightness => (
                            Some(hardware.unwrap_or(self.display_brightness)),
                            if hardware.is_some() { 5 } else { 35 },
                        ),
                    };
                    if let Some(value) = self.pending_sliders[kind.index()]
                        .map(|(value, _)| value)
                        .or(current)
                    {
                        let step = if key == keysyms::KEY_Left { -5 } else { 5 };
                        self.apply_slider(
                            kind,
                            value.saturating_add_signed(step).clamp(minimum, 100),
                        );
                        self.redraw = true;
                    }
                    return true;
                }
                return matches!(self.status_panel, Panel::Settings | Panel::Controls)
                    && self.step_status_focus(key == keysyms::KEY_Left);
            }
            keysyms::KEY_Tab | keysyms::KEY_ISO_Left_Tab | keysyms::KEY_Up | keysyms::KEY_Down => {
                return self.step_status_focus(
                    key == keysyms::KEY_Up
                        || key == keysyms::KEY_ISO_Left_Tab
                        || (shift && key == keysyms::KEY_Tab),
                );
            }
            keysyms::KEY_Return | keysyms::KEY_KP_Enter | keysyms::KEY_space => {
                if let Some(action) = self.status_focus {
                    let before = self.status_panel;
                    self.apply_status_action(action, open);
                    if self.status_panel != before {
                        self.focus_status();
                    }
                    return true;
                }
            }
            _ => (),
        }
        false
    }

    fn step_status_focus(&mut self, backwards: bool) -> bool {
        let actions = self.status_actions();
        let index = actions
            .iter()
            .position(|&action| Some(action) == self.status_focus);
        self.status_focus = if backwards {
            index
                .and_then(|i| i.checked_sub(1))
                .and_then(|i| actions.get(i))
                .or(actions.last())
        } else {
            index.and_then(|i| actions.get(i + 1)).or(actions.first())
        }
        .copied();
        self.redraw = true;
        !actions.is_empty()
    }

    fn apply_status_action(&mut self, action: Action, open: impl FnOnce(Tool) -> io::Result<()>) {
        self.status_error = None;
        let previous_panel = self.status_panel;
        match action {
            Action::Notifications
                if self.notifications_available && !self.notifications_private(Instant::now()) =>
            {
                if self.status_panel == Panel::Notifications {
                    self.status_panel = Panel::Closed;
                } else {
                    if self.overview.open {
                        self.toggle_overview();
                    }
                    self.notification_page = 0;
                    self.status_panel = Panel::Notifications;
                }
            }
            Action::NotificationQuiet => self.notifications.borrow_mut().toggle_quiet(),
            Action::NotificationClear => self.notifications.borrow_mut().clear(),
            Action::NotificationPage(delta) => {
                self.notification_page = self
                    .notification_page
                    .saturating_add_signed(delta)
                    .min(self.notifications.borrow().pages() - 1);
            }
            Action::NotificationDismiss(id) => self.notifications.borrow_mut().dismiss(id),
            Action::NotificationMute(id, revision) => {
                let mut center = self.notifications.borrow_mut();
                if center.revision() == revision {
                    center.toggle_app(id);
                }
            }
            Action::NotificationPreview(id, revision) => {
                let mut center = self.notifications.borrow_mut();
                if center.revision() == revision {
                    center.toggle_preview(id);
                }
            }
            Action::NotificationUnmuteAll => self.notifications.borrow_mut().unmute_all(),
            Action::NotificationInvoke(id, index, revision) => {
                let mut center = self.notifications.borrow_mut();
                if center.revision() == revision {
                    center.invoke(id, index);
                }
            }
            Action::Notifications => (),
            Action::Controls => self.status_panel = Panel::Controls,
            Action::ControlsFromAlerts => self.status_panel = Panel::Settings,
            Action::Tray => self.status_panel = Panel::Tray,
            Action::QuickBack => self.status_panel = Panel::Settings,
            Action::Slider(_) => (),
            Action::System(action) => {
                if !self
                    .controls
                    .as_ref()
                    .is_some_and(|controls| controls.send(action))
                {
                    self.show_notice("System controls".into(), "Control unavailable or busy.");
                }
            }
            Action::TrayRow(_)
            | Action::TrayOpen(_)
            | Action::TrayMenuRow(_)
            | Action::TrayEntry(..) => (),
            Action::TrayPage(delta) => {
                self.tray_page = self.tray_page.saturating_add_signed(isize::from(delta))
            }
            Action::TrayBack => {
                if self.tray_path.pop().is_some() {
                    self.tray_page = 0;
                } else {
                    self.close_tray_menu();
                    self.status_panel = Panel::Tray;
                }
            }
            Action::Overview => self.toggle_overview(),
            Action::ShowDesktop => self.show_desktop(),
            Action::Power => self.status_panel = Panel::Power,
            Action::Lock => {
                let error = if super::lock::local_password_missing() {
                    Some("Set a Debian password in Console first.")
                } else if let Err(error) = self.start_locker() {
                    eprintln!("Could not open screen locker: {error}");
                    Some(if error.kind() == io::ErrorKind::NotFound {
                        "Screen lock needs the Vantage PAM configuration."
                    } else {
                        "Could not open the screen locker."
                    })
                } else {
                    self.status_panel = Panel::Closed;
                    None
                };
                if let Some(error) = error {
                    self.status_panel = Panel::Power;
                    self.status_error = Some(error);
                }
            }
            Action::Toggle => {
                if self.overview.open {
                    self.toggle_overview();
                }
                self.status_panel = if self.status_panel == Panel::Settings {
                    Panel::Closed
                } else {
                    Panel::Settings
                };
            }
            Action::Workspace(index) => {
                self.status_panel = Panel::Closed;
                if self.overview.open && index != self.workspaces.active {
                    self.overview.selected = 0;
                    self.overview.cards.clear();
                }
                self.select_workspace(index);
            }
            Action::Launch(tool) => {
                if self.overview.open {
                    self.toggle_overview();
                }
                if matches!(tool, Tool::Apps) && self.dismiss_start() {
                    self.status_panel = Panel::Closed;
                    self.redraw = true;
                    return;
                }
                match open(tool) {
                    Ok(()) => self.status_panel = Panel::Closed,
                    Err(error) => {
                        eprintln!("Could not open {tool:?}: {error}");
                        self.status_panel = Panel::Settings;
                        self.status_error = Some(match tool {
                            Tool::Apps => "Could not open Applications.",
                            Tool::Network => "Could not open Network & Wi-Fi.",
                            Tool::Bluetooth => "Could not open Bluetooth settings.",
                            Tool::Sound => "Could not open Sound settings.",
                            Tool::Mixer => "The advanced mixer needs pavucontrol.",
                            Tool::Settings => "Could not open Settings.",
                            Tool::TaskManager => "Could not open Task Manager.",
                            Tool::FirstRun => "Could not open first-run setup.",
                        });
                    }
                }
            }
            Action::Logout if self.status_panel == Panel::Logout => self.closed = true,
            Action::Logout => self.status_panel = Panel::Logout,
            Action::Shutdown if self.status_panel == Panel::Shutdown => self.shutdown(),
            Action::Shutdown => self.status_panel = Panel::Shutdown,
            Action::Cancel => {
                self.status_panel = if self.status_panel == Panel::Power {
                    Panel::Settings
                } else {
                    Panel::Power
                };
            }
        }
        if self.status_panel != previous_panel {
            self.status_focus = None;
            self.status_slider = None;
            self.panel_swipe = None;
        }
        self.redraw = true;
    }
}

impl SeatHandler for State {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seat_state
    }

    fn focus_changed(&mut self, seat: &Seat<Self>, surface: Option<&WlSurface>) {
        let client = surface
            .and_then(Resource::client)
            .filter(|_| !self.lock_active());
        set_data_device_focus(&self.display, seat, client);
    }

    fn cursor_image(&mut self, _: &Seat<Self>, cursor: CursorImageStatus) {
        self.cursor = cursor;
        self.redraw = true;
    }
}

delegate_seat!(State);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn laptop_hotkeys_follow_the_reported_function() {
        for (symbol, action) in [
            (keysyms::KEY_XF86AudioLowerVolume, SystemAction::Volume(-5)),
            (keysyms::KEY_XF86AudioRaiseVolume, SystemAction::Volume(5)),
            (keysyms::KEY_XF86AudioMute, SystemAction::Mute),
            (keysyms::KEY_XF86AudioMicMute, SystemAction::MicMute),
            (
                keysyms::KEY_XF86MonBrightnessDown,
                SystemAction::Backlight(-5),
            ),
            (keysyms::KEY_XF86MonBrightnessUp, SystemAction::Backlight(5)),
            (
                keysyms::KEY_XF86KbdLightOnOff,
                SystemAction::KeyboardBacklight(KeyboardBacklight::Cycle),
            ),
            (keysyms::KEY_XF86AudioPlay, SystemAction::PlayPause),
            (keysyms::KEY_XF86AudioPause, SystemAction::Pause),
        ] {
            assert_eq!(laptop_hotkey(symbol), Some(action));
        }
        for symbol in keysyms::KEY_F1..=keysyms::KEY_F12 {
            assert_eq!(laptop_hotkey(symbol), None);
        }
    }
}
