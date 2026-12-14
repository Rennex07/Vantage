use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    fs::DirEntry,
    process::Command,
    rc::Rc,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};
use vte4::gtk::{
    gio,
    glib::{self, variant::ToVariant},
};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";
const MAX_MENU_BYTES: usize = 256 * 1024;
const MAX_MENU_DEPTH: usize = 8;
const MAX_MENU_NODES: usize = 256;
const MAX_MENU_PROPERTIES: usize = 64;
const MAX_MENU_LABEL_CHARS: usize = 128;
const MENU_UPDATE_INTERVAL: Duration = Duration::from_millis(100);
const MENU_PROPERTIES: &[&str] = &[
    "label",
    "type",
    "visible",
    "enabled",
    "children-display",
    "toggle-type",
    "toggle-state",
    "icon-name",
];
const MPRIS_PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const SCHEMA: &str = r#"<node><interface name="org.kde.StatusNotifierWatcher">
<method name="RegisterStatusNotifierItem"><arg type="s" direction="in"/></method>
<method name="RegisterStatusNotifierHost"><arg type="s" direction="in"/></method>
<property name="RegisteredStatusNotifierItems" type="as" access="read"/>
<property name="IsStatusNotifierHostRegistered" type="b" access="read"/>
<property name="ProtocolVersion" type="i" access="read"/>
<signal name="StatusNotifierItemRegistered"><arg type="s"/></signal>
<signal name="StatusNotifierItemUnregistered"><arg type="s"/></signal>
<signal name="StatusNotifierHostRegistered"/>
</interface></node>"#;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Snapshot {
    pub tray_available: bool,
    pub items: Vec<(u64, String)>,
    pub volume: Option<u8>,
    pub volume_error: bool,
    pub output: Option<String>,
    pub wifi_enabled: Option<bool>,
    pub bluetooth_powered: Option<bool>,
    pub battery_saver: Option<bool>,
    pub battery_saver_error: bool,
    pub backlight: Option<u8>,
    pub backlight_error: bool,
    pub icons: Vec<(u64, TrayIcon)>,
    pub tray_menu: Option<TrayMenuState>,
    pub muted: Option<bool>,
    pub player: Option<String>,
    pub playing: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrayIcon {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TrayMenuState {
    Ready(Arc<TrayMenu>),
    /// The request completed without a native menu. The worker handled any SNI fallback.
    Unavailable {
        request_id: u64,
    },
}

impl TrayMenuState {
    pub fn request_id(&self) -> u64 {
        match self {
            Self::Ready(menu) => menu.request_id,
            Self::Unavailable { request_id } => *request_id,
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct TrayMenu {
    pub item_id: u64,
    pub request_id: u64,
    pub revision: u32,
    /// Changes whenever the worker publishes a different layout or set of properties.
    pub generation: u64,
    pub root: TrayMenuEntry,
}

#[derive(Debug, Eq, PartialEq)]
pub struct TrayMenuEntry {
    pub id: i32,
    pub label: String,
    pub visible: bool,
    pub enabled: bool,
    pub separator: bool,
    pub submenu: bool,
    pub toggle: Option<TrayMenuToggle>,
    pub icon_name: Option<String>,
    pub children: Vec<TrayMenuEntry>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrayMenuToggle {
    Checkmark(TrayMenuToggleState),
    Radio(TrayMenuToggleState),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrayMenuToggleState {
    Off,
    On,
    Indeterminate,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrayMenuTrigger {
    Primary,
    Context,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrayMenuEvent {
    OpenSubmenu,
    Activate,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrayMenuAction {
    Open {
        item_id: u64,
        /// A fresh identifier assigned by the caller for each open request.
        request_id: u64,
        trigger: TrayMenuTrigger,
        x: i32,
        y: i32,
        timestamp: u32,
    },
    Entry {
        request_id: u64,
        generation: u64,
        entry_id: i32,
        event: TrayMenuEvent,
        timestamp: u32,
    },
    Close {
        request_id: u64,
        timestamp: u32,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Volume(i8),
    SetVolume(u8),
    Mute,
    MicMute,
    Previous,
    PlayPause,
    Pause,
    Stop,
    Next,
    TrayMenu(TrayMenuAction),
    Backlight(i8),
    SetBacklight(u8),
    BatterySaver,
    KeyboardBacklight(KeyboardBacklight),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyboardBacklight {
    Down,
    Up,
    Cycle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feedback {
    Volume(Option<u8>, bool),
    Microphone(Option<bool>),
    Brightness(Option<u8>),
    Keyboard(Option<u8>),
}

type FeedbackSender = smithay::reexports::calloop::channel::Sender<Feedback>;

pub struct Controls {
    sender: SyncSender<Action>,
    snapshot: Arc<Mutex<Snapshot>>,
}

impl Controls {
    pub fn start(feedback: FeedbackSender) -> Self {
        let (sender, receiver) = mpsc::sync_channel(16);
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let shared = snapshot.clone();
        thread::spawn(move || {
            if let Err(error) = run(receiver, shared, feedback) {
                eprintln!("System controls unavailable: {error}");
            }
        });
        Self { sender, snapshot }
    }
    pub fn snapshot(&self) -> Option<Snapshot> {
        self.snapshot.try_lock().ok().map(|state| state.clone())
    }
    pub fn send(&self, action: Action) -> bool {
        self.sender.try_send(action).is_ok()
    }
}

#[derive(Clone)]
struct Item {
    id: u64,
    owner: String,
    path: String,
    advertised: String,
}

fn call(
    bus: &gio::DBusConnection,
    name: &str,
    path: &str,
    interface: &str,
    method: &str,
    args: Option<&glib::Variant>,
) -> Option<glib::Variant> {
    bus.call_sync(
        Some(name),
        path,
        interface,
        method,
        args,
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        350,
        gio::Cancellable::NONE,
    )
    .ok()
}
fn dbus(
    bus: &gio::DBusConnection,
    method: &str,
    args: Option<&glib::Variant>,
) -> Option<glib::Variant> {
    call(
        bus,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        method,
        args,
    )
}
fn property(
    bus: &gio::DBusConnection,
    name: &str,
    path: &str,
    interface: &str,
    key: &str,
) -> Option<String> {
    property_value(bus, name, path, interface, key)?.get::<String>()
}

fn property_value(
    bus: &gio::DBusConnection,
    name: &str,
    path: &str,
    interface: &str,
    key: &str,
) -> Option<glib::Variant> {
    let reply = call(
        bus,
        name,
        path,
        "org.freedesktop.DBus.Properties",
        "Get",
        Some(&(interface, key).to_variant()),
    )?;
    let (value,) = reply.get::<(glib::Variant,)>()?;
    Some(value)
}

fn display_char(c: char) -> bool {
    !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn clean(text: &str) -> String {
    text.chars().filter(|&c| display_char(c)).take(36).collect()
}
fn pixmap(width: i32, height: i32, bytes: &[u8]) -> Option<TrayIcon> {
    if !(1..=128).contains(&width)
        || !(1..=128).contains(&height)
        || bytes.len() != width as usize * height as usize * 4
    {
        return None;
    }
    let mut pixels = Vec::with_capacity(bytes.len());
    for p in bytes.as_chunks::<4>().0 {
        let a = u32::from(p[0]);
        let premul = |value: u8| (u32::from(value) * a + 127) / 255;
        let word = (a << 24) | (premul(p[1]) << 16) | (premul(p[2]) << 8) | premul(p[3]);
        pixels.extend_from_slice(&word.to_ne_bytes());
    }
    Some(TrayIcon {
        width,
        height,
        pixels,
    })
}

fn item_icon(bus: &gio::DBusConnection, item: &Item) -> Option<TrayIcon> {
    let reply = call(
        bus,
        &item.owner,
        &item.path,
        "org.freedesktop.DBus.Properties",
        "Get",
        Some(&(ITEM, "IconPixmap").to_variant()),
    )?;
    if reply.size() > 512 * 1024 {
        return None;
    }
    let (value,) = reply.get::<(glib::Variant,)>()?;
    let images = value.get::<Vec<(i32, i32, Vec<u8>)>>()?;
    images
        .iter()
        .filter(|(w, h, _)| (1..=128).contains(w) && (1..=128).contains(h))
        .min_by_key(|(w, h, _)| (w.max(h) - 32).abs())
        .and_then(|(w, h, data)| pixmap(*w, *h, data))
}

fn item_menu_only(bus: &gio::DBusConnection, item: &Item) -> bool {
    property_value(bus, &item.owner, &item.path, ITEM, "ItemIsMenu")
        .and_then(|value| value.get::<bool>())
        .unwrap_or(false)
}

fn item_action(bus: &gio::DBusConnection, item: &Item, method: &str, x: i32, y: i32) {
    let _ = call(
        bus,
        &item.owner,
        &item.path,
        ITEM,
        method,
        Some(&(x, y).to_variant()),
    );
}

fn menu_path(value: &glib::Variant) -> Option<String> {
    if value.type_().as_str() != "o" {
        return None;
    }
    let path = value.str()?;
    (path != "/NO_DBUSMENU" && valid_path(path)).then(|| path.to_owned())
}

fn menu_label(text: &str) -> String {
    let mut chars = text.chars().peekable();
    let mut label = String::new();
    let mut count = 0;
    while let Some(c) = chars.next() {
        if display_char(c) && (c != '_' || chars.next_if_eq(&'_').is_some()) {
            label.push(c);
            count += 1;
            if count == MAX_MENU_LABEL_CHARS {
                break;
            }
        }
    }
    label
}

fn parse_menu_layout(reply: &glib::Variant) -> Option<(u32, TrayMenuEntry)> {
    if reply.type_().as_str() != "(u(ia{sv}av))" || reply.size() > MAX_MENU_BYTES {
        return None;
    }
    let revision = reply.child_value(0).get::<u32>()?;
    let root = parse_menu_entry(&reply.child_value(1), 0, &mut HashSet::new())?;
    (root.id == 0).then_some((revision, root))
}

fn parse_menu_entry(
    value: &glib::Variant,
    depth: usize,
    ids: &mut HashSet<i32>,
) -> Option<TrayMenuEntry> {
    if depth > MAX_MENU_DEPTH
        || ids.len() >= MAX_MENU_NODES
        || value.type_().as_str() != "(ia{sv}av)"
    {
        return None;
    }
    let id = value.child_value(0).get::<i32>()?;
    if !ids.insert(id) {
        return None;
    }
    let properties = value.child_value(1);
    let children = value.child_value(2);
    let child_count = children.n_children();
    if properties.n_children() > MAX_MENU_PROPERTIES || child_count > MAX_MENU_NODES - ids.len() {
        return None;
    }
    let mut entry = TrayMenuEntry {
        id,
        label: String::new(),
        visible: true,
        enabled: true,
        separator: false,
        submenu: child_count != 0,
        toggle: None,
        icon_name: None,
        children: Vec::with_capacity(child_count),
    };
    let mut toggle_type: Option<fn(TrayMenuToggleState) -> TrayMenuToggle> = None;
    let mut toggle_state = TrayMenuToggleState::Indeterminate;
    for property in properties.iter() {
        let key = property.child_value(0);
        let value = property.child_value(1).as_variant()?;
        let text = || value.is::<String>().then(|| value.str()).flatten();
        match key.str()? {
            "label" => entry.label = menu_label(text()?),
            "visible" => entry.visible = value.get::<bool>()?,
            "enabled" => entry.enabled = value.get::<bool>()?,
            "type" => entry.separator = text()? == "separator",
            "children-display" => entry.submenu |= text()? == "submenu",
            "toggle-type" => {
                toggle_type = match text()? {
                    "checkmark" => Some(TrayMenuToggle::Checkmark),
                    "radio" => Some(TrayMenuToggle::Radio),
                    _ => None,
                };
            }
            "toggle-state" => {
                toggle_state = match value.get::<i32>()? {
                    0 => TrayMenuToggleState::Off,
                    1 => TrayMenuToggleState::On,
                    _ => TrayMenuToggleState::Indeterminate,
                };
            }
            "icon-name" => {
                let name = text()?;
                entry.icon_name = (!name.is_empty()
                    && name.len() <= 128
                    && !name.starts_with('.')
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')))
                .then(|| name.to_owned());
            }
            _ => {}
        }
    }
    entry.toggle = toggle_type.map(|kind| kind(toggle_state));
    for child in children.iter() {
        entry
            .children
            .push(parse_menu_entry(&child.as_variant()?, depth + 1, ids)?);
    }
    Some(entry)
}

impl TrayMenuEntry {
    fn interactive_entry(&self, id: i32) -> Option<&Self> {
        if !self.enabled || !self.visible || self.separator {
            return None;
        }
        if self.id == id {
            return Some(self);
        }
        self.children
            .iter()
            .find_map(|child| child.interactive_entry(id))
    }
}

struct ActiveTrayMenu {
    item: Item,
    path: String,
    menu: Arc<TrayMenu>,
    dirty: Rc<Cell<bool>>,
    next_update: Instant,
    _subscription: gio::SignalSubscription,
}

impl ActiveTrayMenu {
    fn open(
        bus: &gio::DBusConnection,
        item: &Item,
        request_id: u64,
        timestamp: u32,
    ) -> Option<Self> {
        let path = menu_path(&property_value(bus, &item.owner, &item.path, ITEM, "Menu")?)?;
        let dirty = Rc::new(Cell::new(false));
        let changed = dirty.clone();
        let subscription = bus.subscribe_to_signal(
            Some(&item.owner),
            Some(MENU),
            None,
            Some(&path),
            None,
            gio::DBusSignalFlags::NONE,
            move |signal| {
                if matches!(
                    signal.signal_name,
                    "LayoutUpdated" | "ItemsPropertiesUpdated"
                ) {
                    changed.set(true);
                }
            },
        );
        menu_about_to_show(bus, item, &path, 0);
        let (revision, root) = menu_layout(bus, item, &path)?;
        let active = Self {
            item: item.clone(),
            path,
            menu: Arc::new(TrayMenu {
                item_id: item.id,
                request_id,
                revision,
                generation: 0,
                root,
            }),
            dirty,
            next_update: Instant::now() + MENU_UPDATE_INTERVAL,
            _subscription: subscription,
        };
        active.event(bus, 0, "opened", timestamp);
        Some(active)
    }

    fn refresh(&mut self, bus: &gio::DBusConnection) -> Option<()> {
        self.dirty.set(false);
        let (revision, root) = menu_layout(bus, &self.item, &self.path)?;
        self.next_update = Instant::now() + MENU_UPDATE_INTERVAL;
        if revision != self.menu.revision || root != self.menu.root {
            self.menu = Arc::new(TrayMenu {
                item_id: self.menu.item_id,
                request_id: self.menu.request_id,
                revision,
                generation: self.menu.generation.wrapping_add(1),
                root,
            });
        }
        Some(())
    }

    fn event(&self, bus: &gio::DBusConnection, id: i32, name: &str, timestamp: u32) {
        let data = 0i32.to_variant();
        let _ = call(
            bus,
            &self.item.owner,
            &self.path,
            MENU,
            "Event",
            Some(&(id, name, data, timestamp).to_variant()),
        );
    }
}

fn menu_about_to_show(bus: &gio::DBusConnection, item: &Item, path: &str, id: i32) {
    // Some exporters provide GetLayout without AboutToShow.
    let _ = call(
        bus,
        &item.owner,
        path,
        MENU,
        "AboutToShow",
        Some(&(id,).to_variant()),
    );
}

fn menu_layout(bus: &gio::DBusConnection, item: &Item, path: &str) -> Option<(u32, TrayMenuEntry)> {
    let reply = call(
        bus,
        &item.owner,
        path,
        MENU,
        "GetLayout",
        Some(&(0i32, MAX_MENU_DEPTH as i32, MENU_PROPERTIES).to_variant()),
    )?;
    parse_menu_layout(&reply)
}

fn refresh_tray_menu(
    bus: &gio::DBusConnection,
    active: &mut Option<ActiveTrayMenu>,
    state: &mut Option<TrayMenuState>,
) {
    if let Some(menu) = active {
        if menu.refresh(bus).is_some() {
            *state = Some(TrayMenuState::Ready(menu.menu.clone()));
        } else {
            *state = Some(TrayMenuState::Unavailable {
                request_id: menu.menu.request_id,
            });
            *active = None;
        }
    }
}

fn tray_menu_action(
    bus: &gio::DBusConnection,
    items: &[Item],
    active: &mut Option<ActiveTrayMenu>,
    state: &mut Option<TrayMenuState>,
    action: TrayMenuAction,
) {
    match action {
        TrayMenuAction::Open {
            item_id,
            request_id,
            trigger,
            x,
            y,
            timestamp,
        } => {
            if let Some(previous) = active.take() {
                previous.event(bus, 0, "closed", timestamp);
            }
            *state = Some(TrayMenuState::Unavailable { request_id });
            let Some(item) = items.iter().find(|item| item.id == item_id) else {
                return;
            };
            if trigger == TrayMenuTrigger::Primary && !item_menu_only(bus, item) {
                item_action(bus, item, "Activate", x, y);
                return;
            }
            if let Some(menu) = ActiveTrayMenu::open(bus, item, request_id, timestamp) {
                *state = Some(TrayMenuState::Ready(menu.menu.clone()));
                *active = Some(menu);
            } else {
                item_action(bus, item, "ContextMenu", x, y);
            }
        }
        TrayMenuAction::Entry {
            request_id,
            generation,
            entry_id,
            event,
            timestamp,
        } => {
            if active
                .as_ref()
                .is_some_and(|menu| menu.menu.request_id == request_id && menu.dirty.get())
            {
                refresh_tray_menu(bus, active, state);
            }
            let Some(menu) = active.as_ref().filter(|menu| {
                menu.menu.request_id == request_id && menu.menu.generation == generation
            }) else {
                return;
            };
            let Some(entry) = menu
                .menu
                .root
                .interactive_entry(entry_id)
                .filter(|entry| entry.id != 0)
            else {
                return;
            };
            match event {
                TrayMenuEvent::OpenSubmenu if entry.submenu => {
                    menu_about_to_show(bus, &menu.item, &menu.path, entry_id);
                    refresh_tray_menu(bus, active, state);
                }
                TrayMenuEvent::Activate if !entry.submenu => {
                    menu.event(bus, entry_id, "clicked", timestamp);
                    menu.event(bus, 0, "closed", timestamp);
                    *active = None;
                    *state = None;
                }
                _ => {}
            }
        }
        TrayMenuAction::Close {
            request_id,
            timestamp,
        } => {
            if state
                .as_ref()
                .is_some_and(|state| state.request_id() == request_id)
            {
                if let Some(menu) = active.take() {
                    menu.event(bus, 0, "closed", timestamp);
                }
                *state = None;
            }
        }
    }
}

struct Backlight {
    name: String,
    current: u32,
    max: u32,
}

impl Backlight {
    fn read(entry: &DirEntry) -> Option<Self> {
        let path = entry.path();
        let read = |key: &str| {
            std::fs::read_to_string(path.join(key))
                .ok()?
                .trim()
                .parse::<u32>()
                .ok()
        };
        let max = read("max_brightness").filter(|&n| n > 0)?;
        let current = read("brightness")?;
        Some(Self {
            name: entry.file_name().into_string().ok()?,
            current: current.min(max),
            max,
        })
    }
}

fn backlight() -> Option<Backlight> {
    std::fs::read_dir("/sys/class/backlight")
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let device = Backlight::read(&entry)?;
            let raw = std::fs::read_to_string(entry.path().join("type"))
                .is_ok_and(|value| value.trim() == "raw");
            Some((!raw, device))
        })
        .min_by(|(a_type, a), (b_type, b)| (a_type, &a.name).cmp(&(b_type, &b.name)))
        .map(|(_, device)| device)
}

/// The current hardware backlight level, if Linux exposes one.
pub fn backlight_level() -> Option<u8> {
    backlight().map(|device| backlight_percent(&device))
}

/// Sets the hardware backlight through logind. Blocks; call it off the UI thread.
pub fn set_backlight_level(value: u8) -> bool {
    set_backlight_percent(value)
}

/// Whether power-profiles-daemon is in its power-saver profile.
pub fn battery_saver() -> Option<bool> {
    power_saver()
}

/// Switches between the power-saver and balanced profiles. Blocks briefly.
pub fn set_battery_saver(enabled: bool) -> bool {
    let profile = if enabled { "power-saver" } else { "balanced" };
    control_command("powerprofilesctl", &["set", profile]).is_some()
}

fn backlight_percent(device: &Backlight) -> u8 {
    (u64::from(device.current) * 100 / u64::from(device.max)) as u8
}

fn brightness_target(current: u32, max: u32, delta: i8) -> u32 {
    let step = (i64::from(max) * i64::from(delta) / 100).abs().max(1);
    let signed = if delta < 0 { -step } else { step };
    (i64::from(current) + signed).clamp((i64::from(max) / 20).max(1), i64::from(max)) as u32
}

fn adjust_backlight(delta: i8) -> bool {
    backlight().is_some_and(|device| {
        set_brightness(
            "backlight",
            &device.name,
            brightness_target(device.current, device.max, delta),
        )
    })
}

fn set_backlight_percent(value: u8) -> bool {
    backlight().is_some_and(|device| {
        let target = (u64::from(device.max) * u64::from(value.clamp(5, 100)))
            .div_ceil(100)
            .max(1) as u32;
        set_brightness("backlight", &device.name, target)
    })
}

fn keyboard_brightness_target(current: u32, max: u32, action: KeyboardBacklight) -> u32 {
    match action {
        KeyboardBacklight::Down => current.saturating_sub(1),
        KeyboardBacklight::Up => current.saturating_add(1).min(max),
        KeyboardBacklight::Cycle if current == max => 0,
        KeyboardBacklight::Cycle => current + 1,
    }
}

fn adjust_keyboard_backlight(action: KeyboardBacklight) -> Option<u8> {
    let device = std::fs::read_dir("/sys/class/leds")
        .ok()?
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .ends_with(":kbd_backlight")
        })
        .filter_map(|entry| Backlight::read(&entry))
        .min_by(|a, b| a.name.cmp(&b.name))?;
    let target = keyboard_brightness_target(device.current, device.max, action);
    if target != device.current && !set_brightness("leds", &device.name, target) {
        return None;
    }
    Some((u64::from(target) * 100 / u64::from(device.max)) as u8)
}

fn set_brightness(subsystem: &str, name: &str, value: u32) -> bool {
    let Ok(bus) = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE) else {
        return false;
    };
    // logind authorizes the current session and checks device ownership.
    // No privilege elevation, chmod, or direct privileged sysfs write.
    call(
        &bus,
        "org.freedesktop.login1",
        "/org/freedesktop/login1/session/self",
        "org.freedesktop.login1.Session",
        "SetBrightness",
        Some(&(subsystem, name, value).to_variant()),
    )
    .is_some()
}

fn valid_path(path: &str) -> bool {
    path.len() <= 256
        && (path == "/"
            || (path.starts_with('/')
                && path[1..].split('/').all(|part| {
                    !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                })))
}
fn audio(args: &[&str]) -> Option<String> {
    // Bounded subprocesses and bus operations live on this worker, not the
    // compositor event loop. PipeWire's PulseAudio service also accepts pactl.
    control_command("pactl", args)
}

fn control_command(program: &str, args: &[&str]) -> Option<String> {
    let result = Command::new("timeout")
        .args(["2s", program])
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    result
        .status
        .success()
        .then(|| String::from_utf8_lossy(&result.stdout).into_owned())
}

fn power_saver() -> Option<bool> {
    match control_command("powerprofilesctl", &["get"])?.trim() {
        "power-saver" => Some(true),
        "balanced" | "performance" => Some(false),
        _ => None,
    }
}
fn mute_state(command: &str, device: &str) -> Option<bool> {
    audio(&[command, device]).and_then(|s| match s.trim() {
        "Mute: yes" => Some(true),
        "Mute: no" => Some(false),
        _ => None,
    })
}

fn volume_percent(text: &str) -> Option<u8> {
    let values: Vec<u32> = text
        .split_whitespace()
        .filter_map(|word| word.strip_suffix('%')?.parse().ok())
        .collect();
    if values.is_empty() {
        return None;
    }
    Some((values.iter().map(|&n| u64::from(n)).sum::<u64>() / values.len() as u64).min(100) as u8)
}

fn audio_output() -> Option<String> {
    let name = audio(&["get-default-sink"])?;
    let sinks = audio(&["-f", "json", "list", "sinks"])?;
    let sinks: serde_json::Value = serde_json::from_str(&sinks).ok()?;
    sinks.as_array()?.iter().find_map(|sink| {
        (sink["name"].as_str() == Some(name.trim()))
            .then(|| sink["description"].as_str().map(clean))
            .flatten()
    })
}

fn run(
    receiver: Receiver<Action>,
    shared: Arc<Mutex<Snapshot>>,
    feedback: FeedbackSender,
) -> Result<(), Box<dyn std::error::Error>> {
    let context = glib::MainContext::new();
    context.with_thread_default(|| -> Result<(), Box<dyn std::error::Error>> {
        let address =
            gio::dbus_address_get_for_bus_sync(gio::BusType::Session, gio::Cancellable::NONE)?;
        let bus = gio::DBusConnection::for_address_sync(
            &address,
            gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
                | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
            None,
            gio::Cancellable::NONE,
        )?;
        bus.set_exit_on_close(false);
        let entries = Rc::new(RefCell::new(Vec::<Item>::new()));
        let methods = entries.clone();
        let properties = entries.clone();
        let schema = gio::DBusNodeInfo::for_xml(SCHEMA)?;
        let info = schema
            .lookup_interface(WATCHER)
            .ok_or("Missing tray interface")?;
        let counter = Rc::new(Cell::new(0u64));
        let registration = bus
            .register_object(WATCHER_PATH, &info)
            .method_call(move |bus, sender, _, _, method, args, invocation| {
                let Some(sender) = sender else {
                    invocation.return_dbus_error(
                        "org.freedesktop.DBus.Error.AccessDenied",
                        "Missing sender",
                    );
                    return;
                };
                if method == "RegisterStatusNotifierHost" {
                    invocation.return_value(Some(&().to_variant()));
                    return;
                }
                if method != "RegisterStatusNotifierItem" {
                    invocation.return_dbus_error(
                        "org.freedesktop.DBus.Error.UnknownMethod",
                        "Unknown method",
                    );
                    return;
                }
                let Some((service,)) = args.get::<(String,)>() else {
                    invocation.return_dbus_error(
                        "org.freedesktop.DBus.Error.InvalidArgs",
                        "Invalid registration",
                    );
                    return;
                };
                let (owner, path) = if service.starts_with('/') {
                    (sender.to_owned(), service)
                } else {
                    let owner = dbus(
                        &bus,
                        "GetNameOwner",
                        Some(&(service.as_str(),).to_variant()),
                    )
                    .and_then(|v| v.get::<(String,)>().map(|v| v.0));
                    if owner.as_deref() != Some(sender) {
                        invocation.return_dbus_error(
                            "org.freedesktop.DBus.Error.AccessDenied",
                            "Item must belong to sender",
                        );
                        return;
                    }
                    (sender.to_owned(), "/StatusNotifierItem".into())
                };
                if !valid_path(&path) {
                    invocation.return_dbus_error(
                        "org.freedesktop.DBus.Error.InvalidArgs",
                        "Invalid item path",
                    );
                    return;
                }
                let mut entries = methods.borrow_mut();
                if !entries
                    .iter()
                    .any(|item| item.owner == owner && item.path == path)
                {
                    if entries.len() >= 8 {
                        invocation.return_dbus_error(
                            "org.freedesktop.DBus.Error.LimitsExceeded",
                            "Tray item limit reached",
                        );
                        return;
                    }
                    let id = counter.get().wrapping_add(1);
                    counter.set(id);
                    let advertised = format!("{owner}{path}");
                    entries.push(Item {
                        id,
                        owner,
                        path,
                        advertised: advertised.clone(),
                    });
                    let _ = bus.emit_signal(
                        None,
                        WATCHER_PATH,
                        WATCHER,
                        "StatusNotifierItemRegistered",
                        Some(&(advertised,).to_variant()),
                    );
                }
                invocation.return_value(Some(&().to_variant()));
            })
            .property(move |_, _, _, _, name| match name {
                "RegisteredStatusNotifierItems" => properties
                    .borrow()
                    .iter()
                    .map(|item| item.advertised.as_str())
                    .collect::<Vec<_>>()
                    .to_variant(),
                "IsStatusNotifierHostRegistered" => true.to_variant(),
                _ => 0i32.to_variant(),
            })
            .build()?;
        let acquired = dbus(&bus, "RequestName", Some(&(WATCHER, 4u32).to_variant()))
            .and_then(|v| v.get::<(u32,)>().map(|v| v.0))
            .is_some_and(|n| n == 1 || n == 4);
        if acquired {
            let _ = bus.emit_signal(
                None,
                WATCHER_PATH,
                WATCHER,
                "StatusNotifierHostRegistered",
                Some(&().to_variant()),
            );
        } else {
            eprintln!("Another session service owns the tray watcher");
        }
        let mut snapshot = Snapshot {
            tray_available: acquired,
            ..Default::default()
        };
        let mut target_player: Option<String> = None;
        let mut active_menu = None;
        let mut refresh = Instant::now();
        loop {
            for _ in 0..12 {
                if !context.iteration(false) {
                    break;
                }
            }
            let mut publish_menu = false;
            match receiver.recv_timeout(Duration::from_millis(50)) {
                Ok(action) => {
                    match action {
                        Action::Volume(delta) => {
                            snapshot.volume_error = true;
                            if let Some(level) = audio(&["get-sink-volume", "@DEFAULT_SINK@"])
                                .as_deref()
                                .and_then(volume_percent)
                            {
                                let value = (i16::from(level) + i16::from(delta)).clamp(0, 100);
                                snapshot.volume_error = audio(&[
                                    "set-sink-volume",
                                    "@DEFAULT_SINK@",
                                    &format!("{value}%"),
                                ])
                                .is_none();
                            }
                        }
                        Action::SetVolume(value) => {
                            snapshot.volume_error = audio(&[
                                "set-sink-volume",
                                "@DEFAULT_SINK@",
                                &format!("{}%", value.min(100)),
                            ])
                            .is_none();
                        }
                        Action::Mute => {
                            snapshot.volume_error =
                                audio(&["set-sink-mute", "@DEFAULT_SINK@", "toggle"]).is_none();
                        }
                        Action::MicMute => {
                            let muted = audio(&["set-source-mute", "@DEFAULT_SOURCE@", "toggle"])
                                .and_then(|_| mute_state("get-source-mute", "@DEFAULT_SOURCE@"));
                            let _ = feedback.send(Feedback::Microphone(muted));
                        }
                        Action::Previous
                        | Action::PlayPause
                        | Action::Pause
                        | Action::Stop
                        | Action::Next => {
                            if let Some(name) = &target_player {
                                let method = match action {
                                    Action::Previous => "Previous",
                                    Action::Pause => "Pause",
                                    Action::Stop => "Stop",
                                    Action::Next => "Next",
                                    _ => "PlayPause",
                                };
                                let _ = call(&bus, name, MPRIS_PATH, PLAYER, method, None);
                            }
                        }
                        Action::Backlight(delta) => {
                            snapshot.backlight_error = !adjust_backlight(delta);
                        }
                        Action::SetBacklight(value) => {
                            snapshot.backlight_error = !set_backlight_percent(value);
                        }
                        Action::BatterySaver => {
                            snapshot.battery_saver_error = power_saver().is_none_or(|saver| {
                                let profile = if saver { "balanced" } else { "power-saver" };
                                control_command("powerprofilesctl", &["set", profile]).is_none()
                            });
                        }
                        Action::KeyboardBacklight(action) => {
                            let _ = feedback
                                .send(Feedback::Keyboard(adjust_keyboard_backlight(action)));
                        }
                        Action::TrayMenu(action) => {
                            tray_menu_action(
                                &bus,
                                &entries.borrow(),
                                &mut active_menu,
                                &mut snapshot.tray_menu,
                                action,
                            );
                            publish_menu = true;
                        }
                    }
                    // Publish level changes before the slower network, player and tray scan.
                    match action {
                        Action::Volume(_) | Action::Mute | Action::SetVolume(_) => {
                            snapshot.volume = audio(&["get-sink-volume", "@DEFAULT_SINK@"])
                                .as_deref()
                                .and_then(volume_percent);
                            snapshot.muted = mute_state("get-sink-mute", "@DEFAULT_SINK@");
                            if !matches!(action, Action::SetVolume(_)) {
                                let level = if snapshot.volume_error || snapshot.muted.is_none() {
                                    None
                                } else {
                                    snapshot.volume
                                };
                                let _ = feedback
                                    .send(Feedback::Volume(level, snapshot.muted == Some(true)));
                            }
                        }
                        Action::Backlight(_) | Action::SetBacklight(_) => {
                            snapshot.backlight = backlight_level();
                            if matches!(action, Action::Backlight(_)) {
                                let _ = feedback.send(Feedback::Brightness(
                                    if snapshot.backlight_error {
                                        None
                                    } else {
                                        snapshot.backlight
                                    },
                                ));
                            }
                        }
                        Action::MicMute | Action::KeyboardBacklight(_) | Action::TrayMenu(_) => {}
                        _ => refresh = Instant::now(),
                    }
                    if !publish_menu && let Ok(mut latest) = shared.lock() {
                        *latest = snapshot.clone();
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if bus.is_closed() {
                break;
            }
            if active_menu
                .as_ref()
                .is_some_and(|menu| menu.dirty.get() && Instant::now() >= menu.next_update)
            {
                refresh_tray_menu(&bus, &mut active_menu, &mut snapshot.tray_menu);
                publish_menu = true;
            }
            // Publish the popup independently of the slower system status refresh.
            if publish_menu && let Ok(mut latest) = shared.lock() {
                latest.tray_menu = snapshot.tray_menu.clone();
            }
            if Instant::now() >= refresh {
                let names = dbus(&bus, "ListNames", None)
                    .and_then(|v| v.get::<(Vec<String>,)>().map(|v| v.0));
                if let Some(names) = names {
                    if active_menu
                        .as_ref()
                        .is_some_and(|menu| !names.contains(&menu.item.owner))
                    {
                        active_menu = None;
                        snapshot.tray_menu = None;
                        if let Ok(mut latest) = shared.lock() {
                            latest.tray_menu = None;
                        }
                    }
                    let mut items = entries.borrow_mut();
                    items.retain(|item| {
                        let alive = names.contains(&item.owner);
                        if !alive {
                            let _ = bus.emit_signal(
                                None,
                                WATCHER_PATH,
                                WATCHER,
                                "StatusNotifierItemUnregistered",
                                Some(&(item.advertised.as_str(),).to_variant()),
                            );
                        }
                        alive
                    });
                    if acquired {
                        snapshot.items = items
                            .iter()
                            .map(|item| {
                                let title = property(&bus, &item.owner, &item.path, ITEM, "Title")
                                    .map(|s| clean(&s))
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or_else(|| format!("Tray item {}", item.id));
                                (item.id, title)
                            })
                            .collect();
                    }
                    snapshot.icons = if acquired {
                        items
                            .iter()
                            .filter_map(|item| item_icon(&bus, item).map(|icon| (item.id, icon)))
                            .collect()
                    } else {
                        Vec::new()
                    };
                    target_player = None;
                    snapshot.player = None;
                    snapshot.playing = false;
                    for name in names
                        .into_iter()
                        .filter(|n| n.starts_with("org.mpris.MediaPlayer2."))
                        .take(8)
                    {
                        let status = property(&bus, &name, MPRIS_PATH, PLAYER, "PlaybackStatus");
                        let Some(status) = status else {
                            continue;
                        };
                        let playing = status == "Playing";
                        if target_player.is_none() || playing {
                            snapshot.player = property(
                                &bus,
                                &name,
                                MPRIS_PATH,
                                "org.mpris.MediaPlayer2",
                                "Identity",
                            )
                            .map(|s| clean(&s))
                            .or_else(|| {
                                Some(clean(name.trim_start_matches("org.mpris.MediaPlayer2.")))
                            });
                            snapshot.playing = playing;
                            target_player = Some(name);
                        }
                        if playing {
                            break;
                        }
                    }
                }
                snapshot.backlight = backlight().as_ref().map(backlight_percent);
                snapshot.volume = audio(&["get-sink-volume", "@DEFAULT_SINK@"])
                    .as_deref()
                    .and_then(volume_percent);
                snapshot.muted = mute_state("get-sink-mute", "@DEFAULT_SINK@");
                snapshot.output = snapshot.volume.and_then(|_| audio_output());
                snapshot.wifi_enabled =
                    control_command("nmcli", &["radio", "wifi"]).and_then(|value| {
                        match value.trim() {
                            "enabled" => Some(true),
                            "disabled" => Some(false),
                            _ => None,
                        }
                    });
                snapshot.bluetooth_powered =
                    control_command("bluetoothctl", &["show"]).and_then(|value| {
                        value.lines().find_map(|line| match line.trim() {
                            "Powered: yes" => Some(true),
                            "Powered: no" => Some(false),
                            _ => None,
                        })
                    });
                snapshot.battery_saver = power_saver();
                if let Ok(mut latest) = shared.lock() {
                    *latest = snapshot.clone();
                }
                refresh = Instant::now() + Duration::from_secs(2);
            }
        }
        let _ = bus.unregister_object(registration);
        if let Ok(mut latest) = shared.lock() {
            *latest = Snapshot::default();
        }
        Ok(())
    })??;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glib::variant::ObjectPath;
    use std::collections::HashMap;

    fn layout_node(
        id: i32,
        properties: &[(&str, glib::Variant)],
        children: Vec<glib::Variant>,
    ) -> glib::Variant {
        let properties: HashMap<_, _> = properties.iter().cloned().collect();
        (id, properties, children).to_variant()
    }

    fn layout_reply(root: glib::Variant) -> glib::Variant {
        glib::Variant::tuple_from_iter([42u32.to_variant(), root])
    }

    #[test]
    fn parses_menu_entries_and_interaction_flags() {
        let default = layout_node(
            1,
            &[("label", "_Open __file\n\u{202e}".to_variant())],
            vec![],
        );
        let toggle = layout_node(
            2,
            &[
                ("toggle-type", "checkmark".to_variant()),
                ("toggle-state", 1i32.to_variant()),
                ("icon-name", "document-open-symbolic".to_variant()),
            ],
            vec![],
        );
        let hidden = layout_node(3, &[("visible", false.to_variant())], vec![toggle]);
        let separator = layout_node(4, &[("type", "separator".to_variant())], vec![]);
        let submenu = layout_node(
            5,
            &[
                ("children-display", "submenu".to_variant()),
                ("enabled", false.to_variant()),
                ("toggle-type", "radio".to_variant()),
                ("icon-name", "../outside".to_variant()),
            ],
            vec![],
        );
        let reply = layout_reply(layout_node(
            0,
            &[],
            vec![default, hidden, separator, submenu],
        ));
        let (revision, root) = parse_menu_layout(&reply).unwrap();
        assert_eq!(revision, 42);
        let first = root.interactive_entry(1).unwrap();
        assert_eq!(first.label, "Open _file");
        assert!(first.enabled && first.visible && !first.submenu);
        assert_eq!(first.toggle, None);
        for id in [2, 3, 4, 5] {
            assert!(root.interactive_entry(id).is_none());
        }
        assert!(root.children[1].submenu);
        assert_eq!(
            root.children[1].children[0].toggle,
            Some(TrayMenuToggle::Checkmark(TrayMenuToggleState::On))
        );
        assert_eq!(
            root.children[1].children[0].icon_name.as_deref(),
            Some("document-open-symbolic")
        );
        assert!(root.children[2].separator);
        assert!(root.children[3].submenu);
        assert_eq!(
            root.children[3].toggle,
            Some(TrayMenuToggle::Radio(TrayMenuToggleState::Indeterminate))
        );
        assert_eq!(root.children[3].icon_name, None);
    }

    #[test]
    fn rejects_malformed_menu_layouts_and_paths() {
        assert!(parse_menu_layout(&(42u32, "bad").to_variant()).is_none());
        assert!(parse_menu_layout(&layout_reply(layout_node(1, &[], vec![]))).is_none());
        let duplicate = layout_node(1, &[], vec![]);
        let cases = [
            vec![duplicate.clone(), duplicate],
            vec!["wrong child type".to_variant()],
            vec![layout_node(
                1,
                &[("enabled", "wrong property type".to_variant())],
                vec![],
            )],
        ];
        for children in cases {
            assert!(parse_menu_layout(&layout_reply(layout_node(0, &[], children))).is_none());
        }
        assert_eq!(
            menu_path(&ObjectPath::try_from("/MenuBar").unwrap().to_variant()).as_deref(),
            Some("/MenuBar")
        );
        assert!(menu_path(&"/MenuBar".to_variant()).is_none());
        assert!(menu_path(&ObjectPath::try_from("/NO_DBUSMENU").unwrap().to_variant()).is_none());
        let long_path = ObjectPath::try_from(format!("/{}", "a".repeat(256))).unwrap();
        assert!(menu_path(&long_path.to_variant()).is_none());
    }

    #[test]
    fn bounds_menu_bytes_depth_nodes_properties_and_labels() {
        let parse_chain = |depth: usize| {
            let mut node = layout_node(depth as i32, &[], vec![]);
            for id in (0..depth).rev() {
                node = layout_node(id as i32, &[], vec![node]);
            }
            parse_menu_layout(&layout_reply(node))
        };
        assert!(parse_chain(MAX_MENU_DEPTH).is_some());
        assert!(parse_chain(MAX_MENU_DEPTH + 1).is_none());

        let parse_wide = |node_count: usize| {
            let children = (1..node_count)
                .map(|id| layout_node(id as i32, &[], vec![]))
                .collect();
            parse_menu_layout(&layout_reply(layout_node(0, &[], children)))
        };
        assert!(parse_wide(MAX_MENU_NODES).is_some());
        assert!(parse_wide(MAX_MENU_NODES + 1).is_none());

        let parse_properties = |property_count: usize| {
            let properties: HashMap<_, _> = (0..property_count)
                .map(|index| (format!("x-test-{index}"), true.to_variant()))
                .collect();
            let root = (0i32, properties, Vec::<glib::Variant>::new()).to_variant();
            parse_menu_layout(&layout_reply(root))
        };
        assert!(parse_properties(MAX_MENU_PROPERTIES).is_some());
        assert!(parse_properties(MAX_MENU_PROPERTIES + 1).is_none());

        let oversized = "a".repeat(MAX_MENU_BYTES);
        let reply = layout_reply(layout_node(0, &[("label", oversized.to_variant())], vec![]));
        assert!(parse_menu_layout(&reply).is_none());
        let label = "é".repeat(MAX_MENU_LABEL_CHARS + 1);
        let reply = layout_reply(layout_node(0, &[("label", label.to_variant())], vec![]));
        let (_, root) = parse_menu_layout(&reply).unwrap();
        assert_eq!(root.label, "é".repeat(MAX_MENU_LABEL_CHARS));
    }

    #[test]
    fn compositor_can_poll_and_submit_when_controls_are_busy() {
        let (sender, worker_queue) = mpsc::sync_channel(1);
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let controls = Controls {
            sender,
            snapshot: snapshot.clone(),
        };
        let action = Action::TrayMenu(TrayMenuAction::Open {
            item_id: 1,
            request_id: 2,
            trigger: TrayMenuTrigger::Context,
            x: 0,
            y: 0,
            timestamp: 0,
        });
        let guard = snapshot.lock().unwrap();
        let (finished, result) = mpsc::channel();
        let compositor = thread::spawn(move || {
            let first = controls.send(action);
            let full = controls.send(action);
            let locked = controls.snapshot().is_none();
            let _ = finished.send((first, full, locked));
        });
        let outcome = result.recv_timeout(Duration::from_secs(2));
        drop(guard);
        drop(worker_queue);
        compositor.join().unwrap();
        assert_eq!(outcome, Ok((true, false, true)));
    }

    #[test]
    fn converts_bounded_tray_pixmap_and_clamps_backlight() {
        let icon = pixmap(1, 1, &[128, 255, 64, 0]).unwrap();
        assert_eq!(icon.pixels, 0x80802000u32.to_ne_bytes());
        assert!(pixmap(0, 1, &[]).is_none());
        assert!(pixmap(129, 1, &[0; 4]).is_none());
        assert!(pixmap(1, 1, &[0; 3]).is_none());
        assert_eq!(brightness_target(50, 100, -5), 45);
        assert_eq!(brightness_target(3, 100, -5), 5);
        assert_eq!(brightness_target(99, 100, 5), 100);
        assert_eq!(brightness_target(1, 3, -5), 1);
    }

    #[test]
    fn keyboard_backlight_steps_and_cycles_through_off() {
        assert_eq!(keyboard_brightness_target(1, 3, KeyboardBacklight::Up), 2);
        assert_eq!(keyboard_brightness_target(3, 3, KeyboardBacklight::Up), 3);
        assert_eq!(keyboard_brightness_target(1, 3, KeyboardBacklight::Down), 0);
        assert_eq!(keyboard_brightness_target(0, 3, KeyboardBacklight::Down), 0);
        assert_eq!(
            keyboard_brightness_target(1, 3, KeyboardBacklight::Cycle),
            2
        );
        assert_eq!(
            keyboard_brightness_target(3, 3, KeyboardBacklight::Cycle),
            0
        );
    }

    #[test]
    fn parses_volume_and_validates_paths() {
        assert_eq!(
            volume_percent("Volume: left: 32768 / 50% / -18 dB, right: 65536 / 100% / 0 dB"),
            Some(75)
        );
        assert_eq!(volume_percent("unavailable"), None);
        assert_eq!(volume_percent("150%"), Some(100));
        assert!(valid_path("/StatusNotifierItem"));
        assert!(valid_path("/one/two_2"));
        assert!(!valid_path("/one//two"));
        assert!(!valid_path("/bad-name"));
        assert_eq!(clean("a\nb"), "ab");
    }
}
