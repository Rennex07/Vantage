use std::{
    borrow::Cow,
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

use crate::palette::{Mode, Theme};

mod desktop_controls;
pub mod theme_file;
pub mod wallpaper_asset;
pub use desktop_controls::{
    ControlTile, DesktopControls, DockAlignment, DockSize, HotCorner, desktop_controls,
    set_desktop_controls,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Effects {
    Full,
    #[default]
    Balanced,
    Reduced,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Aod {
    Off,
    Classic,
    #[default]
    Wallpaper,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AodTiming {
    pub glance_seconds: Option<u16>,
    pub hours: Option<(u8, u8)>,
}

impl AodTiming {
    pub fn hides_glance(self, hour: Option<u8>, elapsed_seconds: u64) -> bool {
        let outside_hours = self.hours.is_some_and(|(start, end)| {
            hour.is_none_or(|hour| match start.cmp(&end) {
                std::cmp::Ordering::Less => !(start..end).contains(&hour),
                std::cmp::Ordering::Greater => hour < start && hour >= end,
                std::cmp::Ordering::Equal => false,
            })
        });
        outside_hours
            || self
                .glance_seconds
                .is_some_and(|limit| elapsed_seconds >= u64::from(limit))
    }

    fn from_settings(settings: &Value) -> Self {
        let timing = &settings["aod_timing"];
        let seconds = timing["glance_seconds"]
            .as_u64()
            .filter(|time| (5..=300).contains(time));
        let hour = |key: &str| {
            timing[key]
                .as_u64()
                .filter(|&value| value < 24)
                .map(|value| value as u8)
        };
        Self {
            glance_seconds: seconds.map(|time| time as u16),
            hours: hour("start_hour").zip(hour("end_hour")),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LockClockPlacement {
    #[default]
    Upper,
    Center,
    Lower,
}

impl LockClockPlacement {
    pub const ALL: [Self; 3] = [Self::Upper, Self::Center, Self::Lower];
    pub const LABELS: [&str; 3] = ["Upper", "Center", "Lower"];

    fn key(self) -> &'static str {
        match self {
            Self::Upper => "upper",
            Self::Center => "center",
            Self::Lower => "lower",
        }
    }

    pub fn anchor(self) -> f32 {
        match self {
            Self::Upper => 0.33,
            Self::Center => 0.48,
            Self::Lower => 0.62,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum WallpaperChoice {
    #[default]
    Palette,
    Contours,
    Opal,
    Custom(wallpaper_asset::AssetId),
}

impl WallpaperChoice {
    pub const ALL: [Self; 3] = [Self::Palette, Self::Contours, Self::Opal];
    pub const LABELS: [&str; 3] = ["Match color palette", "Contours", "Opal"];

    pub fn key(self) -> Cow<'static, str> {
        match self {
            Self::Palette => Cow::Borrowed("palette"),
            Self::Contours => Cow::Borrowed("contours"),
            Self::Opal => Cow::Borrowed("opal"),
            Self::Custom(id) => Cow::Owned(format!("custom-{}", id.as_str())),
        }
    }

    fn parse(value: Option<&str>) -> Self {
        if let Some(id) = value
            .and_then(|key| key.strip_prefix("custom-"))
            .and_then(wallpaper_asset::AssetId::parse)
        {
            return Self::Custom(id);
        }
        Self::ALL
            .into_iter()
            .find(|choice| value.is_some_and(|value| choice.key() == value))
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum WallpaperMotion {
    #[default]
    Off,
    Contours,
    ContoursDayNight,
}

impl WallpaperMotion {
    pub const ALL: [Self; 3] = [Self::Off, Self::Contours, Self::ContoursDayNight];
    pub const LABELS: [&str; 3] = ["Still", "Slow Contours", "Slow Contours with day and night"];

    fn key(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Contours => "contours",
            Self::ContoursDayNight => "contours-day-night",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LockClock {
    #[default]
    Contours,
    Classic,
    Compact,
}

impl LockClock {
    pub const ALL: [Self; 3] = [Self::Contours, Self::Classic, Self::Compact];
    pub const LABELS: [&str; 3] = ["Contours", "Classic", "Compact"];

    fn key(self) -> &'static str {
        match self {
            Self::Contours => "contours",
            Self::Classic => "classic",
            Self::Compact => "compact",
        }
    }

    pub fn scale(self) -> f64 {
        match self {
            Self::Contours | Self::Classic => 1.0,
            Self::Compact => 0.75,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TextSize {
    #[default]
    Default,
    Large,
    ExtraLarge,
}

impl TextSize {
    pub fn percent(self) -> u32 {
        match self {
            Self::Default => 100,
            Self::Large => 125,
            Self::ExtraLarge => 150,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Appearance {
    pub effects: Effects,
    pub theme: Theme,
    pub color_schedule: Option<(u8, u8)>,
    pub reduce_transparency: bool,
    pub reduce_motion: bool,
    pub desktop_scale: u16,
    pub pointer_speed: u16,
    pub text_size: TextSize,
    pub desktop_wallpaper: WallpaperChoice,
    pub wallpaper_motion: WallpaperMotion,
    pub lock_wallpaper: WallpaperChoice,
    pub lock_clock: LockClock,
    pub lock_clock_placement: LockClockPlacement,
    pub lock_date: bool,
    pub lock_battery: bool,
    pub aod: Aod,
    pub aod_timing: AodTiming,
    pub aod_pixel_shift: bool,
    pub clock_12_hour: bool,
    pub clock_seconds: bool,
    pub clock_date: bool,
    pub battery_position: BatteryPosition,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            effects: Effects::default(),
            theme: Theme::default(),
            color_schedule: None,
            reduce_transparency: false,
            reduce_motion: false,
            desktop_scale: 125,
            pointer_speed: 115,
            text_size: TextSize::Default,
            desktop_wallpaper: WallpaperChoice::Palette,
            wallpaper_motion: WallpaperMotion::Off,
            lock_wallpaper: WallpaperChoice::Palette,
            lock_clock: LockClock::Contours,
            lock_clock_placement: LockClockPlacement::Upper,
            lock_date: true,
            lock_battery: true,
            aod: Aod::default(),
            aod_timing: AodTiming::default(),
            aod_pixel_shift: true,
            clock_12_hour: false,
            clock_seconds: false,
            clock_date: true,
            battery_position: BatteryPosition::Right,
        }
    }
}

pub const MAX_DOCK_PINS: usize = 8;
pub const SETTINGS_APP_ID: &str = "org.vantage.Settings.desktop";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DockPin {
    pub id: String,
    pub icon: Option<PathBuf>,
}

pub fn dock_pins() -> Vec<DockPin> {
    path("dock.json").map_or_else(Vec::new, |path| read_dock_pins(&path))
}

pub fn set_dock_pin(pin: &DockPin, pinned: bool) -> io::Result<()> {
    let path = path("dock.json").ok_or_else(missing_config)?;
    let dir = path.parent().expect("preferences have a parent directory");
    fs::create_dir_all(dir)?;
    // Multiple Applications windows can update the same ordered list.
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("dock.lock"))?;
    lock.lock()?;
    let mut pins = read_dock_pins(&path);
    let existing = pins.iter().position(|entry| entry.id == pin.id);
    match (pinned, existing) {
        (true, None) if pins.len() >= MAX_DOCK_PINS => {
            return Err(io::Error::other(format!(
                "The taskbar holds up to {MAX_DOCK_PINS} additional apps."
            )));
        }
        (true, None) => pins.push(pin.clone()),
        (false, Some(index)) => {
            pins.remove(index);
        }
        _ => return Ok(()),
    }
    let apps: Vec<_> = pins
        .iter()
        .map(|pin| json!({ "id": pin.id, "icon": pin.icon.as_deref().and_then(Path::to_str) }))
        .collect();
    let settings = json!({ "version": 1, "apps": apps });
    write_atomic(&path, |file| writeln!(file, "{settings}"))
}

pub fn reorder_dock_pin(from: &str, to: &str) -> io::Result<()> {
    let path = path("dock.json").ok_or_else(missing_config)?;
    let dir = path.parent().expect("preferences have a parent directory");
    fs::create_dir_all(dir)?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("dock.lock"))?;
    lock.lock()?;
    let mut pins = read_dock_pins(&path);
    if !move_pin(&mut pins, from, to) {
        return Ok(());
    }
    let apps: Vec<_> = pins
        .iter()
        .map(|pin| json!({"id": pin.id, "icon": pin.icon.as_deref().and_then(Path::to_str)}))
        .collect();
    let settings = json!({"version": 1, "apps": apps});
    write_atomic(&path, |file| writeln!(file, "{settings}"))
}

fn move_pin(pins: &mut Vec<DockPin>, from: &str, to: &str) -> bool {
    let Some(a) = pins.iter().position(|p| p.id == from) else {
        return false;
    };
    let Some(b) = pins.iter().position(|p| p.id == to) else {
        return false;
    };
    if a == b {
        return false;
    }
    let pin = pins.remove(a);
    pins.insert(b, pin);
    true
}

fn read_dock_pins(path: &Path) -> Vec<DockPin> {
    fs::read(path).map_or_else(|_| Vec::new(), |bytes| parse_dock_pins(&bytes))
}

fn parse_dock_pins(bytes: &[u8]) -> Vec<DockPin> {
    let Ok(settings) = serde_json::from_slice::<Value>(bytes) else {
        return Vec::new();
    };
    let Some(apps) = settings["apps"]
        .as_array()
        .filter(|_| settings["version"] == 1)
    else {
        return Vec::new();
    };
    let mut pins: Vec<DockPin> = Vec::new();
    for app in apps {
        let Some(id) = app["id"].as_str().filter(|id| valid_dock_id(id)) else {
            continue;
        };
        if pins.iter().any(|pin| pin.id == id) {
            continue;
        }
        let icon = app["icon"]
            .as_str()
            .map(PathBuf::from)
            .filter(|path| path.is_absolute());
        pins.push(DockPin {
            id: id.to_owned(),
            icon,
        });
        if pins.len() == MAX_DOCK_PINS {
            break;
        }
    }
    pins
}

pub fn valid_dock_id(id: &str) -> bool {
    id.len() <= 255
        && id
            .strip_suffix(".desktop")
            .is_some_and(|name| !name.is_empty())
        && !id.contains(['/', '\\', '\0'])
        && !matches!(
            id,
            "thunar.desktop" | "org.xfce.Thunar.desktop" | "vantage-current.desktop"
        )
}

fn path(name: &str) -> Option<PathBuf> {
    env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .map(|dir| dir.join("vantage").join(name))
}

pub const IDLE_LOCK_MINUTES: [u64; 5] = [0, 1, 5, 10, 30];

pub fn idle_lock_minutes() -> u64 {
    path("idle-lock-minutes")
        .and_then(|file| fs::read_to_string(file).ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|value| IDLE_LOCK_MINUTES.contains(value))
        .unwrap_or(0)
}

pub fn set_idle_lock_minutes(value: u64) -> io::Result<()> {
    if !IDLE_LOCK_MINUTES.contains(&value) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Unsupported idle lock timeout",
        ));
    }
    let path = path("idle-lock-minutes").ok_or_else(missing_config)?;
    write_atomic(&path, |file| writeln!(file, "{value}"))
}

pub fn brightness() -> u8 {
    path("display-brightness")
        .and_then(|file| fs::read_to_string(file).ok())
        .and_then(|value| value.trim().parse::<u8>().ok())
        .map_or(100, |value| value.clamp(35, 100))
}

pub fn set_brightness(value: u8) -> io::Result<()> {
    let path = path("display-brightness").ok_or_else(missing_config)?;
    write_atomic(&path, |file| writeln!(file, "{}", value.clamp(35, 100)))
}

pub fn appearance_path() -> Option<PathBuf> {
    path("appearance.json")
}

pub fn first_run_pending() -> bool {
    path("first-run-complete").is_some_and(|marker| !marker.exists())
        && appearance_path().is_some_and(|settings| !settings.exists())
}

pub fn complete_first_run() -> io::Result<()> {
    let path = path("first-run-complete").ok_or_else(missing_config)?;
    write_atomic(&path, |file| writeln!(file, "1"))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AppearancePreset {
    pub theme: Theme,
    pub desktop: WallpaperChoice,
    pub lock: WallpaperChoice,
    pub clock: LockClock,
}

impl From<Appearance> for AppearancePreset {
    fn from(appearance: Appearance) -> Self {
        Self {
            theme: appearance.theme,
            desktop: appearance.desktop_wallpaper,
            lock: appearance.lock_wallpaper,
            clock: appearance.lock_clock,
        }
    }
}

impl AppearancePreset {
    pub fn apply(self, appearance: &mut Appearance) {
        appearance.theme = self.theme;
        appearance.desktop_wallpaper = self.desktop;
        appearance.lock_wallpaper = self.lock;
        appearance.lock_clock = self.clock;
    }
}

pub fn personal_preset() -> Option<AppearancePreset> {
    let bytes = fs::read(path("personal-preset.json")?).ok()?;
    parse_personal_preset(&bytes)
}

fn parse_personal_preset(bytes: &[u8]) -> Option<AppearancePreset> {
    let settings = parse_appearance_settings(bytes)?;
    Some(appearance_from_settings(&settings).into())
}

pub fn save_personal_preset(preset: AppearancePreset) -> io::Result<()> {
    let path = path("personal-preset.json").ok_or_else(missing_config)?;
    save_personal_preset_at(&path, preset)
}

fn save_personal_preset_at(path: &Path, preset: AppearancePreset) -> io::Result<()> {
    let settings = json!({
        "version": 1,
        "mode": preset.theme.mode.key(),
        "palette": preset.theme.key(),
        "desktop_wallpaper": preset.desktop.key(),
        "lock_wallpaper": preset.lock.key(),
        "lock_clock": preset.clock.key(),
    });
    write_atomic(path, |file| writeln!(file, "{settings}"))
}

pub fn appearance() -> Appearance {
    path("appearance.json")
        .and_then(|file| fs::read(file).ok())
        .map_or_else(Appearance::default, |bytes| parse_appearance(&bytes))
}

pub fn display_appearance(local_minutes: Option<u16>) -> Appearance {
    let Some(settings) = path("appearance.json")
        .and_then(|file| fs::read(file).ok())
        .and_then(|bytes| parse_appearance_settings(&bytes))
    else {
        return Appearance::default();
    };
    let mut appearance = appearance_from_settings(&settings);
    if let (Some((light, dark)), Some(minutes)) = (appearance.color_schedule, local_minutes) {
        let hour = (minutes / 60) as u8;
        let daylight = if light < dark {
            (light..dark).contains(&hour)
        } else {
            hour >= light || hour < dark
        };
        appearance.theme =
            theme_for_mode(&settings, if daylight { Mode::Light } else { Mode::Dark });
    }
    appearance
}

pub fn saved_theme(mode: Mode) -> Theme {
    path("appearance.json").map_or_else(
        || Theme::from_key(mode, ""),
        |path| saved_theme_at(&path, mode),
    )
}

fn saved_theme_at(path: &Path, mode: Mode) -> Theme {
    fs::read(path)
        .ok()
        .and_then(|bytes| parse_appearance_settings(&bytes))
        .map_or_else(
            || Theme::from_key(mode, ""),
            |settings| theme_for_mode(&settings, mode),
        )
}

pub fn set_appearance(appearance: Appearance) -> io::Result<()> {
    let path = path("appearance.json").ok_or_else(missing_config)?;
    set_appearance_at(&path, appearance)
}

pub fn update_appearance(change: impl FnOnce(&mut Appearance) -> io::Result<()>) -> io::Result<()> {
    let file = path("appearance.json").ok_or_else(missing_config)?;
    update_appearance_at(&file, change)
}

fn set_appearance_at(path: &Path, appearance: Appearance) -> io::Result<()> {
    update_appearance_at(path, |current| {
        *current = appearance;
        Ok(())
    })
}

fn update_appearance_at(
    path: &Path,
    change: impl FnOnce(&mut Appearance) -> io::Result<()>,
) -> io::Result<()> {
    let dir = path.parent().expect("preferences have a parent directory");
    fs::create_dir_all(dir)?;
    // Preserve the latest inactive palette across concurrent appearance saves.
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("appearance.lock"))?;
    lock.lock()?;
    let previous = match fs::read(path) {
        Ok(bytes) => parse_appearance_settings(&bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let mut appearance = previous
        .as_ref()
        .map_or_else(Appearance::default, appearance_from_settings);
    change(&mut appearance)?;
    let palette_key = |mode| {
        if appearance.theme.mode == mode {
            appearance.theme.key()
        } else if let Some(settings) = &previous {
            theme_for_mode(settings, mode).key()
        } else {
            Theme::from_key(mode, "").key()
        }
    };
    let effects = match appearance.effects {
        Effects::Full => "full",
        Effects::Balanced => "balanced",
        Effects::Reduced => "reduced",
    };
    let settings = json!({
        "version": 1,
        "effects": effects,
        "mode": appearance.theme.mode.key(),
        "palette": appearance.theme.key(),
        "dark_palette": palette_key(Mode::Dark),
        "light_palette": palette_key(Mode::Light),
        "color_schedule": appearance.color_schedule,
        "reduce_transparency": appearance.reduce_transparency,
        "reduce_motion": appearance.reduce_motion,
        "desktop_scale": appearance.desktop_scale,
        "pointer_speed": appearance.pointer_speed,
        "text_size": appearance.text_size.percent(),
        "desktop_wallpaper": appearance.desktop_wallpaper.key(),
        "wallpaper_motion": appearance.wallpaper_motion.key(),
        "lock_wallpaper": appearance.lock_wallpaper.key(),
        "lock_clock": appearance.lock_clock.key(),
        "lock_clock_placement": appearance.lock_clock_placement.key(),
        "lock_date": appearance.lock_date,
        "lock_battery": appearance.lock_battery,
        "aod_timing": {
            "glance_seconds": appearance.aod_timing.glance_seconds,
            "start_hour": appearance.aod_timing.hours.map(|(start, _)| start),
            "end_hour": appearance.aod_timing.hours.map(|(_, end)| end),
        },
        "aod_pixel_shift": appearance.aod_pixel_shift,
        "clock_12_hour": appearance.clock_12_hour,
        "clock_seconds": appearance.clock_seconds,
        "clock_date": appearance.clock_date,
        "battery_position": appearance.battery_position.key(),
        "aod": match appearance.aod {
            Aod::Off => "off",
            Aod::Classic => "classic",
            Aod::Wallpaper => "wallpaper",
        },
    });
    write_atomic(path, |file| writeln!(file, "{settings}"))
}

fn parse_appearance_settings(bytes: &[u8]) -> Option<Value> {
    let settings: Value = serde_json::from_slice(bytes).ok()?;
    (settings["version"].as_u64() == Some(1)).then_some(settings)
}

fn appearance_mode(settings: &Value) -> Mode {
    if settings["mode"] == "light" {
        Mode::Light
    } else {
        Mode::Dark
    }
}

fn theme_for_mode(settings: &Value, mode: Mode) -> Theme {
    let mode_palette = match mode {
        Mode::Dark => "dark_palette",
        Mode::Light => "light_palette",
    };
    // Version 1 stores the active palette in `palette`, even if no mode-specific key exists.
    let active_palette = (appearance_mode(settings) == mode)
        .then(|| settings["palette"].as_str())
        .flatten();
    let key = active_palette.or_else(|| settings[mode_palette].as_str());
    Theme::from_key(mode, key.unwrap_or_default())
}

fn parse_appearance(bytes: &[u8]) -> Appearance {
    let Some(settings) = parse_appearance_settings(bytes) else {
        return Appearance::default();
    };
    appearance_from_settings(&settings)
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum BatteryPosition {
    #[default]
    Right,
    Left,
    Hidden,
}

impl BatteryPosition {
    pub const ALL: [Self; 3] = [Self::Right, Self::Left, Self::Hidden];
    fn key(self) -> &'static str {
        match self {
            Self::Right => "right",
            Self::Left => "left",
            Self::Hidden => "hidden",
        }
    }
}

pub const DESKTOP_SCALES: [u16; 7] = [100, 110, 125, 135, 150, 175, 200];
pub const POINTER_SPEEDS: [u16; 7] = [50, 75, 100, 115, 130, 150, 200];

fn choice(settings: &Value, key: &str, allowed: &[u16], fallback: u16) -> u16 {
    settings[key]
        .as_u64()
        .and_then(|n| u16::try_from(n).ok())
        .filter(|n| allowed.contains(n))
        .unwrap_or(fallback)
}

impl Appearance {
    pub fn font_percent(self) -> u32 {
        u32::from(self.desktop_scale) * self.text_size.percent() / 100
    }
}

fn appearance_from_settings(settings: &Value) -> Appearance {
    Appearance {
        theme: theme_for_mode(settings, appearance_mode(settings)),
        color_schedule: settings["color_schedule"]
            .as_array()
            .filter(|values| values.len() == 2)
            .and_then(|values| values[0].as_u64().zip(values[1].as_u64()))
            .filter(|&(light, dark)| light < 24 && dark < 24 && light != dark)
            .map(|(light, dark)| (light as u8, dark as u8)),
        effects: match settings["effects"].as_str() {
            Some("full") => Effects::Full,
            Some("reduced") => Effects::Reduced,
            _ => Effects::Balanced,
        },
        reduce_transparency: settings["reduce_transparency"]
            .as_bool()
            .unwrap_or_default(),
        reduce_motion: settings["reduce_motion"].as_bool().unwrap_or_default(),
        desktop_scale: choice(settings, "desktop_scale", &DESKTOP_SCALES, 125),
        pointer_speed: choice(settings, "pointer_speed", &POINTER_SPEEDS, 115),
        text_size: match settings["text_size"].as_u64() {
            Some(125) => TextSize::Large,
            Some(150) => TextSize::ExtraLarge,
            _ => TextSize::Default,
        },
        desktop_wallpaper: WallpaperChoice::parse(settings["desktop_wallpaper"].as_str()),
        wallpaper_motion: WallpaperMotion::ALL
            .into_iter()
            .find(|motion| settings["wallpaper_motion"] == motion.key())
            .unwrap_or_default(),
        lock_wallpaper: WallpaperChoice::parse(settings["lock_wallpaper"].as_str()),
        lock_clock: LockClock::ALL
            .into_iter()
            .find(|clock| Some(clock.key()) == settings["lock_clock"].as_str())
            .unwrap_or_default(),
        lock_clock_placement: LockClockPlacement::ALL
            .into_iter()
            .find(|placement| settings["lock_clock_placement"] == placement.key())
            .unwrap_or_default(),
        lock_date: settings["lock_date"].as_bool().unwrap_or(true),
        lock_battery: settings["lock_battery"].as_bool().unwrap_or(true),
        aod_timing: AodTiming::from_settings(settings),
        aod_pixel_shift: settings["aod_pixel_shift"].as_bool().unwrap_or(true),
        clock_12_hour: settings["clock_12_hour"].as_bool().unwrap_or(false),
        clock_seconds: settings["clock_seconds"].as_bool().unwrap_or(false),
        battery_position: BatteryPosition::ALL
            .into_iter()
            .find(|pos| Some(pos.key()) == settings["battery_position"].as_str())
            .unwrap_or_default(),
        clock_date: settings["clock_date"].as_bool().unwrap_or(true),
        aod: match settings["aod"].as_str() {
            Some("off") => Aod::Off,
            Some("classic") => Aod::Classic,
            _ => Aod::Wallpaper,
        },
    }
}

fn missing_config() -> io::Error {
    io::Error::other("No configuration directory found")
}

fn write_atomic(
    path: &Path,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    let dir = path.parent().expect("preferences have a parent directory");
    fs::create_dir_all(dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    write(temp.as_file_mut())?;
    temp.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_pins_keep_order_and_ignore_duplicates_and_invalid_entries() {
        let pins = parse_dock_pins(
            br#"{"version":1,"apps":[
            {"id":"org.vantage.Settings.desktop","icon":"relative.png"},
            {"id":"org.vantage.Settings.desktop"},
            {"id":"../invalid.desktop"},
            {"id":"thunar.desktop"},
            {"id":"org.example.App.desktop","icon":"/usr/share/icon.svg"}
        ]}"#,
        );
        assert_eq!(
            pins,
            [
                DockPin {
                    id: SETTINGS_APP_ID.into(),
                    icon: None
                },
                DockPin {
                    id: "org.example.App.desktop".into(),
                    icon: Some("/usr/share/icon.svg".into())
                },
            ]
        );
    }

    #[test]
    fn scaling_and_pointer_preferences_are_bounded() {
        let value = parse_appearance(
            br#"{"version":1,"desktop_scale":150,"pointer_speed":75,"text_size":125}"#,
        );
        assert_eq!(value.font_percent(), 187);
        assert_eq!(value.pointer_speed, 75);
        let bad = parse_appearance(br#"{"version":1,"desktop_scale":0,"pointer_speed":-50}"#);
        assert_eq!(bad, Appearance::default());
    }

    #[test]
    fn valid_preferences_preserve_independent_settings() {
        assert_eq!(
            parse_appearance(
                br#"{"version":1,"effects":"full","reduce_motion":true,"text_size":125}"#
            ),
            Appearance {
                effects: Effects::Full,
                reduce_motion: true,
                text_size: TextSize::Large,
                ..Appearance::default()
            }
        );
    }

    #[test]
    fn invalid_fields_fall_back_without_discarding_valid_fields() {
        assert_eq!(
            parse_appearance(
                br#"{"version":1,"effects":"unknown","reduce_motion":"yes","reduce_transparency":true,"text_size":120}"#
            ),
            Appearance {
                reduce_transparency: true,
                ..Appearance::default()
            }
        );
        assert_eq!(
            parse_appearance(br#"{"version":2,"effects":"full"}"#),
            Appearance::default()
        );
        assert_eq!(parse_appearance(b"{"), Appearance::default());
    }

    #[test]
    fn dock_reorder_preserves_pin_identity_and_rejects_unknown_targets() {
        let mut pins: Vec<_> = ["a.desktop", "b.desktop", "c.desktop"]
            .into_iter()
            .map(|id| DockPin {
                id: id.into(),
                icon: None,
            })
            .collect();
        assert!(move_pin(&mut pins, "a.desktop", "c.desktop"));
        assert_eq!(
            pins.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            ["b.desktop", "c.desktop", "a.desktop"]
        );
        assert!(!move_pin(&mut pins, "a.desktop", "other.desktop"));
        assert!(move_pin(&mut pins, "a.desktop", "b.desktop"));
        assert_eq!(
            pins.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            ["a.desktop", "b.desktop", "c.desktop"]
        );
    }

    #[test]
    fn pixel_shift_defaults_on_and_respects_explicit_off() {
        assert!(Appearance::default().aod_pixel_shift);
        assert!(parse_appearance(br#"{"version":1}"#).aod_pixel_shift);
        assert!(parse_appearance(br#"{"version":1,"aod_pixel_shift":"bad"}"#).aod_pixel_shift);
        assert!(!parse_appearance(br#"{"version":1,"aod_pixel_shift":false}"#).aod_pixel_shift);
        assert!(parse_appearance(br#"{"version":1,"aod_pixel_shift":true}"#).aod_pixel_shift);
    }

    #[test]
    fn mode_and_palette_fall_back_independently_of_effects() {
        let value = parse_appearance(
            br#"{"version":1,"mode":"light","palette":"sage","reduce_transparency":true}"#,
        );
        assert_eq!(value.theme.key(), "opal");
        assert!(value.reduce_transparency);
        assert_eq!(
            parse_appearance(br#"{"version":1,"mode":"light","palette":"midnight"}"#).theme,
            Theme::from_key(Mode::Light, "opal")
        );
    }

    #[test]
    fn legacy_active_dark_palette_is_retained_on_first_switch_to_light() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("appearance.json");
        fs::write(
            &path,
            br#"{"version":1,"mode":"dark","palette":"amethyst","effects":"full"}"#,
        )?;

        let mut current = parse_appearance(&fs::read(&path)?);
        assert_eq!(current.theme.key(), "purple");
        assert_eq!(saved_theme_at(&path, Mode::Dark), current.theme);
        current.theme = saved_theme_at(&path, Mode::Light);
        assert_eq!(current.theme, Theme::light(0));
        set_appearance_at(&path, current)?;

        assert_eq!(parse_appearance(&fs::read(&path)?), current);
        assert_eq!(saved_theme_at(&path, Mode::Dark).key(), "purple");
        Ok(())
    }

    #[test]
    fn legacy_opal_and_independent_palette_choices_survive_mode_switches() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("appearance.json");
        fs::write(
            &path,
            br#"{"version":1,"mode":"light","palette":"opal","dark_palette":"evergreen"}"#,
        )?;

        let mut current = parse_appearance(&fs::read(&path)?);
        assert_eq!(current.theme, Theme::light(0));
        current.theme = saved_theme_at(&path, Mode::Dark);
        assert_eq!(current.theme.key(), "green");
        set_appearance_at(&path, current)?;
        assert_eq!(saved_theme_at(&path, Mode::Light), Theme::light(0));

        let light = Theme::from_key(Mode::Light, "lilac");
        let dark = Theme::from_key(Mode::Dark, "burgundy");
        for theme in [light, dark, light, dark] {
            current.theme = theme;
            set_appearance_at(&path, current)?;
            assert_eq!(parse_appearance(&fs::read(&path)?), current);
            assert_eq!(saved_theme_at(&path, theme.mode), theme);
        }

        let settings = parse_appearance_settings(&fs::read(&path)?).unwrap();
        assert_eq!(settings["palette"], "burgundy");
        assert_eq!(settings["dark_palette"], "burgundy");
        assert_eq!(settings["light_palette"], "lilac");
        assert_eq!(saved_theme_at(&path, Mode::Light), light);
        assert_eq!(saved_theme_at(&path, Mode::Dark), dark);
        Ok(())
    }

    #[test]
    fn missing_active_palette_uses_its_mode_specific_key() {
        let current = parse_appearance(
            br#"{"version":1,"mode":"light","palette":false,"dark_palette":"teal","light_palette":"mist"}"#,
        );
        assert_eq!(current.theme, Theme::from_key(Mode::Light, "mist"));
    }

    #[test]
    fn wallpaper_choices_are_independent_of_each_other_and_color_mode() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("appearance.json");
        let mut current = parse_appearance(
            br#"{"version":1,"desktop_wallpaper":"unrecognized","lock_wallpaper":"contours","lock_clock":"compact"}"#,
        );
        assert_eq!(current.desktop_wallpaper, WallpaperChoice::Palette);
        assert_eq!(current.lock_wallpaper, WallpaperChoice::Contours);
        assert_eq!(current.lock_clock, LockClock::Compact);
        current.desktop_wallpaper = WallpaperChoice::Opal;
        current.theme = Theme::light(0);
        set_appearance_at(&path, current)?;
        assert_eq!(parse_appearance(&fs::read(path)?), current);
        Ok(())
    }

    #[test]
    fn personal_preset_round_trips_and_preserves_accessibility() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("personal-preset.json");
        let preset = AppearancePreset {
            theme: Theme::light(3),
            desktop: WallpaperChoice::Opal,
            lock: WallpaperChoice::Contours,
            clock: LockClock::Compact,
        };
        save_personal_preset_at(&path, preset)?;
        let restored = parse_personal_preset(&fs::read(path)?).unwrap();
        assert_eq!(restored, preset);
        let mut appearance = Appearance {
            reduce_motion: true,
            text_size: TextSize::ExtraLarge,
            ..Appearance::default()
        };
        restored.apply(&mut appearance);
        assert_eq!(AppearancePreset::from(appearance), preset);
        assert!(appearance.reduce_motion);
        assert_eq!(appearance.text_size, TextSize::ExtraLarge);
        assert!(parse_personal_preset(br#"{"version":2}"#).is_none());
        Ok(())
    }
}
