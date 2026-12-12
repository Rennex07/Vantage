use std::{
    fs::File,
    io::{self, Read},
    path::Path,
};

use serde_json::{Map, Value, json};

use super::{AppearancePreset, LockClock, Mode, Theme, WallpaperChoice, wallpaper_asset};

const MAX_ASSET: usize = 8 * 1024 * 1024;
const MAX_BYTES: u64 = (4 * MAX_ASSET + 4096) as u64;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ThemeParts {
    pub theme: Option<Theme>,
    pub desktop: Option<WallpaperChoice>,
    pub lock: Option<WallpaperChoice>,
    pub clock: Option<LockClock>,
}

impl ThemeParts {
    pub fn from_preset(preset: AppearancePreset, [theme, desktop, lock, clock]: [bool; 4]) -> Self {
        Self {
            theme: theme.then_some(preset.theme),
            desktop: desktop.then_some(preset.desktop),
            lock: lock.then_some(preset.lock),
            clock: clock.then_some(preset.clock),
        }
    }

    pub fn matching(self, preset: AppearancePreset) -> Self {
        Self::from_preset(preset, self.available())
    }

    pub fn available(self) -> [bool; 4] {
        [
            self.theme.is_some(),
            self.desktop.is_some(),
            self.lock.is_some(),
            self.clock.is_some(),
        ]
    }

    pub fn selected(self, [theme, desktop, lock, clock]: [bool; 4]) -> Self {
        Self {
            theme: self.theme.filter(|_| theme),
            desktop: self.desktop.filter(|_| desktop),
            lock: self.lock.filter(|_| lock),
            clock: self.clock.filter(|_| clock),
        }
    }

    pub fn merge(self, preset: AppearancePreset) -> AppearancePreset {
        AppearancePreset {
            theme: self.theme.unwrap_or(preset.theme),
            desktop: self.desktop.unwrap_or(preset.desktop),
            lock: self.lock.unwrap_or(preset.lock),
            clock: self.clock.unwrap_or(preset.clock),
        }
    }

    pub fn encode(self) -> io::Result<Vec<u8>> {
        if self == Self::default() {
            return Err(invalid("Select at least one theme component."));
        }
        let mut file = Map::from_iter([("vantage-theme".to_owned(), json!(1))]);
        if let Some(theme) = self.theme {
            file.insert(
                "color".into(),
                json!({"mode": theme.mode.key(), "palette": theme.key()}),
            );
        }
        if let Some(wallpaper) = self.desktop {
            file.insert("desktop_wallpaper".into(), encode_wallpaper(wallpaper)?);
        }
        if let Some(wallpaper) = self.lock {
            file.insert("lock_wallpaper".into(), encode_wallpaper(wallpaper)?);
        }
        if let Some(clock) = self.clock {
            file.insert("lock_clock".into(), json!(clock.key()));
        }
        let mut data = serde_json::to_vec_pretty(&file).map_err(io::Error::other)?;
        data.push(b'\n');
        Ok(data)
    }

    pub fn read(path: &Path) -> io::Result<Self> {
        if !std::fs::metadata(path)?.is_file() {
            return Err(invalid("Choose a regular Vantage theme file."));
        }
        let mut data = Vec::new();
        File::open(path)?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut data)?;
        if data.len() as u64 > MAX_BYTES {
            return Err(invalid("The theme file is too large."));
        }
        let file: Map<String, Value> = serde_json::from_slice(&data)
            .map_err(|_| invalid("The file must contain a Vantage theme."))?;
        if file.get("vantage-theme").and_then(Value::as_u64) != Some(1) {
            return Err(invalid("This Vantage theme version is unsupported."));
        }
        let mut parts = Self::default();
        let mut custom = [None, None];
        for (key, value) in file {
            match key.as_str() {
                "vantage-theme" => (),
                "color" => {
                    let mode = match value["mode"].as_str() {
                        Some("dark") => Mode::Dark,
                        Some("light") => Mode::Light,
                        _ => return Err(invalid("Unknown color mode.")),
                    };
                    let palette = value["palette"].as_str().unwrap_or_default();
                    let theme = Theme::from_key(mode, palette);
                    if theme.key() != palette
                        || value.as_object().is_none_or(|value| value.len() != 2)
                    {
                        return Err(invalid("Unknown color palette."));
                    }
                    parts.theme = Some(theme);
                }
                "desktop_wallpaper" | "lock_wallpaper" => {
                    let desktop = key == "desktop_wallpaper";
                    if let Some(object) = value.as_object().filter(|object| object.len() == 1) {
                        let data = object
                            .get("png")
                            .and_then(Value::as_str)
                            .ok_or_else(|| invalid("A custom wallpaper must contain PNG data."))?;
                        custom[usize::from(!desktop)] = Some(decode_wallpaper(data)?);
                    } else {
                        let wallpaper = WallpaperChoice::ALL
                            .into_iter()
                            .find(|item| value.as_str().is_some_and(|value| item.key() == value))
                            .ok_or_else(|| invalid("Unknown wallpaper."))?;
                        if desktop {
                            parts.desktop = Some(wallpaper);
                        } else {
                            parts.lock = Some(wallpaper);
                        }
                    }
                }
                "lock_clock" => {
                    parts.clock = Some(
                        LockClock::ALL
                            .into_iter()
                            .find(|item| value == item.key())
                            .ok_or_else(|| invalid("Unknown lock clock face."))?,
                    );
                }
                _ => return Err(invalid("The file contains an unknown theme component.")),
            }
        }
        let [desktop, lock] = custom;
        if let Some(image) = desktop {
            parts.desktop = Some(WallpaperChoice::Custom(wallpaper_asset::save(&image)?));
        }
        if let Some(image) = lock {
            parts.lock = Some(WallpaperChoice::Custom(wallpaper_asset::save(&image)?));
        }
        if parts == Self::default() {
            return Err(invalid("The file has no theme components."));
        }
        Ok(parts)
    }
}

fn encode_wallpaper(wallpaper: WallpaperChoice) -> io::Result<Value> {
    let WallpaperChoice::Custom(id) = wallpaper else {
        return Ok(json!(wallpaper.key()));
    };
    let bytes = id.bytes()?;
    if bytes.len() > MAX_ASSET {
        return Err(invalid(
            "Each shared wallpaper PNG must be 8 MiB or smaller.",
        ));
    }
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let hex = bytes
        .into_iter()
        .flat_map(|byte| [HEX[(byte >> 4) as usize], HEX[(byte & 15) as usize]])
        .collect::<Vec<_>>();
    Ok(json!({ "png": String::from_utf8(hex).expect("hex digits are ASCII") }))
}

fn decode_wallpaper(data: &str) -> io::Result<image::DynamicImage> {
    if data.len() > MAX_ASSET * 2 || !data.len().is_multiple_of(2) {
        return Err(invalid(
            "The embedded wallpaper is invalid or exceeds 8 MiB.",
        ));
    }
    let digit = |byte| {
        char::from(byte)
            .to_digit(16)
            .map(|value| value as u8)
            .ok_or_else(|| invalid("The embedded wallpaper has invalid data."))
    };
    let bytes = data
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| Ok(digit(pair[0])? << 4 | digit(pair[1])?))
        .collect::<io::Result<Vec<_>>>()?;
    wallpaper_asset::decode_png(&bytes)
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
