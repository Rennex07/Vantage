use crate::render_backend::{SceneRenderer, SceneTexture};
use std::{
    error::Error,
    fs,
    time::{Duration, Instant},
};

use smithay::utils::{Logical, Physical, Point, Rectangle, Size};
use vte4::gtk::{
    cairo::{Context, Error as CairoError, FontWeight, LineCap},
    glib::DateTime,
};

use crate::desktop::Tool;
use crate::preferences::{ControlTile, DesktopControls};

use super::{theme, workspaces::WORKSPACE_COUNT};

pub const BAR_HEIGHT: f64 = 48.0;
pub const PANEL_WIDTH: i32 = 380;
pub const CENTER_HEIGHT: i32 = 510;
pub const SWITCH_DURATION: Duration = vantage::ui_motion::NAVIGATION;
pub type Rect = (f64, f64, f64, f64);
pub const PANEL_RADIUS: f32 = 14.0;
const INSET: f64 = 16.0;
const INNER_WIDTH: f64 = PANEL_WIDTH as f64 - 2.0 * INSET;
const HEADER_HEIGHT: f64 = 60.0;
const GAP: f64 = 10.0;
const CARD_RADIUS: f64 = 9.0;
const SLIDER_HEIGHT: f64 = 64.0;
const TILE_WIDTH: f64 = (INNER_WIDTH - GAP) / 2.0;
const TILE_HEIGHT: f64 = 68.0;
const FOOTER_BUTTON: f64 = 38.0;
const FOOTER_Y: f64 = CENTER_HEIGHT as f64 - INSET - FOOTER_BUTTON;
pub const SWITCH_RECT: Rect = (PANEL_WIDTH as f64 - INSET - 128.0, 14.0, 128.0, 32.0);
const FIRST_ROW: f64 = HEADER_HEIGHT;
const ROW_HEIGHT: f64 = 50.0;
const ROW_TARGET_HEIGHT: f64 = 44.0;
const ROW_X: f64 = INSET;
const ROW_WIDTH: f64 = INNER_WIDTH;
const CONFIRM_ROW: f64 = 88.0;
const CANCEL_ROW: f64 = CONFIRM_ROW + ROW_HEIGHT;
const SLIDER_X: f64 = INSET + 16.0;
const SLIDER_WIDTH: f64 = PANEL_WIDTH as f64 - 2.0 * SLIDER_X;
pub const POWER_ROWS: [(Action, &str, &str); 4] = [
    (Action::Lock, "Lock screen", "F9"),
    (Action::Logout, "Log out", "Return to sign-in"),
    (Action::Shutdown, "Shut down", "Power off"),
    (Action::Cancel, "Back", "Quick settings"),
];
const CONTROLS_ROW: f64 = HEADER_HEIGHT + 2.0 * (SLIDER_HEIGHT + GAP);
const MEDIA_ROW: f64 = CONTROLS_ROW + ROW_HEIGHT + 30.0;
const WORKSPACE_X: f64 = 6.0;
const WORKSPACE_STEP: f64 = 35.0;
const WORKSPACE_WIDTH: f64 = 34.0;
const BAR_TARGET_Y: f64 = 4.0;
const BAR_TARGET_HEIGHT: f64 = BAR_HEIGHT - 2.0 * BAR_TARGET_Y;
const SETTINGS_WIDTH: f64 = 110.0;
const ALERTS_WIDTH: f64 = 36.0;
const OVERVIEW_X: f64 = 114.0;
const OVERVIEW_WIDTH: f64 = 36.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliderKind {
    Brightness,
    Volume,
}

impl SliderKind {
    pub fn index(self) -> usize {
        match self {
            Self::Brightness => 0,
            Self::Volume => 1,
        }
    }
}

pub fn slider_value(
    popup: Rectangle<i32, Physical>,
    point: Point<f64, Logical>,
    kind: SliderKind,
    hardware: bool,
) -> u8 {
    let x = (point.x - f64::from(popup.loc.x)) * f64::from(PANEL_WIDTH)
        / f64::from(popup.size.w.max(1));
    let fraction = ((x - SLIDER_X) / SLIDER_WIDTH).clamp(0.0, 1.0);
    let min = match kind {
        SliderKind::Brightness if hardware => 5.0,
        SliderKind::Brightness => 35.0,
        SliderKind::Volume => 0.0,
    };
    (min + (100.0 - min) * fraction).round() as u8
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Toggle,
    ShowDesktop,
    Overview,
    Workspace(usize),
    Launch(Tool),
    Power,
    Lock,
    Shutdown,
    Logout,
    Cancel,
    Notifications,
    NotificationQuiet,
    NotificationClear,
    NotificationPage(isize),
    NotificationDismiss(u32),
    NotificationMute(u32, u64),
    NotificationPreview(u32, u64),
    NotificationUnmuteAll,
    NotificationInvoke(u32, usize, u64),
    Controls,
    ControlsFromAlerts,
    Tray,
    Slider(SliderKind),
    System(crate::system_controls::Action),
    TrayRow(usize),
    TrayOpen(u64),
    TrayMenuRow(usize),
    TrayEntry(u64, u64, i32, bool),
    TrayPage(i8),
    TrayBack,
    QuickBack,
}

impl From<ControlTile> for Action {
    fn from(tile: ControlTile) -> Self {
        match tile {
            ControlTile::Volume => Self::Slider(SliderKind::Volume),
            ControlTile::Brightness => Self::Slider(SliderKind::Brightness),
            ControlTile::Network => Self::Launch(Tool::Network),
            ControlTile::Bluetooth => Self::Launch(Tool::Bluetooth),
            ControlTile::Sound => Self::Launch(Tool::Sound),
            ControlTile::DoNotDisturb => Self::NotificationQuiet,
            ControlTile::BatterySaver => Self::System(crate::system_controls::Action::BatterySaver),
            ControlTile::Settings => Self::Launch(Tool::Settings),
            ControlTile::Power => Self::Power,
            ControlTile::MoreControls => Self::Controls,
        }
    }
}

pub fn control_action_available(action: Action, native: bool, notifications: bool) -> bool {
    match action {
        Action::NotificationQuiet | Action::Notifications => notifications,
        Action::Slider(_) | Action::Power | Action::Controls | Action::Tray => native,
        Action::System(crate::system_controls::Action::BatterySaver) => native,
        _ => true,
    }
}

