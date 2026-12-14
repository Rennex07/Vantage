use std::{
    fs,
    io::{self, Write},
};

use serde_json::{Value, json};

use super::{missing_config, path, write_atomic};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ControlTile {
    Volume,
    Brightness,
    Network,
    Bluetooth,
    Sound,
    DoNotDisturb,
    BatterySaver,
    Settings,
    Power,
    MoreControls,
}

impl ControlTile {
    pub const ALL: [Self; 10] = [
        Self::Volume,
        Self::Brightness,
        Self::Network,
        Self::Bluetooth,
        Self::Sound,
        Self::DoNotDisturb,
        Self::BatterySaver,
        Self::Settings,
        Self::Power,
        Self::MoreControls,
    ];

    fn key(self) -> &'static str {
        match self {
            Self::Volume => "volume",
            Self::Brightness => "brightness",
            Self::Network => "network",
            Self::Bluetooth => "bluetooth",
            Self::Sound => "sound",
            Self::DoNotDisturb => "do-not-disturb",
            Self::BatterySaver => "battery-saver",
            Self::Settings => "settings",
            Self::Power => "power",
            Self::MoreControls => "more-controls",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Volume => "Volume",
            Self::Brightness => "Brightness",
            Self::Network => "Network & Wi-Fi",
            Self::Bluetooth => "Bluetooth",
            Self::Sound => "Audio output",
            Self::DoNotDisturb => "Do Not Disturb",
            Self::BatterySaver => "Battery saver",
            Self::Settings => "Settings",
            Self::Power => "Power",
            Self::MoreControls => "More controls",
        }
    }

    pub fn required(self) -> bool {
        matches!(self, Self::Settings | Self::Power)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HotCorner {
    #[default]
    Off,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl HotCorner {
    pub const ALL: [Self; 5] = [
        Self::Off,
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
    ];
    pub const LABELS: [&str; 5] = [
        "Off",
        "Top left",
        "Top right",
        "Bottom left",
        "Bottom right",
    ];

    fn key(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::TopLeft => "top-left",
            Self::TopRight => "top-right",
            Self::BottomLeft => "bottom-left",
            Self::BottomRight => "bottom-right",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DockAlignment {
    Left,
    #[default]
    Center,
    Right,
}

impl DockAlignment {
    pub const ALL: [Self; 3] = [Self::Left, Self::Center, Self::Right];
    pub const LABELS: [&str; 3] = ["Left", "Center", "Right"];

    fn key(self) -> &'static str {
        Self::LABELS[Self::ALL
            .iter()
            .position(|&value| value == self)
            .unwrap_or(1)]
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DockSize {
    Compact,
    #[default]
    Standard,
    Large,
}

impl DockSize {
    pub const ALL: [Self; 3] = [Self::Compact, Self::Standard, Self::Large];
    pub const LABELS: [&str; 3] = ["Compact", "Standard", "Large"];

    pub fn scale(self) -> f64 {
        match self {
            Self::Compact => 0.82,
            Self::Standard => 1.0,
            Self::Large => 1.18,
        }
    }

    fn key(self) -> &'static str {
        Self::LABELS[Self::ALL
            .iter()
            .position(|&value| value == self)
            .unwrap_or(1)]
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DesktopControls {
    pub tiles: [(ControlTile, bool); ControlTile::ALL.len()],
    pub overview_corner: HotCorner,
    pub workspace_swipe: bool,
    pub overview_pinch: bool,
    pub panel_swipe: bool,
    pub dock_alignment: DockAlignment,
    pub auto_hide: bool,
    pub compact_tray: bool,
    pub dock_size: DockSize,
}

impl Default for DesktopControls {
    fn default() -> Self {
        Self {
            tiles: ControlTile::ALL.map(|tile| (tile, true)),
            overview_corner: HotCorner::Off,
            workspace_swipe: true,
            overview_pinch: true,
            panel_swipe: true,
            dock_alignment: DockAlignment::Center,
            auto_hide: false,
            compact_tray: false,
            dock_size: DockSize::Standard,
        }
    }
}

pub fn desktop_controls() -> DesktopControls {
    path("desktop-controls.json")
        .and_then(|file| fs::read(file).ok())
        .map_or_else(DesktopControls::default, |bytes| parse(&bytes))
}

pub fn set_desktop_controls(controls: &DesktopControls) -> io::Result<()> {
    let file = path("desktop-controls.json").ok_or_else(missing_config)?;
    let tiles: Vec<_> = controls
        .tiles
        .iter()
        .map(|(tile, visible)| json!({ "id": tile.key(), "visible": *visible || tile.required() }))
        .collect();
    let settings = json!({
        "version": 1,
        "tiles": tiles,
        "overview_corner": controls.overview_corner.key(),
        "workspace_swipe": controls.workspace_swipe,
        "overview_pinch": controls.overview_pinch,
        "panel_swipe": controls.panel_swipe,
        "dock_alignment": controls.dock_alignment.key(),
        "compact_tray":controls.compact_tray,
        "auto_hide":controls.auto_hide,
        "dock_size": controls.dock_size.key(),
    });
    write_atomic(&file, |file| writeln!(file, "{settings}"))
}

fn parse(bytes: &[u8]) -> DesktopControls {
    let mut controls = DesktopControls::default();
    let Ok(settings) = serde_json::from_slice::<Value>(bytes) else {
        return controls;
    };
    if settings["version"] != 1 {
        return controls;
    }
    let mut ordered = Vec::with_capacity(ControlTile::ALL.len());
    for row in settings["tiles"].as_array().into_iter().flatten() {
        let Some(tile) = ControlTile::ALL
            .into_iter()
            .find(|tile| row["id"] == tile.key())
        else {
            continue;
        };
        if !ordered.iter().any(|(entry, _)| *entry == tile) {
            ordered.push((
                tile,
                tile.required() || row["visible"].as_bool().unwrap_or(true),
            ));
        }
        if ordered.len() == ControlTile::ALL.len() {
            break;
        }
    }
    for tile in ControlTile::ALL {
        if !ordered.iter().any(|(entry, _)| *entry == tile) {
            ordered.push((tile, true));
        }
    }
    controls.tiles.copy_from_slice(&ordered);
    controls.overview_corner = HotCorner::ALL
        .into_iter()
        .find(|corner| settings["overview_corner"] == corner.key())
        .unwrap_or_default();
    controls.workspace_swipe = settings["workspace_swipe"].as_bool().unwrap_or(true);
    controls.overview_pinch = settings["overview_pinch"].as_bool().unwrap_or(true);
    controls.panel_swipe = settings["panel_swipe"].as_bool().unwrap_or(true);
    controls.dock_alignment = DockAlignment::ALL
        .into_iter()
        .find(|value| settings["dock_alignment"] == value.key())
        .unwrap_or_default();
    controls.compact_tray = settings["compact_tray"].as_bool().unwrap_or(false);
    controls.auto_hide = settings["auto_hide"].as_bool().unwrap_or(false);
    controls.dock_size = DockSize::ALL
        .into_iter()
        .find(|value| settings["dock_size"] == value.key())
        .unwrap_or_default();
    controls
}

#[cfg(test)]
mod taskbar_tests {
    use super::*;
    #[test]
    fn old_preferences_keep_the_taskbar_visible() {
        let old = parse(br#"{"version":1,"dock_alignment":"Left","dock_size":"Large"}"#);
        assert_eq!(old.dock_alignment, DockAlignment::Left);
        assert_eq!(old.dock_size, DockSize::Large);
        assert!(!old.auto_hide && !old.compact_tray);
        let hidden = parse(br#"{"version":1,"auto_hide":true,"compact_tray":true}"#);
        assert!(hidden.auto_hide && hidden.compact_tray);
    }
}
