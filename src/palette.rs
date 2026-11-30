pub type Color = (f64, f64, f64);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Mode {
    #[default]
    Dark,
    Light,
}

impl Mode {
    pub fn key(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

pub struct DarkColor {
    pub key: &'static str,
    pub name: &'static str,
    accent: u32,
    tint: u32,
}

const fn preset(key: &'static str, name: &'static str, accent: u32, tint: u32) -> DarkColor {
    DarkColor {
        key,
        name,
        accent,
        tint,
    }
}

pub const DARK_COLORS: [DarkColor; 7] = [
    preset("navy-blue", "Navy Blue", 0x92baf7, 0x355dc2),
    preset("purple", "Purple", 0xc9a2f6, 0x963ed8),
    preset("green", "Green", 0x8bd9a5, 0x289c56),
    preset("teal", "Teal", 0x7bd4d0, 0x269d9d),
    preset("burgundy", "Burgundy", 0xf3a1b7, 0xaf3361),
    preset("amber", "Amber", 0xf3c47f, 0xbc692b),
    preset("charcoal", "Charcoal", 0xc3c7cf, 0x747982),
];

/// Light presets in index order, with legacy Opal first as the default.
pub const LIGHT_COLORS: [DarkColor; 6] = [
    preset("opal", "Opal", 0x795132, 0xb99b7b),
    preset("porcelain", "Porcelain", 0x49535f, 0xa9afb6),
    preset("mist", "Mist", 0x365779, 0x9fb7cc),
    preset("celadon", "Celadon", 0x3c5e50, 0xa7bbad),
    preset("lilac", "Lilac", 0x624c75, 0xb8aac6),
    preset("rose", "Rose", 0x754b55, 0xc6a7ab),
];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Theme {
    pub mode: Mode,
    dark_index: usize,
    light_index: usize,
}

impl Theme {
    pub fn from_key(mode: Mode, key: &str) -> Self {
        if mode == Mode::Light {
            let index = LIGHT_COLORS.iter().position(|preset| preset.key == key);
            return Self::light(index.unwrap_or_default());
        }
        // Preserve the closest color from version 1 appearance files.
        let key = match key {
            "obsidian" => "charcoal",
            "deep-ocean" | "aurora" => "teal",
            "evergreen" => "green",
            "amethyst" | "mulberry" => "purple",
            "rosewood" => "burgundy",
            "ember" | "brass" | "espresso" => "amber",
            _ => key,
        };
        let dark_index = DARK_COLORS
            .iter()
            .position(|preset| preset.key == key)
            .unwrap_or(0);
        Self::dark(dark_index)
    }

    pub fn dark(index: usize) -> Self {
        Self {
            mode: Mode::Dark,
            dark_index: index.min(DARK_COLORS.len() - 1),
            ..Self::default()
        }
    }

    /// Selects a light preset, clamping out-of-range indices to the last preset.
    pub fn light(index: usize) -> Self {
        Self {
            mode: Mode::Light,
            light_index: index.min(LIGHT_COLORS.len() - 1),
            ..Self::default()
        }
    }

    pub fn dark_index(self) -> usize {
        self.dark_index
    }

    /// Returns the index in [`LIGHT_COLORS`].
    pub fn light_index(self) -> usize {
        self.light_index
    }

    pub fn key(self) -> &'static str {
        match self.mode {
            Mode::Dark => DARK_COLORS[self.dark_index].key,
            Mode::Light => LIGHT_COLORS[self.light_index].key,
        }
    }

    pub fn dark_tint(self) -> Color {
        rgb(DARK_COLORS[self.dark_index].tint)
    }

    /// Returns the light preset's normalized RGB tint.
    pub fn light_tint(self) -> Color {
        rgb(LIGHT_COLORS[self.light_index].tint)
    }

    /// Premultiplied palette-aware overview scrim. Light themes keep
    /// a bright background; dark themes retain their chosen hue.
    pub fn overview_scrim(self, strength: f32) -> [f32; 4] {
        // Do not let the underlying wallpaper dominate the overview hue.
        let color = match self.mode {
            Mode::Dark => mix(self.colors().base, self.dark_tint(), 0.30),
            Mode::Light => mix(self.colors().base, self.light_tint(), 0.16),
        };
        let a = strength.clamp(0.0, 1.0);
        [
            color.0 as f32 * a,
            color.1 as f32 * a,
            color.2 as f32 * a,
            a,
        ]
    }

    pub fn colors(self) -> Palette {
        match self.mode {
            Mode::Dark => {
                let tint = self.dark_tint();
                let accent = rgb(DARK_COLORS[self.dark_index].accent);
                Palette {
                    base: mix(rgb(0x101113), tint, 0.03),
                    surface: mix(rgb(0x1a1b1e), tint, 0.05),
                    raised: mix(rgb(0x25262a), tint, 0.07),
                    selected: mix(rgb(0x303135), tint, 0.12),
                    text: mix(rgb(0xffffff), accent, 0.08),
                    muted: mix(rgb(0xd3d2d4), accent, 0.12),
                    accent,
                    warning: rgb(0xe6b97c),
                }
            }
            Mode::Light if self.light_index == 0 => Palette {
                base: rgb(0xeee9e0),
                surface: rgb(0xf6f2eb),
                raised: rgb(0xe8dfd1),
                selected: rgb(0xe1d1bb),
                text: rgb(0x2d251e),
                muted: rgb(0x5e4c3c),
                accent: rgb(LIGHT_COLORS[0].accent),
                warning: rgb(0x8b3e24),
            },
            Mode::Light => {
                let tint = self.light_tint();
                Palette {
                    base: mix(rgb(0xf2f3f4), tint, 0.08),
                    surface: mix(rgb(0xfafbfc), tint, 0.04),
                    raised: mix(rgb(0xe9ebed), tint, 0.13),
                    selected: mix(rgb(0xe1e4e7), tint, 0.24),
                    text: rgb(0x24272b),
                    muted: rgb(0x515861),
                    accent: rgb(LIGHT_COLORS[self.light_index].accent),
                    warning: rgb(0x8b3e24),
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub base: Color,
    pub surface: Color,
    pub raised: Color,
    pub selected: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub warning: Color,
}

fn rgb(value: u32) -> Color {
    let channel = |shift: u32| f64::from((value >> shift) & 255) / 255.0;
    (channel(16), channel(8), channel(0))
}

pub fn mix(a: Color, b: Color, t: f64) -> Color {
    (
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
    )
}

pub fn hex((r, g, b): Color) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        (255.0 * r).round() as u8,
        (255.0 * g).round() as u8,
        (255.0 * b).round() as u8
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overview_scrim_tracks_theme_and_is_premultiplied() {
        for mode in [Mode::Dark, Mode::Light] {
            let count = if mode == Mode::Dark {
                DARK_COLORS.len()
            } else {
                LIGHT_COLORS.len()
            };
            let theme = |i| {
                if mode == Mode::Dark {
                    Theme::dark(i)
                } else {
                    Theme::light(i)
                }
            };
            let first = theme(0).overview_scrim(1.0);
            for i in 0..count {
                let t = theme(i);
                let full = t.overview_scrim(1.0);
                assert_eq!(t.overview_scrim(0.0), [0.0; 4]);
                assert!(full[..3].iter().all(|c| *c >= 0.0 && *c <= full[3]));
                assert_eq!(t.overview_scrim(0.5), full.map(|c| c * 0.5));
                if i != 0 {
                    assert_ne!(full, first);
                }
            }
        }
        assert!(Theme::light(2).overview_scrim(1.0)[0] > Theme::dark(2).overview_scrim(1.0)[0]);
    }

    #[test]
    fn text_and_controls_are_legible_across_all_presets() {
        fn luminance((r, g, b): Color) -> f64 {
            let linear = |c: f64| {
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
        }
        let contrast = |a, b| {
            let (a, b) = (luminance(a), luminance(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        let themes = (0..DARK_COLORS.len())
            .map(Theme::dark)
            .chain((0..LIGHT_COLORS.len()).map(Theme::light));
        for theme in themes {
            let colors = theme.colors();
            for (background, surface) in [
                ("base", colors.base),
                ("surface", colors.surface),
                ("raised", colors.raised),
                ("selected", colors.selected),
            ] {
                for (foreground, color) in [
                    ("text", colors.text),
                    ("muted", colors.muted),
                    ("accent", colors.accent),
                    ("warning", colors.warning),
                ] {
                    let ratio = contrast(color, surface);
                    assert!(
                        ratio >= 4.5,
                        "{}: {foreground} on {background} has contrast {ratio:.2}:1",
                        theme.key()
                    );
                }
            }
        }
    }

    #[test]
    fn light_presets_round_trip_by_index_and_key() {
        for (index, preset) in LIGHT_COLORS.iter().enumerate() {
            let theme = Theme::light(index);
            assert_eq!(theme.mode, Mode::Light);
            assert_eq!(theme.light_index(), index);
            assert_eq!(theme.key(), preset.key);
            assert_eq!(theme.light_tint(), rgb(preset.tint));
            assert_eq!(Theme::from_key(Mode::Light, preset.key), theme);
        }
        assert_eq!(
            Theme::light(usize::MAX).light_index(),
            LIGHT_COLORS.len() - 1
        );
    }

    #[test]
    fn existing_keys_select_their_closest_color() {
        assert_eq!(Theme::from_key(Mode::Dark, "blue-hour").key(), "navy-blue");
        assert_eq!(Theme::from_key(Mode::Dark, "amethyst").key(), "purple");
        assert_eq!(Theme::from_key(Mode::Dark, "evergreen").key(), "green");
        assert_eq!(Theme::from_key(Mode::Light, "sage").key(), "opal");
    }
}