pub fn control_rows(layout: &DesktopControls, native: bool) -> impl Iterator<Item = Action> + '_ {
    layout.tiles.iter().filter_map(move |&(tile, visible)| {
        let action = Action::from(tile);
        (visible && control_action_available(action, native, native)).then_some(action)
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Slider,
    Tile,
    Footer,
}

fn slot(action: Action) -> Slot {
    match action {
        Action::Slider(_) => Slot::Slider,
        Action::Launch(Tool::Settings) | Action::Power | Action::Controls => Slot::Footer,
        _ => Slot::Tile,
    }
}

/// Quick settings targets in visual and keyboard order: slider cards, the tile
/// grid, then the round footer buttons.
pub fn center_layout(layout: &DesktopControls, native: bool) -> Vec<(Action, Rect)> {
    let actions: Vec<_> = control_rows(layout, native).collect();
    let of = |kind| actions.iter().copied().filter(move |&a| slot(a) == kind);
    let mut placed = Vec::with_capacity(actions.len());
    let mut y = HEADER_HEIGHT;
    for action in of(Slot::Slider) {
        placed.push((action, (INSET, y, INNER_WIDTH, SLIDER_HEIGHT)));
        y += SLIDER_HEIGHT + GAP;
    }
    let tiles = of(Slot::Tile).count();
    for (index, action) in of(Slot::Tile).enumerate() {
        let row = (index / 2) as f64;
        let left = INSET + (index % 2) as f64 * (TILE_WIDTH + GAP);
        let width = if index % 2 == 0 && index + 1 == tiles {
            INNER_WIDTH
        } else {
            TILE_WIDTH
        };
        placed.push((
            action,
            (left, y + row * (TILE_HEIGHT + GAP), width, TILE_HEIGHT),
        ));
    }
    let buttons = of(Slot::Footer).count() as f64;
    let mut x = f64::from(PANEL_WIDTH) - INSET - buttons * (FOOTER_BUTTON + 8.0) + 8.0;
    for action in of(Slot::Footer) {
        placed.push((action, (x, FOOTER_Y, FOOTER_BUTTON, FOOTER_BUTTON)));
        x += FOOTER_BUTTON + 8.0;
    }
    placed
}

pub fn control_order(layout: &DesktopControls, native: bool) -> impl Iterator<Item = Action> {
    center_layout(layout, native)
        .into_iter()
        .map(|(action, _)| action)
}

fn controls_layout() -> [(Action, Rect); 8] {
    use crate::system_controls::Action as Sys;
    let media = (INNER_WIDTH - 2.0 * 8.0) / 3.0;
    let media_rect = |index: f64| {
        (
            INSET + index * (media + 8.0),
            MEDIA_ROW,
            media,
            ROW_TARGET_HEIGHT,
        )
    };
    [
        (
            Action::Slider(SliderKind::Brightness),
            (INSET, HEADER_HEIGHT, INNER_WIDTH, SLIDER_HEIGHT),
        ),
        (
            Action::Slider(SliderKind::Volume),
            (
                INSET,
                HEADER_HEIGHT + SLIDER_HEIGHT + GAP,
                INNER_WIDTH,
                SLIDER_HEIGHT,
            ),
        ),
        (
            Action::System(Sys::Mute),
            (INSET, CONTROLS_ROW, INNER_WIDTH, ROW_TARGET_HEIGHT),
        ),
        (Action::System(Sys::Previous), media_rect(0.0)),
        (Action::System(Sys::PlayPause), media_rect(1.0)),
        (Action::System(Sys::Next), media_rect(2.0)),
        (
            Action::Tray,
            (
                INSET,
                MEDIA_ROW + ROW_HEIGHT + 6.0,
                INNER_WIDTH,
                ROW_TARGET_HEIGHT,
            ),
        ),
        (
            Action::QuickBack,
            (
                INSET,
                MEDIA_ROW + 2.0 * ROW_HEIGHT + 6.0,
                INNER_WIDTH,
                ROW_TARGET_HEIGHT,
            ),
        ),
    ]
}

fn contains((left, top, width, height): Rect, x: f64, y: f64) -> bool {
    (left..left + width).contains(&x) && (top..top + height).contains(&y)
}

const fn list_height(rows: usize, extra: f64) -> i32 {
    (FIRST_ROW + rows as f64 * ROW_HEIGHT + extra) as i32
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Panel {
    #[default]
    Closed,
    Settings,
    Power,
    Shutdown,
    Logout,
    Notifications,
    Controls,
    Tray,
    TrayMenu,
}

impl Panel {
    pub fn open(self) -> bool {
        self != Self::Closed
    }

    pub fn has_sliders(self) -> bool {
        matches!(self, Self::Settings | Self::Controls)
    }

    pub fn is_center(self) -> bool {
        matches!(self, Self::Settings | Self::Notifications)
    }

    pub(super) fn size(self) -> (i32, i32) {
        match self {
            Self::Settings => (PANEL_WIDTH, CENTER_HEIGHT),
            Self::Controls => (
                PANEL_WIDTH,
                (MEDIA_ROW + 3.0 * ROW_HEIGHT + 6.0 + INSET) as i32,
            ),
            Self::Tray => (PANEL_WIDTH, list_height(9, 10.0)),
            Self::TrayMenu => (PANEL_WIDTH, list_height(10, 10.0)),
            Self::Notifications => super::notifications::SIZE,
            Self::Power => (PANEL_WIDTH, list_height(POWER_ROWS.len(), 26.0)),
            _ => (PANEL_WIDTH, (CANCEL_ROW + ROW_TARGET_HEIGHT + INSET) as i32),
        }
    }
}

pub struct Swipe {
    starting_mix: f64,
    distance: f64,
    horizontal: f64,
    vertical: f64,
    velocity: f64,
    updated_at: Instant,
}

impl Swipe {
    pub fn new(mix: f64, width: i32, now: Instant) -> Self {
        Self {
            starting_mix: mix,
            distance: (f64::from(width) * 0.38).max(75.0),
            horizontal: 0.0,
            vertical: 0.0,
            velocity: 0.0,
            updated_at: now,
        }
    }

    pub fn update(&mut self, dx: f64, dy: f64, now: Instant) {
        let elapsed = now
            .saturating_duration_since(self.updated_at)
            .as_secs_f64()
            .max(0.001);
        self.horizontal += dx;
        self.vertical += dy;
        self.velocity =
            (0.45 * self.velocity - 0.55 * dx / self.distance / elapsed).clamp(-12.0, 12.0);
        self.updated_at = now;
    }

    pub fn mix(&self) -> f64 {
        (self.starting_mix - self.horizontal / self.distance).clamp(0.0, 1.0)
    }

    pub fn end(self, current: Panel, cancelled: bool, now: Instant) -> (Panel, Duration) {
        let velocity = if now.saturating_duration_since(self.updated_at) < Duration::from_millis(85)
        {
            self.velocity
        } else {
            0.0
        };
        let horizontal =
            self.horizontal.abs() > self.vertical.abs() && self.horizontal.abs() >= 12.0;
        let next = if cancelled || !horizontal {
            current
        } else if self.mix() + velocity * 0.075 >= 0.5 {
            Panel::Notifications
        } else {
            Panel::Settings
        };
        let duration = Duration::from_secs_f64((0.20 - velocity.abs() * 0.010).clamp(0.09, 0.20));
        (next, duration)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Status {
    pub clock: String,
    pub date: String,
    pub local_minutes: Option<u16>,
    show_date: bool,
    battery_position: crate::preferences::BatteryPosition,
    network: &'static str,
    bluetooth: &'static str,
    usb_storage: bool,
    pub battery: Option<(u8, bool)>,
}

impl Status {
    pub fn read() -> Self {
        let now = DateTime::now_local().ok();
        let prefs = crate::preferences::appearance();
        let format = match (prefs.clock_12_hour, prefs.clock_seconds) {
            (true, true) => "%I:%M:%S %p",
            (true, false) => "%I:%M %p",
            (false, true) => "%H:%M:%S",
            (false, false) => "%H:%M",
        };
        let clock = now
            .as_ref()
            .and_then(|time| time.format(format).ok())
            .map_or_else(|| "--:--".into(), Into::into);
        let local_minutes = now
            .as_ref()
            .map(|time| (time.hour() * 60 + time.minute()) as u16);
        let date = now
            .and_then(|time| time.format("%a, %b %e").ok())
            .map_or_else(String::new, |date| {
                date.split_whitespace().collect::<Vec<_>>().join(" ")
            });

        let mut wireless = false;
        let mut wireless_up = false;
        let mut wired_up = false;
        for interface in fs::read_dir("/sys/class/net")
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = interface.path();
            let is_wifi = path.join("wireless").is_dir() || path.join("phy80211").exists();
            wireless |= is_wifi;
            if interface.file_name() != "lo"
                && path.join("device").exists()
                && fs::read_to_string(path.join("operstate"))
                    .is_ok_and(|state| state.trim() == "up")
            {
                wireless_up |= is_wifi;
                wired_up |= !is_wifi;
            }
        }
        let network = if wireless_up {
            "Wi-Fi connected"
        } else if wired_up {
            "Wired connection"
        } else if wireless {
            "Wi-Fi disconnected"
        } else {
            "Disconnected"
        };

        let bluetooth = if fs::read_dir("/sys/class/bluetooth")
            .into_iter()
            .flatten()
            .flatten()
            .any(|entry| {
                entry.file_name().to_str().is_some_and(|name| {
                    name.strip_prefix("hci").is_some_and(|number| {
                        !number.is_empty() && number.bytes().all(|n| n.is_ascii_digit())
                    })
                })
            }) {
            "Manage devices"
        } else {
            "No adapter detected"
        };
        let usb_storage = fs::read_dir("/sys/block")
            .into_iter()
            .flatten()
            .flatten()
            .any(|device| {
                fs::canonicalize(device.path().join("device")).is_ok_and(|path| {
                    path.components().any(|part| {
                        part.as_os_str().to_str().is_some_and(|name| {
                            name.strip_prefix("usb").is_some_and(|bus| {
                                !bus.is_empty() && bus.bytes().all(|n| n.is_ascii_digit())
                            })
                        })
                    })
                })
            });
        let battery = fs::read_dir("/sys/class/power_supply")
            .into_iter()
            .flatten()
            .flatten()
            .find_map(|supply| {
                let path = supply.path();
                let kind = fs::read_to_string(path.join("type")).ok()?;
                let scope = fs::read_to_string(path.join("scope")).unwrap_or_default();
                if kind.trim() != "Battery" || scope.trim() == "Device" {
                    return None;
                }
                let capacity: u8 = fs::read_to_string(path.join("capacity"))
                    .ok()?
                    .trim()
                    .parse()
                    .ok()?;
                let charging = fs::read_to_string(path.join("status"))
                    .is_ok_and(|status| status.trim() == "Charging");
                Some((capacity.min(100), charging))
            });
        Self {
            clock,
            date,
            local_minutes,
            show_date: prefs.clock_date,
            battery_position: prefs.battery_position,
            network,
            bluetooth,
            usb_storage,
            battery,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct View {
    pub theme: crate::palette::Theme,
    pub status: Status,
    pub desktop_controls: DesktopControls,
    pub controls: crate::system_controls::Snapshot,
    pub brightness: u8,
    pub slider_preview: Option<(SliderKind, u8)>,
    pub slider_pending: [Option<u8>; 2],
    // The panel texture is drawn at twice the logical resolution.
    pub slider_pixels: [Option<u16>; 2],
    pub tray_request: Option<u64>,
    pub tray_path: Vec<i32>,
    pub tray_page: usize,
    pub panel: Panel,
    pub workspace: usize,
    pub occupied: [bool; WORKSPACE_COUNT],
    pub hovered: Option<Action>,
    pub focused: Option<Action>,
    pub overview: bool,
    pub native: bool,
    pub notifications: bool,
    pub unread: bool,
    pub quiet: bool,
    pub error: Option<&'static str>,
    pub solid: bool,
    pub full: bool,
}

#[derive(PartialEq, Eq)]
struct BarView {
    compact_tray: bool,
    theme: crate::palette::Theme,
    clock: Option<(String, String)>,
    pill: Option<((u8, bool), bool)>,
    network: &'static str,
    bluetooth: &'static str,
    usb_storage: bool,
    panel_open: bool,
    alerts_open: bool,
    workspace: usize,
    occupied: [bool; WORKSPACE_COUNT],
    hovered: Option<Action>,
    overview: bool,
    notifications: bool,
    unread: bool,
    solid: bool,
    full: bool,
}

impl BarView {
    fn new(size: Size<i32, Physical>, view: &View) -> Self {
        let width = f64::from(size.w) / (f64::from(size.h) / BAR_HEIGHT);
        let notifications = view.notifications && width >= 500.0;
        Self {
            theme: view.theme,
            compact_tray: view.desktop_controls.compact_tray,
            pill: view
                .status
                .battery
                .filter(|_| {
                    width >= 720.0
                        && view.status.battery_position
                            != crate::preferences::BatteryPosition::Hidden
                })
                .map(|value| {
                    (
                        value,
                        view.status.battery_position == crate::preferences::BatteryPosition::Left,
                    )
                }),
            clock: (width >= 420.0).then(|| {
                (
                    if view.status.show_date {
                        view.status.date.clone()
                    } else {
                        String::new()
                    },
                    view.status.clock.clone(),
                )
            }),
            network: view.status.network,
            bluetooth: view.status.bluetooth,
            usb_storage: view.status.usb_storage,
            panel_open: view.panel.open(),
            alerts_open: notifications && view.panel == Panel::Notifications,
            occupied: if workspaces_fit(width) {
                view.occupied
            } else {
                [false; WORKSPACE_COUNT]
            },
            workspace: if workspaces_fit(width) {
                view.workspace
            } else {
                0
            },
            hovered: view.hovered.filter(|action| match action {
                Action::ShowDesktop | Action::Toggle => true,
                Action::Workspace(_) => workspaces_fit(width),
                Action::Overview => workspaces_fit(width),
                Action::Notifications => notifications,
                _ => false,
            }),
            overview: workspaces_fit(width) && view.overview,
            notifications,
            unread: notifications && view.unread,
            solid: view.solid,
            full: view.full,
        }
    }
}

#[derive(Default)]
pub struct StatusBar {
    rendered: Option<(Size<i32, Physical>, BarView, SceneTexture)>,
    panel: Option<(View, SceneTexture)>,
}

impl StatusBar {
    pub fn texture(
        &mut self,
        renderer: &mut SceneRenderer,
        size: Size<i32, Physical>,
        view: &View,
    ) -> Result<&SceneTexture, Box<dyn Error>> {
        let view = BarView::new(size, view);
        if !self
            .rendered
            .as_ref()
            .is_some_and(|(old_size, old_view, _)| *old_size == size && *old_view == view)
        {
            let texture = theme::texture(renderer, size, |context| paint(context, size, &view))?;
            self.rendered = Some((size, view, texture));
        }
        Ok(&self.rendered.as_ref().expect("status bar was rendered").2)
    }

    pub fn panel(
        &mut self,
        renderer: &mut SceneRenderer,
        view: &View,
    ) -> Result<&SceneTexture, Box<dyn Error>> {
        if !self
            .panel
            .as_ref()
            .is_some_and(|(old_view, _)| old_view == view)
        {
            let (width, height) = view.panel.size();
            let texture = theme::texture(renderer, (width * 2, height * 2).into(), |context| {
                context.scale(2.0, 2.0);
                paint_panel(context, view)
            })?;
            self.panel = Some((view.clone(), texture));
        }
        Ok(&self.panel.as_ref().expect("settings panel was rendered").1)
    }
}

pub fn bounds(output: Size<i32, Physical>, scale: f64) -> Rectangle<i32, Physical> {
    let height = (BAR_HEIGHT * scale).clamp(32.0, 116.0).round() as i32;
    Rectangle::new((0, output.h - height).into(), (output.w, height).into())
}

pub fn panel_bounds(
    output: Size<i32, Physical>,
    bar: Rectangle<i32, Physical>,
    panel: Panel,
    display_scale: f64,
) -> Rectangle<i32, Physical> {
    let (panel_w, panel_h) = panel.size();
    let preferred_scale = if panel.is_center() {
        display_scale
    } else {
        f64::from(bar.size.h) / BAR_HEIGHT
    };
    let scale = preferred_scale
        .min(f64::from(output.w - 16) / f64::from(panel_w))
        .min(f64::from(output.h - bar.size.h - 16) / f64::from(panel_h));
    let width = ((f64::from(panel_w) * scale).round() as i32).max(1);
    let height = ((f64::from(panel_h) * scale).round() as i32).max(1);
    Rectangle::new(
        (output.w - width - 8, output.h - bar.size.h - height - 8).into(),
        (width, height).into(),
    )
}

pub fn panel_radius(bounds: Rectangle<i32, Physical>) -> f32 {
    PANEL_RADIUS * bounds.size.w as f32 / PANEL_WIDTH as f32
}

// Keep the cached bar texture independent of the slide animation.
pub fn workspace_marker(
    bar: Rectangle<i32, Physical>,
    position: f64,
) -> Option<Rectangle<i32, Physical>> {
    let scale = f64::from(bar.size.h) / BAR_HEIGHT;
    if scale <= 0.0 || !workspaces_fit(f64::from(bar.size.w) / scale) {
        return None;
    }
    let center = WORKSPACE_X + WORKSPACE_STEP * position + WORKSPACE_WIDTH / 2.0;
    let stretch = 1.0 - 2.0 * (position.fract() - 0.5).abs();
    let width = (12.0 + stretch * 10.0) * scale;
    Some(Rectangle::new(
        bar.loc
            + Point::from((
                (center * scale - width / 2.0).round() as i32,
                (36.0 * scale).round() as i32,
            )),
        (
            (width.round() as i32).max(1),
            ((2.5 * scale).round() as i32).max(1),
        )
            .into(),
    ))
}

fn settings_width(compact: bool) -> f64 {
    if compact { 60. } else { SETTINGS_WIDTH }
}

const DESKTOP_WIDTH: f64 = 12.0;

fn clock_space(width: f64) -> f64 {
    if width >= 720.0 {
        202.0
    } else if width >= 420.0 {
        106.0
    } else {
        0.0
    }
}

// Keep the icon strip out of both the workspace controls and the system tray.
pub fn app_span(bar: Rectangle<i32, Physical>) -> (i32, i32) {
    let scale = f64::from(bar.size.h) / BAR_HEIGHT;
    let width = f64::from(bar.size.w) / scale;
    let left = if workspaces_fit(width) {
        OVERVIEW_X + OVERVIEW_WIDTH + 6.0
    } else {
        0.0
    };
    let right = width
        - DESKTOP_WIDTH
        - SETTINGS_WIDTH
        - clock_space(width)
        - if width >= 500.0 { ALERTS_WIDTH } else { 0.0 };
    ((left * scale).ceil() as i32, (right * scale).floor() as i32)
}

fn workspaces_fit(width: f64) -> bool {
    width >= 820.0
}

pub fn action_at(
    hits: (Rectangle<i32, Physical>, Rectangle<i32, Physical>),
    point: Point<f64, Logical>,
    panel: Panel,
    native: bool,
    layout: &DesktopControls,
) -> Option<Action> {
    let (bar, popup) = hits;
    if bar.to_f64().to_logical(1.0).contains(point) {
        let scale = f64::from(bar.size.h) / BAR_HEIGHT;
        let width = f64::from(bar.size.w) / scale;
        let x = point.x / scale;
        let y = (point.y - f64::from(bar.loc.y)) / scale;
        if x >= width - DESKTOP_WIDTH {
            return Some(Action::ShowDesktop);
        }
        let tray_end = width - DESKTOP_WIDTH - clock_space(width);
        let settings_start = tray_end - settings_width(layout.compact_tray);
        if x >= tray_end {
            return (native && width >= 500.).then_some(Action::Notifications);
        }
        if x >= settings_start {
            return Some(Action::Toggle);
        }
        if native && width >= 500. && x >= settings_start - ALERTS_WIDTH {
            return Some(Action::Notifications);
        }
        let row_y = BAR_TARGET_Y..BAR_TARGET_Y + BAR_TARGET_HEIGHT;
        if workspaces_fit(width)
            && (OVERVIEW_X..OVERVIEW_X + OVERVIEW_WIDTH).contains(&x)
            && row_y.contains(&y)
        {
            return Some(Action::Overview);
        }
        if workspaces_fit(width) && row_y.contains(&y) {
            return (0..WORKSPACE_COUNT)
                .find(|index| {
                    let left = WORKSPACE_X + *index as f64 * WORKSPACE_STEP;
                    (left..left + WORKSPACE_WIDTH).contains(&x)
                })
                .map(Action::Workspace);
        }
    } else if panel.open() && popup.to_f64().to_logical(1.0).contains(point) {
        let (panel_w, panel_h) = panel.size();
        let x = (point.x - f64::from(popup.loc.x)) * f64::from(panel_w) / f64::from(popup.size.w);
        let y = (point.y - f64::from(popup.loc.y)) * f64::from(panel_h) / f64::from(popup.size.h);
        if panel == Panel::Settings {
            if contains(SWITCH_RECT, x, y) {
                return Some(Action::Notifications);
            }
            return center_layout(layout, native)
                .into_iter()
                .find(|&(_, rect)| contains(rect, x, y))
                .map(|(action, rect)| {
                    if action == Action::Slider(SliderKind::Volume)
                        && contains(mute_rect(rect.1), x, y)
                    {
                        Action::System(crate::system_controls::Action::Mute)
                    } else {
                        action
                    }
                });
        }
        if panel == Panel::Controls {
            return controls_layout()
                .into_iter()
                .find(|&(_, rect)| contains(rect, x, y))
                .map(|(action, _)| action);
        }
        if (ROW_X..ROW_X + ROW_WIDTH).contains(&x) {
            let offset = y - FIRST_ROW;
            if matches!(panel, Panel::Logout | Panel::Shutdown) {
                return match y {
                    y if (CONFIRM_ROW..CONFIRM_ROW + ROW_TARGET_HEIGHT).contains(&y) => {
                        Some(if panel == Panel::Logout {
                            Action::Logout
                        } else {
                            Action::Shutdown
                        })
                    }
                    y if (CANCEL_ROW..CANCEL_ROW + ROW_TARGET_HEIGHT).contains(&y) => {
                        Some(Action::Cancel)
                    }
                    _ => None,
                };
            }
            if offset >= 0.0 && offset % ROW_HEIGHT < ROW_TARGET_HEIGHT {
                return match (panel, (offset / ROW_HEIGHT) as usize) {
                    (Panel::Power, row) if native => POWER_ROWS.get(row).map(|entry| entry.0),
                    (Panel::Tray, 8) => Some(Action::QuickBack),
                    (Panel::Tray, row) if row < 8 => Some(Action::TrayRow(row)),
                    (Panel::TrayMenu, row) if row < 7 => Some(Action::TrayMenuRow(row)),
                    (Panel::TrayMenu, 7) => Some(Action::TrayPage(-1)),
                    (Panel::TrayMenu, 8) => Some(Action::TrayPage(1)),
                    (Panel::TrayMenu, 9) => Some(Action::TrayBack),
                    _ => None,
                };
            }
        }
    }
    None
}

fn paint(context: &Context, size: Size<i32, Physical>, view: &BarView) -> Result<(), CairoError> {
    let colors = view.theme.colors();
    let scale = f64::from(size.h) / BAR_HEIGHT;
    let width = f64::from(size.w) / scale;
    context.scale(scale, scale);
    let opacity = if view.solid {
        1.0
    } else if view.full {
        0.70
    } else {
        0.85
    };
    theme::ink(context, colors.base, opacity);
    context.paint()?;
    theme::ink(context, colors.text, 0.13);
    context.rectangle(0.0, 0.0, width, 1.0);
    context.fill()?;
    let end = width - DESKTOP_WIDTH;
    theme::ink(
        context,
        colors.text,
        if view.hovered == Some(Action::ShowDesktop) {
            0.65
        } else {
            0.24
        },
    );
    context.rectangle(end, 10., 1., 28.);
    context.fill()?;
    if workspaces_fit(width) {
        for index in 0..WORKSPACE_COUNT {
            let x = WORKSPACE_X + index as f64 * WORKSPACE_STEP;
            let active = index == view.workspace;
            let hovered = view.hovered == Some(Action::Workspace(index));
            let center = x + WORKSPACE_WIDTH / 2.0;
            theme::rounded(
                context,
                (x, BAR_TARGET_Y, WORKSPACE_WIDTH, BAR_TARGET_HEIGHT),
                8.0,
            );
            theme::ink(
                context,
                colors.accent,
                if active {
                    0.23
                } else if hovered {
                    0.16
                } else {
                    0.07
                },
            );
            context.fill_preserve()?;
            theme::ink(context, colors.accent, if active { 0.43 } else { 0.0 });
            context.set_line_width(1.0);
            context.stroke()?;
            theme::ink(
                context,
                if active { colors.text } else { colors.muted },
                1.0,
            );
            theme::font(context, 17.0, FontWeight::Normal);
            centered(context, &(index + 1).to_string(), center, 30.0)?;
            if !active && view.occupied[index] {
                theme::ink(context, colors.accent, 0.85);
                theme::dot(context, center, 36.0, 1.8)?;
            }
        }
        let hovered = view.hovered == Some(Action::Overview);
        if hovered || view.overview {
            theme::rounded(
                context,
                (OVERVIEW_X, BAR_TARGET_Y, OVERVIEW_WIDTH, BAR_TARGET_HEIGHT),
                8.0,
            );
            theme::ink(
                context,
                colors.accent,
                if view.overview { 0.30 } else { 0.16 },
            );
            context.fill()?;
        }
        theme::ink(
            context,
            if view.overview {
                colors.text
            } else {
                colors.muted
            },
            1.0,
        );
        context.set_line_width(1.5);
        for (x, y, w, h) in [
            (122.0, 17.0, 8.0, 7.0),
            (134.0, 17.0, 8.0, 7.0),
            (122.0, 27.0, 20.0, 4.0),
        ] {
            theme::rounded(context, (x, y, w, h), 1.5);
        }
        context.stroke()?;
    }
    let start = end - clock_space(width);
    if let Some((date, clock)) = &view.clock {
        let mut center = end - 53.;
        if let Some((value, before)) = view.pill {
            let x = if before {
                start + 6.
            } else {
                center -= 96.;
                end - theme::PILL_WIDTH - 6.
            };
            theme::battery_pill(context, x, 11., value, colors.text)?;
        }
        theme::ink(context, colors.text, 1.);
        theme::font(context, 14., FontWeight::Normal);
        let time = theme::fit_text(context, clock, 100.)?;
        centered(
            context,
            &time,
            center,
            if date.is_empty() { 29. } else { 20. },
        )?;
        if !date.is_empty() {
            theme::font(context, 12., FontWeight::Normal);
            let day = theme::fit_text(context, date, 100.)?;
            centered(context, &day, center, 37.)?;
        }
    }
    let width = start;
    context.new_path();
    context.translate(0., 3.);
    if view.notifications {
        let x = width - settings_width(view.compact_tray) - ALERTS_WIDTH;
        if view.alerts_open || view.hovered == Some(Action::Notifications) {
            theme::rounded(
                context,
                (x, BAR_TARGET_Y - 3., ALERTS_WIDTH - 4.0, BAR_TARGET_HEIGHT),
                8.0,
            );
            theme::ink(context, colors.accent, 0.16);
            context.fill()?;
        }
        theme::ink(context, colors.text, 1.0);
        let cx = x + 16.;
        context.set_line_width(1.6);
        context.arc(cx, 19., 6., std::f64::consts::PI, std::f64::consts::TAU);
        context.line_to(cx + 8., 26.);
        context.line_to(cx - 8., 26.);
        context.close_path();
        context.stroke()?;
        theme::dot(context, cx, 29., 1.4)?;
        if view.unread {
            theme::ink(context, colors.accent, 1.0);
            theme::dot(context, x + ALERTS_WIDTH - 8.0, 10.0, 3.0)?;
        }
    }

    if view.panel_open || view.hovered == Some(Action::Toggle) {
        theme::rounded(
            context,
            (
                width - settings_width(view.compact_tray),
                BAR_TARGET_Y - 3.,
                settings_width(view.compact_tray) - 6.0,
                BAR_TARGET_HEIGHT,
            ),
            8.0,
        );
        theme::ink(context, colors.accent, 0.16);
        context.fill()?;
    }
    context.set_line_cap(LineCap::Round);
    context.set_line_width(1.7);
    if !view.compact_tray {
        let usb = width - 91.0;
        theme::ink(
            context,
            if view.usb_storage {
                colors.warning
            } else {
                colors.muted
            },
            1.0,
        );
        context.move_to(usb, 28.0);
        context.line_to(usb, 13.0);
        context.rel_line_to(-3.0, 3.0);
        context.move_to(usb, 13.0);
        context.rel_line_to(3.0, 3.0);
        context.move_to(usb, 24.0);
        context.rel_line_to(-5.0, -3.0);
        context.rel_line_to(0.0, -3.0);
        context.move_to(usb, 24.0);
        context.rel_line_to(5.0, -3.0);
        context.rel_line_to(0.0, -3.0);
        context.stroke()?;

        let bluetooth = width - 68.0;
        theme::ink(
            context,
            if view.bluetooth == "Manage devices" {
                colors.accent
            } else {
                colors.muted
            },
            0.89,
        );
        context.move_to(bluetooth, 28.0);
        context.line_to(bluetooth, 14.0);
        context.rel_line_to(4.3, 3.8);
        context.rel_line_to(-8.6, 7.0);
        context.move_to(bluetooth - 4.3, 17.5);
        context.rel_line_to(8.6, 7.0);
        context.line_to(bluetooth, 28.0);
        context.stroke()?;
    }
    let net = width - 42.0;
    theme::ink(
        context,
        if matches!(view.network, "Wi-Fi connected" | "Wired connection") {
            colors.accent
        } else {
            colors.muted
        },
        1.0,
    );
    if view.network == "Wired connection" {
        theme::rounded(context, (net - 7.0, 15.0, 14.0, 10.0), 2.0);
        context.move_to(net - 3.0, 28.0);
        context.line_to(net + 3.0, 28.0);
        context.stroke()?;
    } else {
        for radius in [5.0, 9.0, 13.0] {
            context.new_sub_path();
            context.arc(net, 27.0, radius, -2.27, -0.87);
        }
        context.stroke()?;
        theme::dot(context, net, 27.0, 1.1)?;
    }
    let arrow = width - 15.0;
    let tilt = if view.panel_open { 1.0 } else { -1.0 };
    theme::ink(context, colors.text, 0.90);
    context.move_to(arrow - 4.5, 21.0 - 2.0 * tilt);
    context.line_to(arrow, 21.0 + 2.5 * tilt);
    context.line_to(arrow + 4.5, 21.0 - 2.0 * tilt);
    context.stroke()
}

fn centered(context: &Context, text: &str, x: f64, baseline: f64) -> Result<(), CairoError> {
    let extent = context.text_extents(text)?;
    context.move_to(x - extent.width() / 2.0 - extent.x_bearing(), baseline);
    context.show_text(text)
}

fn panel_row(
    context: &Context,
    view: &View,
    y: f64,
    action: Action,
    label: &str,
    detail: &str,
) -> Result<(), CairoError> {
    let rect = (ROW_X, y, ROW_WIDTH, ROW_TARGET_HEIGHT);
    card(context, view, rect, action, false)?;
    let colors = view.theme.colors();
    let left = ROW_X + 16.0;
    let right = ROW_X + ROW_WIDTH - 16.0;
    let baseline = y + 27.0;
    let mut label_width = right - left;
    if !detail.is_empty() {
        theme::font(context, 14.0, FontWeight::Normal);
        theme::ink(context, colors.muted, 1.0);
        let detail = theme::fit_text(context, detail, 170.0)?;
        let advance = context.text_extents(&detail)?.x_advance();
        context.move_to(right - advance, baseline);
        context.show_text(&detail)?;
        // Tray rows with an icon use a blank detail to reserve space for the icon.
        label_width -= advance.max(38.0) + 12.0;
    }
    theme::font(context, 15.0, FontWeight::Bold);
    theme::ink(context, colors.text, 1.0);
    let label = theme::fit_text(context, label, label_width)?;
    context.move_to(left, baseline);
    context.show_text(&label)
}

fn card(
    context: &Context,
    view: &View,
    rect: Rect,
    action: Action,
    active: bool,
) -> Result<(), CairoError> {
    let colors = view.theme.colors();
    let hovered = view.hovered == Some(action);
    let radius = if rect.3 > ROW_TARGET_HEIGHT {
        CARD_RADIUS
    } else {
        12.0
    };
    let tint = if active {
        crate::palette::mix(
            colors.surface,
            colors.accent,
            if hovered { 0.34 } else { 0.24 },
        )
    } else if hovered {
        colors.selected
    } else {
        colors.surface
    };
    theme::frost_surface(
        context,
        rect,
        radius,
        tint,
        colors.text,
        if view.solid {
            0.96
        } else if hovered || active {
            0.92
        } else {
            0.76
        },
    )?;
    if view.focused == Some(action) {
        focus_ring(context, rect, radius, colors.accent)?;
    }
    Ok(())
}

fn mute_rect(y: f64) -> Rect {
    (SLIDER_X - 7., y + 5., 32., 32.)
}

fn slider_row(
    context: &Context,
    view: &View,
    y: f64,
    title: &str,
    value: Option<u8>,
    min: u8,
    error: bool,
) -> Result<(), CairoError> {
    let colors = view.theme.colors();
    let kind = if min == 0 {
        SliderKind::Volume
    } else {
        SliderKind::Brightness
    };
    card(
        context,
        view,
        (INSET, y, INNER_WIDTH, SLIDER_HEIGHT),
        Action::Slider(kind),
        false,
    )?;
    let muted = kind == SliderKind::Volume && view.controls.muted == Some(true);
    let icon = match kind {
        SliderKind::Volume if muted || value == Some(0) => Icon::VolumeMuted,
        SliderKind::Volume => Icon::Volume,
        SliderKind::Brightness => Icon::Brightness,
    };
    if kind == SliderKind::Volume && view.panel == Panel::Settings && value.is_some() {
        let mute = Action::System(crate::system_controls::Action::Mute);
        let rect = mute_rect(y);
        if view.hovered == Some(mute) || muted {
            theme::rounded(context, rect, 6.);
            theme::ink(context, colors.selected, 1.);
            context.fill()?;
        }
        if view.focused == Some(mute) {
            focus_ring(context, rect, 6., colors.accent)?;
        }
    }
    draw_icon(context, icon, SLIDER_X + 9.0, y + 22.0, colors.text)?;
    theme::font(context, 14.0, FontWeight::Bold);
    theme::ink(context, colors.text, 1.0);
    context.move_to(SLIDER_X + 28.0, y + 27.0);
    context.show_text(title)?;
    let detail = if error {
        "Control failed".into()
    } else if view.slider_pending[kind.index()].is_some()
        && !view
            .slider_preview
            .is_some_and(|(dragged, _)| dragged == kind)
    {
        format!("{}% · Applying", value.unwrap_or_default())
    } else if muted {
        "Muted".into()
    } else {
        value.map_or_else(|| "Unavailable".into(), |n| format!("{n}%"))
    };
    theme::font(context, 14.0, FontWeight::Normal);
    theme::ink(
        context,
        if error { colors.warning } else { colors.muted },
        1.0,
    );
    context.move_to(
        SLIDER_X + SLIDER_WIDTH - context.text_extents(&detail)?.x_advance(),
        y + 27.0,
    );
    context.show_text(&detail)?;
    let track = y + 41.0;
    theme::rounded(context, (SLIDER_X, track, SLIDER_WIDTH, 6.0), 3.0);
    theme::ink(context, colors.muted, 0.28);
    context.fill()?;
    if let Some(value) = value {
        let fill = view.slider_pixels[kind.index()]
            .map_or_else(|| slider_fill(value, min), |pixels| f64::from(pixels) / 2.0);
        if fill > 0.0 {
            theme::rounded(context, (SLIDER_X, track, fill, 6.0), 3.0);
            theme::ink(context, colors.accent, if muted { 0.45 } else { 1.0 });
            context.fill()?;
        }
        if view
            .slider_preview
            .is_some_and(|(dragged, _)| dragged == kind)
        {
            theme::ink(context, colors.accent, 0.30);
            theme::dot(context, SLIDER_X + fill, track + 3.0, 13.0)?;
        }
        theme::ink(context, colors.text, 1.0);
        theme::dot(context, SLIDER_X + fill, track + 3.0, 8.0)?;
    }
    Ok(())
}

pub fn focus_ring(
    context: &Context,
    (x, y, width, height): Rect,
    radius: f64,
    color: crate::palette::Color,
) -> Result<(), CairoError> {
    theme::rounded(
        context,
        (x + 1.0, y + 1.0, width - 2.0, height - 2.0),
        (radius - 1.0).max(1.0),
    );
    theme::ink(context, color, 1.0);
    context.set_line_width(2.0);
    context.stroke()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Icon {
    Volume,
    VolumeMuted,
    Keyboard,
    Microphone,
    Brightness,
    Wifi,
    WifiOff,
    Wired,
    Bluetooth,
    Headphones,
    Moon,
    Leaf,
    Gear,
    Power,
    Sliders,
}

pub(super) fn draw_icon(
    context: &Context,
    icon: Icon,
    cx: f64,
    cy: f64,
    color: crate::palette::Color,
) -> Result<(), CairoError> {
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};
    context.save()?;
    context.new_path();
    context.set_line_cap(LineCap::Round);
    context.set_line_join(vte4::gtk::cairo::LineJoin::Round);
    context.set_line_width(1.8);
    theme::ink(context, color, 1.0);
    match icon {
        Icon::Keyboard => {
            theme::rounded(context, (cx - 10., cy - 6., 20., 12.), 2.);
            for row in [-3., 0.] {
                for offset in [-6., -2., 2., 6.] {
                    context.move_to(cx + offset, cy + row);
                    context.line_to(cx + offset + 0.3, cy + row);
                }
            }
            context.move_to(cx - 4., cy + 3.);
            context.line_to(cx + 4., cy + 3.);
        }
        Icon::Microphone => {
            theme::rounded(context, (cx - 3., cy - 9., 6., 12.), 3.);
            context.new_sub_path();
            context.arc(cx, cy, 6., 0., PI);
            context.move_to(cx, cy + 6.);
            context.line_to(cx, cy + 9.);
        }
        Icon::Volume | Icon::VolumeMuted => {
            context.move_to(cx - 8.0, cy - 3.0);
            context.line_to(cx - 4.5, cy - 3.0);
            context.line_to(cx, cy - 7.5);
            context.line_to(cx, cy + 7.5);
            context.line_to(cx - 4.5, cy + 3.0);
            context.line_to(cx - 8.0, cy + 3.0);
            context.close_path();
            context.stroke()?;
            if icon == Icon::Volume {
                for radius in [4.0, 8.0] {
                    context.new_sub_path();
                    context.arc(cx + 0.5, cy, radius, -0.75, 0.75);
                }
            } else {
                context.move_to(cx + 3.5, cy - 3.5);
                context.rel_line_to(7.0, 7.0);
                context.move_to(cx + 10.5, cy - 3.5);
                context.rel_line_to(-7.0, 7.0);
            }
        }
        Icon::Brightness => {
            context.arc(cx, cy, 3.8, 0.0, TAU);
            for index in 0..8 {
                let angle = f64::from(index) * FRAC_PI_4;
                context.move_to(cx + 6.8 * angle.cos(), cy + 6.8 * angle.sin());
                context.line_to(cx + 9.0 * angle.cos(), cy + 9.0 * angle.sin());
            }
        }
        Icon::Wifi | Icon::WifiOff => {
            if icon == Icon::WifiOff {
                theme::ink(context, color, 0.55);
            }
            for radius in [4.5, 8.5, 12.5] {
                context.new_sub_path();
                context.arc(cx, cy + 6.0, radius, -2.36, -0.78);
            }
            context.stroke()?;
            theme::dot(context, cx, cy + 6.0, 1.4)?;
            if icon == Icon::WifiOff {
                theme::ink(context, color, 1.0);
                context.move_to(cx - 8.0, cy - 7.0);
                context.line_to(cx + 8.0, cy + 8.0);
            }
        }
        Icon::Wired => {
            theme::rounded(context, (cx - 7.0, cy - 6.0, 14.0, 9.0), 2.0);
            context.move_to(cx - 3.0, cy + 7.0);
            context.line_to(cx + 3.0, cy + 7.0);
            context.move_to(cx, cy + 3.0);
            context.line_to(cx, cy + 7.0);
        }
        Icon::Bluetooth => {
            context.move_to(cx - 4.5, cy - 4.0);
            context.line_to(cx + 4.5, cy + 4.0);
            context.line_to(cx, cy + 8.0);
            context.line_to(cx, cy - 8.0);
            context.line_to(cx + 4.5, cy - 4.0);
            context.line_to(cx - 4.5, cy + 4.0);
        }
        Icon::Headphones => {
            context.arc(cx, cy + 1.0, 7.5, PI, TAU);
            context.move_to(cx - 7.5, cy + 1.0);
            context.line_to(cx - 7.5, cy + 6.0);
            context.move_to(cx + 7.5, cy + 1.0);
            context.line_to(cx + 7.5, cy + 6.0);
            context.stroke()?;
            theme::rounded(context, (cx - 9.5, cy + 2.0, 4.5, 7.0), 1.5);
            theme::rounded(context, (cx + 5.0, cy + 2.0, 4.5, 7.0), 1.5);
            context.fill()?;
        }
        Icon::Moon => {
            // The outer disc meets the cut-out circle at angles 0.28 and -1.57.
            context.arc(cx, cy, 7.5, 0.28, TAU - 1.567);
            context.arc_negative(cx + 4.0, cy - 3.0, 6.0, -2.293, 1.006);
            context.close_path();
            context.fill()?;
        }
        Icon::Leaf => {
            context.move_to(cx - 7.0, cy + 7.0);
            context.curve_to(cx - 8.0, cy - 6.0, cx + 2.0, cy - 8.0, cx + 8.0, cy - 8.0);
            context.curve_to(cx + 8.0, cy - 1.0, cx + 5.0, cy + 8.0, cx - 7.0, cy + 7.0);
            context.close_path();
            context.move_to(cx - 7.0, cy + 7.0);
            context.line_to(cx + 2.0, cy - 2.0);
        }
        Icon::Gear => {
            context.arc(cx, cy, 2.8, 0.0, TAU);
            context.new_sub_path();
            context.arc(cx, cy, 6.6, 0.0, TAU);
            for index in 0..8 {
                let angle = f64::from(index) * FRAC_PI_4;
                context.move_to(cx + 6.8 * angle.cos(), cy + 6.8 * angle.sin());
                context.line_to(cx + 9.2 * angle.cos(), cy + 9.2 * angle.sin());
            }
        }
        Icon::Power => {
            context.arc(cx, cy + 1.0, 7.5, -FRAC_PI_2 + 0.75, 3.0 * FRAC_PI_2 - 0.75);
            context.move_to(cx, cy - 8.0);
            context.line_to(cx, cy + 0.5);
        }
        Icon::Sliders => {
            for (row, knob) in [(-5.0, 3.0), (0.0, -3.0), (5.0, 2.0)] {
                context.move_to(cx - 8.0, cy + row);
                context.line_to(cx + 8.0, cy + row);
                context.stroke()?;
                theme::dot(context, cx + knob, cy + row, 2.3)?;
            }
        }
    }
    context.stroke()?;
    context.restore()
}

fn tile(
    context: &Context,
    view: &View,
    action: Action,
    rect: Rect,
    (icon, title, detail, active): (Icon, &str, &str, bool),
) -> Result<(), CairoError> {
    let colors = view.theme.colors();
    card(context, view, rect, action, active)?;
    let (x, y, w, h) = rect;
    draw_icon(
        context,
        icon,
        x + 22.,
        y + h / 2.,
        if active { colors.accent } else { colors.text },
    )?;
    let opens = matches!(action, Action::Launch(_));
    if opens {
        theme::ink(context, colors.muted, 1.);
        context.set_line_width(1.6);
        context.move_to(x + w - 17., y + h / 2. - 4.);
        context.rel_line_to(4., 4.);
        context.rel_line_to(-4., 4.);
        context.stroke()?;
    }
    let left = x + 42.;
    let width = w - 42. - if opens { 26. } else { 9. };
    theme::font(context, 14.0, FontWeight::Bold);
    theme::ink(context, colors.text, 1.0);
    context.move_to(left, y + 30.0);
    context.show_text(&theme::fit_text(context, title, width)?)?;
    theme::font(context, 13.0, FontWeight::Normal);
    theme::ink(context, colors.muted, 1.0);
    context.move_to(left, y + 49.0);
    context.show_text(&theme::fit_text(context, detail, width)?)
}

fn footer_button(
    context: &Context,
    view: &View,
    action: Action,
    (x, y, w, h): Rect,
    icon: Icon,
) -> Result<(), CairoError> {
    let colors = view.theme.colors();
    let hovered = view.hovered == Some(action);
    theme::frost_surface(
        context,
        (x, y, w, h),
        8.,
        if hovered {
            colors.selected
        } else {
            colors.surface
        },
        colors.text,
        if view.solid || hovered { 0.96 } else { 0.80 },
    )?;
    if view.focused == Some(action) {
        focus_ring(context, (x, y, w, h), 8., colors.accent)?;
    }
    draw_icon(context, icon, x + w / 2.0, y + h / 2.0, colors.text)
}

fn media_button(
    context: &Context,
    view: &View,
    action: Action,
    rect: Rect,
) -> Result<(), CairoError> {
    use crate::system_controls::Action as Sys;
    card(context, view, rect, action, false)?;
    let colors = view.theme.colors();
    let (x, y, w, h) = rect;
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    theme::ink(
        context,
        if view.controls.player.is_some() {
            colors.text
        } else {
            colors.muted
        },
        1.0,
    );
    let triangle = |left: f64, direction: f64| {
        context.move_to(left, cy - 6.0);
        context.line_to(left + 8.0 * direction, cy);
        context.line_to(left, cy + 6.0);
        context.close_path();
    };
    match action {
        Action::System(Sys::Previous) => {
            triangle(cx + 1.0, -1.0);
            triangle(cx + 9.0, -1.0);
            context.rectangle(cx - 9.0, cy - 6.0, 2.0, 12.0);
        }
        Action::System(Sys::Next) => {
            triangle(cx - 9.0, 1.0);
            triangle(cx - 1.0, 1.0);
            context.rectangle(cx + 7.0, cy - 6.0, 2.0, 12.0);
        }
        _ if view.controls.playing => {
            context.rectangle(cx - 5.0, cy - 6.5, 3.5, 13.0);
            context.rectangle(cx + 1.5, cy - 6.5, 3.5, 13.0);
        }
        _ => triangle(cx - 3.5, 1.2),
    }
    context.fill()
}

pub fn panel_header(context: &Context, theme: crate::palette::Theme, title: &str) {
    theme::font(context, 19.0, FontWeight::Bold);
    theme::ink(context, theme.colors().text, 1.0);
    context.move_to(INSET + 4.0, 37.0);
    let _ = theme::fit_text(context, title, SWITCH_RECT.0 - INSET - 12.0)
        .and_then(|title| context.show_text(&title));
}

pub const TRAY_PAGE_SIZE: usize = 7;
pub fn tray_entries<'a>(
    snapshot: &'a crate::system_controls::Snapshot,
    request: Option<u64>,
    path: &[i32],
) -> Option<(
    &'a crate::system_controls::TrayMenu,
    Vec<&'a crate::system_controls::TrayMenuEntry>,
)> {
    let Some(crate::system_controls::TrayMenuState::Ready(menu)) = &snapshot.tray_menu else {
        return None;
    };
    if Some(menu.request_id) != request {
        return None;
    }
    let mut parent = &menu.root;
    for id in path {
        parent = parent
            .children
            .iter()
            .find(|entry| entry.id == *id && entry.visible && entry.enabled && entry.submenu)?;
    }
    Some((
        menu.as_ref(),
        parent
            .children
            .iter()
            .filter(|entry| entry.visible)
            .collect(),
    ))
}

fn slider_fill(value: u8, min: u8) -> f64 {
    SLIDER_WIDTH * f64::from(value.min(100).saturating_sub(min)) / f64::from(100 - min)
}

#[derive(Default)]
pub struct SliderMotion {
    tracks: [Option<super::timeline::Animation>; 2],
}

impl SliderMotion {
    pub fn is_animating(&self) -> bool {
        self.tracks
            .iter()
            .flatten()
            .any(super::timeline::Animation::is_animating)
    }

    pub fn update(&mut self, view: &mut View, now: Instant, reduced: bool) {
        view.slider_pixels = [None; 2];
        for kind in [SliderKind::Brightness, SliderKind::Volume] {
            let index = kind.index();
            let (_, value, min, failed) = slider_value_for(view, kind);
            let Some(value) = value.filter(|_| view.panel.has_sliders()) else {
                self.tracks[index] = None;
                continue;
            };
            // Keep the percentage and hardware commands immediate. Only interpolate
            // the drawn track, and never let it trail a pointer drag.
            let direct = reduced
                || failed
                || view.controls.battery_saver == Some(true)
                || self.tracks[index].is_none()
                || view
                    .slider_preview
                    .is_some_and(|(dragged, _)| dragged == kind);
            let duration = if direct {
                Duration::ZERO
            } else {
                vantage::ui_motion::SLIDER
            };
            let track = self.tracks[index].get_or_insert_with(Default::default);
            track.retarget(
                slider_fill(value, min),
                now,
                duration,
                super::timeline::Ease::Out,
            );
            track.finish_frame(now);
            view.slider_pixels[index] = Some((track.value(now) * 2.0).round() as u16);
        }
    }
}

fn slider_value_for(view: &View, kind: SliderKind) -> (&'static str, Option<u8>, u8, bool) {
    let (title, current, minimum, failed) = match kind {
        SliderKind::Volume => (
            "Volume",
            view.controls.volume,
            0,
            view.controls.volume_error,
        ),
        SliderKind::Brightness => match view.controls.backlight {
            Some(value) => ("Brightness", Some(value), 5, view.controls.backlight_error),
            None => ("Desktop brightness", Some(view.brightness), 35, false),
        },
    };
    let value = view
        .slider_preview
        .filter(|(dragged, _)| *dragged == kind)
        .map(|(_, value)| value)
        .or(view.slider_pending[kind.index()])
        .or(current);
    (title, value, minimum, failed)
}

fn tile_content(view: &View, action: Action) -> (Icon, &'static str, &str, bool) {
    match action {
        Action::Launch(Tool::Network) => match view.status.network {
            "Wired connection" => (Icon::Wired, "Ethernet", "Connected", true),
            "Wi-Fi connected" => (Icon::Wifi, "Wi-Fi", "Connected", true),
            "Wi-Fi disconnected" if view.controls.wifi_enabled == Some(false) => {
                (Icon::WifiOff, "Wi-Fi", "Off", false)
            }
            "Wi-Fi disconnected" => (Icon::Wifi, "Wi-Fi", "Not connected", false),
            _ => (Icon::WifiOff, "Network", "Offline", false),
        },
        Action::Launch(Tool::Bluetooth) => match view.controls.bluetooth_powered {
            Some(true) => (Icon::Bluetooth, "Bluetooth", "On", true),
            Some(false) => (Icon::Bluetooth, "Bluetooth", "Off", false),
            None if view.status.bluetooth == "Manage devices" => {
                (Icon::Bluetooth, "Bluetooth", "Manage devices", false)
            }
            None => (Icon::Bluetooth, "Bluetooth", "No adapter", false),
        },
        Action::Launch(Tool::Sound) => (
            Icon::Headphones,
            "Sound",
            view.controls.output.as_deref().unwrap_or("Output settings"),
            false,
        ),
        Action::NotificationQuiet => (
            Icon::Moon,
            "Do Not Disturb",
            if !view.notifications {
                "Unavailable"
            } else if view.quiet {
                "On"
            } else {
                "Off"
            },
            view.notifications && view.quiet,
        ),
        Action::System(crate::system_controls::Action::BatterySaver) => (
            Icon::Leaf,
            "Battery saver",
            if view.controls.battery_saver_error {
                "Control failed"
            } else {
                match view.controls.battery_saver {
                    Some(true) => "On",
                    Some(false) => "Off",
                    None => "Unavailable",
                }
            },
            view.controls.battery_saver == Some(true),
        ),
        _ => unreachable!("unknown Quick settings tile"),
    }
}

fn paint_center(context: &Context, view: &View) -> Result<(), CairoError> {
    let colors = view.theme.colors();
    panel_header(context, view.theme, "Quick settings");
    if view.notifications {
        switch_button(
            context,
            view.theme,
            "Notifications",
            view.focused == Some(Action::Notifications),
            view.hovered == Some(Action::Notifications),
        )?;
        if view.unread {
            theme::ink(context, colors.accent, 1.0);
            theme::dot(
                context,
                SWITCH_RECT.0 + SWITCH_RECT.2 - 12.0,
                SWITCH_RECT.1 + SWITCH_RECT.3 / 2.0,
                3.5,
            )?;
        }
    }
    let layout = center_layout(&view.desktop_controls, view.native);
    for &(action, rect) in &layout {
        match action {
            Action::Slider(kind) => {
                let (title, value, minimum, failed) = slider_value_for(view, kind);
                slider_row(context, view, rect.1, title, value, minimum, failed)?;
            }
            Action::Launch(Tool::Settings) => {
                footer_button(context, view, action, rect, Icon::Gear)?
            }
            Action::Power => footer_button(context, view, action, rect, Icon::Power)?,
            Action::Controls => footer_button(context, view, action, rect, Icon::Sliders)?,
            _ => tile(context, view, action, rect, tile_content(view, action))?,
        }
    }
    let first_button = layout
        .iter()
        .filter(|(action, _)| slot(*action) == Slot::Footer)
        .map(|(_, rect)| rect.0)
        .fold(f64::from(PANEL_WIDTH) - INSET, f64::min);
    theme::ink(context, colors.text, 0.10);
    context.rectangle(INSET, FOOTER_Y - 10.0, INNER_WIDTH, 1.0);
    context.fill()?;
    let detail = view.status.battery.map(|(level, charging)| {
        if charging {
            format!("Battery {level}% · Charging")
        } else {
            format!("Battery {level}%")
        }
    });
    let detail = match (detail, view.status.usb_storage) {
        (Some(battery), true) => format!("{battery} · USB storage"),
        (Some(battery), false) => battery,
        (None, true) => "USB storage connected".into(),
        (None, false) => String::new(),
    };
    theme::font(context, 13.0, FontWeight::Normal);
    theme::ink(
        context,
        if view.error.is_some() {
            colors.warning
        } else {
            colors.muted
        },
        1.0,
    );
    context.move_to(INSET + 4.0, FOOTER_Y + FOOTER_BUTTON / 2.0 + 5.0);
    context.show_text(&theme::fit_text(
        context,
        view.error.unwrap_or(&detail),
        first_button - INSET - 16.0,
    )?)
}

fn paint_controls(context: &Context, view: &View) -> Result<(), CairoError> {
    use crate::system_controls::Action as Sys;
    let colors = view.theme.colors();
    panel_header(context, view.theme, "Audio and media");
    for (action, rect) in controls_layout() {
        match action {
            Action::Slider(kind) => {
                let (title, value, minimum, failed) = slider_value_for(view, kind);
                let failed =
                    failed && (kind != SliderKind::Brightness || view.controls.backlight.is_some());
                slider_row(context, view, rect.1, title, value, minimum, failed)?;
            }
            Action::System(Sys::Mute) => panel_row(
                context,
                view,
                rect.1,
                action,
                "Mute",
                match view.controls.muted {
                    Some(true) => "On",
                    Some(false) => "Off",
                    None => "Unavailable",
                },
            )?,
            Action::System(Sys::Previous | Sys::PlayPause | Sys::Next) => {
                media_button(context, view, action, rect)?
            }
            Action::Tray => panel_row(
                context,
                view,
                rect.1,
                action,
                "System tray",
                "Background apps",
            )?,
            _ => panel_row(context, view, rect.1, action, "Back", "Quick settings")?,
        }
    }
    theme::font(context, 13.0, FontWeight::Normal);
    theme::ink(context, colors.muted, 1.0);
    context.move_to(INSET + 4.0, MEDIA_ROW - 10.0);
    let player = view.controls.player.as_deref().map_or_else(
        || "No media playing".into(),
        |player| format!("Now playing · {player}"),
    );
    context.show_text(&theme::fit_text(context, &player, INNER_WIDTH - 8.0)?)
}

fn paint_panel(context: &Context, view: &View) -> Result<(), CairoError> {
    let colors = view.theme.colors();
    let (width, height) = view.panel.size();
    theme::frost_surface(
        context,
        (1.0, 1.0, f64::from(width - 2), f64::from(height - 2)),
        f64::from(PANEL_RADIUS),
        colors.base,
        colors.text,
        if view.solid { 1.0 } else { 0.26 },
    )?;
    if matches!(view.panel, Panel::Logout | Panel::Shutdown) {
        let shutdown = view.panel == Panel::Shutdown;
        panel_header(
            context,
            view.theme,
            if shutdown {
                "Shut down this computer?"
            } else {
                "Log out of Vantage?"
            },
        );
        theme::font(context, 14.0, FontWeight::Normal);
        theme::ink(context, colors.muted, 1.0);
        context.move_to(INSET + 4.0, 66.0);
        let detail = theme::fit_text(
            context,
            "Save your work before ending this session.",
            INNER_WIDTH - 8.0,
        )?;
        context.show_text(&detail)?;
        panel_row(
            context,
            view,
            CONFIRM_ROW,
            if shutdown {
                Action::Shutdown
            } else {
                Action::Logout
            },
            if shutdown { "Shut down" } else { "Log out" },
            if shutdown {
                "Power off"
            } else {
                "Return to sign-in"
            },
        )?;
        return panel_row(context, view, CANCEL_ROW, Action::Cancel, "Cancel", "");
    }
    if view.panel == Panel::Power {
        panel_header(context, view.theme, "Power");
        for (index, (action, label, detail)) in POWER_ROWS.into_iter().enumerate() {
            panel_row(
                context,
                view,
                FIRST_ROW + index as f64 * ROW_HEIGHT,
                action,
                label,
                detail,
            )?;
        }
        if let Some(error) = view.error {
            theme::font(context, 14.0, FontWeight::Normal);
            theme::ink(context, colors.warning, 1.0);
            context.move_to(
                INSET + 4.0,
                FIRST_ROW + POWER_ROWS.len() as f64 * ROW_HEIGHT + 16.0,
            );
            context.show_text(&theme::fit_text(context, error, INNER_WIDTH - 8.0)?)?;
        }
        return Ok(());
    }
    if view.panel == Panel::Controls {
        return paint_controls(context, view);
    }
    if view.panel == Panel::TrayMenu {
        use crate::system_controls::{TrayMenuToggle, TrayMenuToggleState};
        panel_header(context, view.theme, "Application menu");
        if let Some((menu, entries)) =
            tray_entries(&view.controls, view.tray_request, &view.tray_path)
        {
            let page = view
                .tray_page
                .min(entries.len().saturating_sub(1) / TRAY_PAGE_SIZE);
            for (index, entry) in entries
                .iter()
                .skip(page * TRAY_PAGE_SIZE)
                .take(TRAY_PAGE_SIZE)
                .enumerate()
            {
                let y = FIRST_ROW + index as f64 * ROW_HEIGHT;
                if entry.separator {
                    theme::ink(context, colors.muted, 0.4);
                    context.rectangle(
                        INSET + 12.0,
                        y + ROW_TARGET_HEIGHT / 2.0,
                        INNER_WIDTH - 24.0,
                        1.0,
                    );
                    context.fill()?;
                    continue;
                }
                let action =
                    Action::TrayEntry(menu.request_id, menu.generation, entry.id, entry.submenu);
                let detail = if !entry.enabled {
                    "Disabled"
                } else if entry.submenu {
                    "›"
                } else {
                    match entry.toggle {
                        Some(TrayMenuToggle::Checkmark(TrayMenuToggleState::On)) => "On",
                        Some(TrayMenuToggle::Radio(TrayMenuToggleState::On)) => "Selected",
                        Some(TrayMenuToggle::Checkmark(TrayMenuToggleState::Off)) => "Off",
                        Some(TrayMenuToggle::Radio(TrayMenuToggleState::Off)) => "",
                        Some(_) => "Mixed",
                        None => "",
                    }
                };
                panel_row(context, view, y, action, &entry.label, detail)?;
            }
            if page > 0 {
                panel_row(
                    context,
                    view,
                    FIRST_ROW + 7.0 * ROW_HEIGHT,
                    Action::TrayPage(-1),
                    "Previous page",
                    "",
                )?;
            }
            if (page + 1) * TRAY_PAGE_SIZE < entries.len() {
                panel_row(
                    context,
                    view,
                    FIRST_ROW + 8.0 * ROW_HEIGHT,
                    Action::TrayPage(1),
                    "Next page",
                    "",
                )?;
            }
        } else {
            theme::font(context, 14.0, FontWeight::Normal);
            theme::ink(context, colors.muted, 1.0);
            context.move_to(INSET + 4.0, FIRST_ROW + 24.0);
            context.show_text("Opening application menu…")?;
        }
        return panel_row(
            context,
            view,
            FIRST_ROW + 9.0 * ROW_HEIGHT,
            Action::TrayBack,
            "Back",
            if view.tray_path.is_empty() {
                "System tray"
            } else {
                "Parent menu"
            },
        );
    }
    if view.panel == Panel::Tray {
        panel_header(context, view.theme, "System tray");
        if view.controls.items.is_empty() {
            theme::font(context, 14.0, FontWeight::Normal);
            theme::ink(context, colors.muted, 1.0);
            context.move_to(INSET + 4.0, FIRST_ROW + 24.0);
            context.show_text(if view.controls.tray_available {
                "No background apps"
            } else {
                "Tray watcher unavailable"
            })?;
        }
        for (index, (id, title)) in view.controls.items.iter().take(8).enumerate() {
            let y = FIRST_ROW + index as f64 * ROW_HEIGHT;
            let icon = view
                .controls
                .icons
                .iter()
                .find(|(key, _)| key == id)
                .map(|(_, icon)| icon);
            panel_row(
                context,
                view,
                y,
                Action::TrayOpen(*id),
                title,
                if icon.is_some() { " " } else { "" },
            )?;
            if let Some(icon) = icon {
                use vte4::gtk::cairo::{Format, ImageSurface};
                let image = ImageSurface::create_for_data(
                    icon.pixels.clone(),
                    Format::ARgb32,
                    icon.width,
                    icon.height,
                    icon.width * 4,
                )?;
                let scale = 24.0 / f64::from(icon.width.max(icon.height));
                context.save()?;
                context.translate(
                    ROW_X + ROW_WIDTH - 16.0 - 12.0 - f64::from(icon.width) * scale / 2.0,
                    y + ROW_TARGET_HEIGHT / 2.0 - f64::from(icon.height) * scale / 2.0,
                );
                context.scale(scale, scale);
                context.set_source_surface(&image, 0.0, 0.0)?;
                context.paint()?;
                context.restore()?;
            }
        }
        return panel_row(
            context,
            view,
            FIRST_ROW + 8.0 * ROW_HEIGHT,
            Action::QuickBack,
            "Back",
            "Quick settings",
        );
    }
    paint_center(context, view)
}

pub fn switch_button(
    context: &Context,
    theme: crate::palette::Theme,
    label: &str,
    focused: bool,
    hovered: bool,
) -> Result<(), CairoError> {
    let colors = theme.colors();
    let rect = SWITCH_RECT;
    theme::frost_surface(
        context,
        rect,
        8.,
        if hovered {
            colors.selected
        } else {
            colors.surface
        },
        colors.text,
        0.92,
    )?;
    if focused {
        focus_ring(context, rect, 8., colors.accent)?;
    }
    theme::font(context, 13.0, FontWeight::Bold);
    theme::ink(context, colors.text, 1.0);
    centered(context, label, rect.0 + rect.2 / 2.0, rect.1 + 21.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action_at(
        hits: (Rectangle<i32, Physical>, Rectangle<i32, Physical>),
        point: Point<f64, Logical>,
        panel: Panel,
        native: bool,
    ) -> Option<Action> {
        super::action_at(hits, point, panel, native, &DesktopControls::default())
    }

    #[test]
    fn quick_panel_fits_720p_and_uses_the_drawn_row_and_slider_bounds() {
        let output: Size<i32, Physical> = (1280, 720).into();
        for scale in [1.0, 1.5, 2.0] {
            let bar = bounds(output, scale);
            let controls = panel_bounds(output, bar, Panel::Controls, scale);
            let tray = panel_bounds(output, bar, Panel::TrayMenu, scale);
            assert!(tray.loc.x >= 8);
            assert!(tray.loc.y + tray.size.h <= output.h - 8);

            let point = |x: f64, y: f64| {
                let (w, h) = Panel::Controls.size();
                (
                    f64::from(controls.loc.x) + x * f64::from(controls.size.w) / f64::from(w),
                    f64::from(controls.loc.y) + y * f64::from(controls.size.h) / f64::from(h),
                )
                    .into()
            };
            let hits = (bar, controls);
            assert_eq!(
                action_at(
                    hits,
                    point(SLIDER_X, HEADER_HEIGHT + SLIDER_HEIGHT - 1.0),
                    Panel::Controls,
                    true,
                ),
                Some(Action::Slider(SliderKind::Brightness))
            );
            assert_eq!(
                action_at(
                    hits,
                    point(SLIDER_X, HEADER_HEIGHT + SLIDER_HEIGHT + 1.0),
                    Panel::Controls,
                    true,
                ),
                None
            );
            assert_eq!(
                action_at(
                    hits,
                    point(f64::from(PANEL_WIDTH) / 2.0, MEDIA_ROW + 20.0),
                    Panel::Controls,
                    true,
                ),
                Some(Action::System(crate::system_controls::Action::PlayPause))
            );
            assert_eq!(
                slider_value(
                    controls,
                    point(SLIDER_X, FIRST_ROW + 29.0),
                    SliderKind::Brightness,
                    true,
                ),
                5
            );
            assert_eq!(
                slider_value(
                    controls,
                    point(SLIDER_X + SLIDER_WIDTH, FIRST_ROW + 29.0),
                    SliderKind::Brightness,
                    true,
                ),
                100
            );
        }
    }

    fn panel_view() -> View {
        View {
            desktop_controls: DesktopControls::default(),
            theme: Default::default(),
            status: Status {
                local_minutes: Some(780),
                clock: "12:30".into(),
                date: "Sun, Nov 29".into(),
                show_date: true,
                battery_position: Default::default(),
                network: "Disconnected",
                bluetooth: "No adapter detected",
                usb_storage: false,
                battery: None,
            },
            controls: Default::default(),
            brightness: 80,
            slider_preview: None,
            slider_pending: [None; 2],
            slider_pixels: [None; 2],
            tray_request: None,
            tray_path: Vec::new(),
            tray_page: 0,
            panel: Panel::Settings,
            workspace: 0,
            occupied: [false; WORKSPACE_COUNT],
            hovered: None,
            focused: None,
            overview: false,
            native: true,
            notifications: true,
            unread: false,
            quiet: false,
            error: None,
            solid: false,
            full: true,
        }
    }

    #[test]
    fn slider_reversals_keep_the_visible_position_and_stop_at_rest() {
        let mut view = panel_view();
        let mut motion = SliderMotion::default();
        let start = Instant::now();
        let duration = vantage::ui_motion::SLIDER;
        motion.update(&mut view, start, false);
        let initial = view.slider_pixels[0].unwrap();
        assert!(!motion.is_animating());
        view.slider_pending[0] = Some(100);
        motion.update(&mut view, start, false);
        let mid = start + duration / 2;
        motion.update(&mut view, mid, false);
        let fill = view.slider_pixels[0].unwrap();
        assert!(fill > initial && f64::from(fill) < SLIDER_WIDTH * 2.0);
        view.slider_pending[0] = Some(35);
        motion.update(&mut view, mid, false);
        assert_eq!(view.slider_pixels[0], Some(fill));
        motion.update(&mut view, mid + duration, false);
        assert_eq!(view.slider_pixels[0], Some(0));
        assert!(!motion.is_animating());
    }

    #[test]
    fn sliders_snap_on_drag_saver_reduced_motion_and_reopen() {
        let mut view = panel_view();
        let mut motion = SliderMotion::default();
        let now = Instant::now();
        view.controls.volume = Some(0);
        motion.update(&mut view, now, false);
        view.controls.volume = Some(100);
        motion.update(&mut view, now, false);
        assert!(motion.is_animating());
        view.slider_preview = Some((SliderKind::Volume, 50));
        motion.update(&mut view, now, false);
        assert_eq!(view.slider_pixels[1], Some(SLIDER_WIDTH as u16));
        assert!(!motion.is_animating());
        view.slider_preview = None;
        view.controls.battery_saver = Some(true);
        motion.update(&mut view, now, false);
        assert_eq!(view.slider_pixels[1], Some((SLIDER_WIDTH * 2.0) as u16));
        view.controls.battery_saver = Some(false);
        view.controls.volume = Some(0);
        motion.update(&mut view, now, true);
        assert_eq!(view.slider_pixels[1], Some(0));
        view.controls.volume = Some(50);
        motion.update(&mut view, now, false);
        view.panel = Panel::Closed;
        motion.update(&mut view, now, false);
        assert!(!motion.is_animating());
        view.panel = Panel::Settings;
        motion.update(&mut view, now, false);
        assert_eq!(view.slider_pixels[1], Some(SLIDER_WIDTH as u16));
        assert!(!motion.is_animating());
    }

    #[test]
    fn quick_panel_changes_only_invalidate_the_bar_when_visible_state_changes() {
        let size = bounds((1920, 1080).into(), 1.0).size;
        let mut view = panel_view();
        let original = BarView::new(size, &view);
        view.panel = Panel::Controls;
        view.slider_preview = Some((SliderKind::Volume, 35));
        view.controls.volume = Some(35);
        view.hovered = Some(Action::Slider(SliderKind::Volume));
        assert!(BarView::new(size, &view) == original);

        view.status.battery = Some((51, false));
        let battery = BarView::new(size, &view);
        assert!(battery != original);
        view.status.battery = Some((51, true));
        assert!(BarView::new(size, &view) != battery);
        view.status.battery_position = crate::preferences::BatteryPosition::Hidden;
        assert!(BarView::new(size, &view) == original);
        view.occupied[1] = true;
        assert!(BarView::new(size, &view) != original);
        view.occupied[1] = false;
        view.panel = Panel::Notifications;
        assert!(BarView::new(size, &view) != original);
        view.panel = Panel::Settings;
        view.status.clock = "12:31".into();
        assert!(BarView::new(size, &view) != original);
    }

    #[test]
    fn power_panel_and_shutdown_confirmation_use_visible_rows() {
        let bar = bounds((1280, 720).into(), 1.0);
        let at = |panel: Panel, y: f64, native: bool| {
            let popup = panel_bounds((1280, 720).into(), bar, panel, 1.0);
            let point = (
                f64::from(popup.loc.x) + 30.0 * f64::from(popup.size.w) / f64::from(PANEL_WIDTH),
                f64::from(popup.loc.y) + y * f64::from(popup.size.h) / f64::from(panel.size().1),
            )
                .into();
            action_at((bar, popup), point, panel, native)
        };
        let row = |index: f64| FIRST_ROW + index * ROW_HEIGHT + ROW_TARGET_HEIGHT / 2.0;
        assert_eq!(at(Panel::Power, row(0.0), true), Some(Action::Lock));
        assert_eq!(at(Panel::Power, row(1.0), true), Some(Action::Logout));
        assert_eq!(at(Panel::Power, row(2.0), true), Some(Action::Shutdown));
        assert_eq!(at(Panel::Power, row(3.0), true), Some(Action::Cancel));
        assert_eq!(at(Panel::Power, row(4.0), true), None);
        assert_eq!(
            at(Panel::Power, FIRST_ROW + ROW_TARGET_HEIGHT + 2.0, true),
            None
        );
        assert_eq!(
            at(Panel::Shutdown, CONFIRM_ROW + 20.0, true),
            Some(Action::Shutdown)
        );
        assert_eq!(
            at(Panel::Shutdown, CANCEL_ROW + 20.0, true),
            Some(Action::Cancel)
        );
        assert_eq!(at(Panel::Power, row(0.0), false), None);
    }

    #[test]
    fn control_center_tiles_fit_without_overlap_and_follow_layout_order() {
        let layout = DesktopControls::default();
        let placed = center_layout(&layout, true);
        assert_eq!(placed.len(), 10);
        assert_eq!(
            placed.iter().map(|(action, _)| *action).collect::<Vec<_>>(),
            control_order(&layout, true).collect::<Vec<_>>()
        );
        for (index, &(_, (x, y, w, h))) in placed.iter().enumerate() {
            assert!(x >= INSET && x + w <= f64::from(PANEL_WIDTH) - INSET + 0.01);
            assert!(y >= HEADER_HEIGHT && y + h <= f64::from(CENTER_HEIGHT) - INSET + 0.01);
            for &(_, other) in &placed[index + 1..] {
                let overlap = x < other.0 + other.2
                    && other.0 < x + w
                    && y < other.1 + other.3
                    && other.1 < y + h;
                assert!(!overlap, "Quick settings targets overlap");
            }
        }
        let tiles: Vec<_> = placed
            .iter()
            .filter(|(action, _)| slot(*action) == Slot::Tile)
            .collect();
        assert_eq!(tiles.len(), 5);
        assert_eq!(tiles[4].1.2, INNER_WIDTH);
        assert!(tiles[4].1.1 + tiles[4].1.3 < FOOTER_Y - 10.0);
        assert_eq!(tiles[0].1.2, TILE_WIDTH);
        assert!(
            placed
                .iter()
                .filter(|(action, _)| slot(*action) == Slot::Footer)
                .all(|(_, rect)| rect.1 == FOOTER_Y)
        );

        let desktop = center_layout(&layout, false);
        assert!(
            desktop
                .iter()
                .all(|(action, _)| !matches!(action, Action::Slider(_) | Action::Power))
        );
    }

    #[test]
    fn workspace_marker_stretches_and_hides_on_compact_bars() {
        let bar = Rectangle::from_size((1000, 48).into());
        let first = workspace_marker(bar, 0.0).unwrap();
        let middle = workspace_marker(bar, 0.5).unwrap();
        let second = workspace_marker(bar, 1.0).unwrap();
        assert!(middle.size.w > first.size.w);
        assert_eq!(second.loc.x - first.loc.x, WORKSPACE_STEP as i32);
        assert!(workspace_marker(Rectangle::from_size((320, 42).into()), 0.0).is_none());
    }

    #[test]
    fn taskbar_uses_bottom_edge_and_respects_tray_density() {
        let bar = bounds((1280, 800).into(), 1.25);
        let hits = (bar, bar);
        let hit = |x: f64, y: f64, compact_tray| {
            super::action_at(
                hits,
                (x, y).into(),
                Panel::Closed,
                true,
                &DesktopControls {
                    compact_tray,
                    ..Default::default()
                },
            )
        };
        assert_eq!(hit(1279., 799., false), Some(Action::ShowDesktop));
        assert_eq!(hit(1279., 1., false), None);
        assert_eq!(hit(1200., 760., false), Some(Action::Notifications));
        assert_eq!(hit(910., 760., false), Some(Action::Toggle));
        assert_eq!(hit(910., 760., true), Some(Action::Notifications));
    }

    #[test]
    fn taskbar_workspaces_and_quick_settings_use_visible_bounds() {
        let output = (1280, 720).into();
        let normal_bar = bounds((1280, 720).into(), 1.0);
        let normal_popup = panel_bounds(output, normal_bar, Panel::Settings, 1.0);
        assert_eq!(normal_popup.size, (PANEL_WIDTH, CENTER_HEIGHT).into());
        let bar = bounds((1280, 720).into(), 1.5);
        let popup = panel_bounds(output, bar, Panel::Settings, 1.5);
        assert_eq!(popup.loc.y + popup.size.h, bar.loc.y - 8);
        let hits = (bar, popup);
        assert_eq!(bounds((1920, 1080).into(), 1.0).size.h, 48);
        assert_eq!(bounds((1920, 1080).into(), 1.25).size.h, 60);
        assert_eq!(bar.size.h, 72);
        let point = |x: f64, y: f64| {
            (
                f64::from(popup.loc.x) + x * f64::from(popup.size.w) / f64::from(PANEL_WIDTH),
                f64::from(popup.loc.y)
                    + y * f64::from(popup.size.h) / f64::from(Panel::Settings.size().1),
            )
                .into()
        };
        let center = |target: Action| {
            let (_, (x, y, w, h)) = center_layout(&DesktopControls::default(), true)
                .into_iter()
                .find(|&(action, _)| action == target)
                .expect("default Quick settings target");
            point(x + w / 2.0, y + h / 2.0)
        };
        let (_, volume) = center_layout(&DesktopControls::default(), true)
            .into_iter()
            .find(|(action, _)| *action == Action::Slider(SliderKind::Volume))
            .unwrap();
        assert_eq!(
            action_at(
                hits,
                point(SLIDER_X + 9., volume.1 + 22.),
                Panel::Settings,
                true
            ),
            Some(Action::System(crate::system_controls::Action::Mute))
        );
        assert_eq!(
            action_at(
                hits,
                point(SLIDER_X + 9., volume.1 + 44.),
                Panel::Settings,
                true
            ),
            Some(Action::Slider(SliderKind::Volume))
        );
        let network = center(Action::Launch(Tool::Network));
        let power = center(Action::Power);
        assert_eq!(
            action_at(
                hits,
                point(SWITCH_RECT.0 + 10.0, SWITCH_RECT.1 + 10.0),
                Panel::Settings,
                true
            ),
            Some(Action::Notifications)
        );
        let workspace = (
            (WORKSPACE_X + WORKSPACE_STEP + WORKSPACE_WIDTH / 2.0) * f64::from(bar.size.h)
                / BAR_HEIGHT,
            f64::from(bar.loc.y) + f64::from(bar.size.h) / 2.0,
        )
            .into();
        assert_eq!(
            action_at(hits, workspace, Panel::Closed, true),
            Some(Action::Workspace(1))
        );
        assert_eq!(action_at(hits, network, Panel::Closed, true), None);
        assert_eq!(
            action_at(hits, network, Panel::Settings, true),
            Some(Action::Launch(Tool::Network))
        );
        assert_eq!(action_at(hits, power, Panel::Settings, false), None);
        assert_eq!(
            action_at(hits, power, Panel::Settings, true),
            Some(Action::Power)
        );
    }

    #[test]
    fn panel_swipes_reverse_and_a_cancelled_swipe_keeps_its_panel() {
        let now = Instant::now();
        let mut swipe = Swipe::new(0.0, 342, now);
        let halfway = now + Duration::from_millis(100);
        swipe.update(-90.0, 0.0, halfway);
        let forward = swipe.mix();
        let end = halfway + Duration::from_millis(100);
        swipe.update(70.0, 0.0, end);
        assert!(swipe.mix() < forward);
        assert!(swipe.end(Panel::Settings, false, end).0 == Panel::Settings);

        let mut swipe = Swipe::new(0.0, 342, now);
        swipe.update(-80.0, 0.0, halfway);
        assert!(swipe.end(Panel::Settings, true, halfway).0 == Panel::Settings);
    }
}
