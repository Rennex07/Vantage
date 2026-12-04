#[cfg(not(feature = "native-vulkan"))]
use crate::render_backend::TextureProgram;
use crate::render_backend::{SceneError, SceneFrame, SceneRenderer, SceneTexture};
#[cfg(not(feature = "native-vulkan"))]
use smithay::backend::renderer::gles::{Uniform, UniformName, UniformType};
use std::{
    borrow::Cow,
    collections::HashMap,
    time::{Duration, Instant},
};

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{Bind, Frame, ImportMem, Offscreen, Renderer, Texture},
    },
    utils::{Buffer, Physical, Rectangle, Size, Transform},
};

use crate::{
    palette::{Color, Mode, Theme, mix},
    preferences::{
        WallpaperChoice,
        wallpaper_asset::{self, AssetId},
    },
    shell::timeline::{Ease, Transition},
};

#[derive(Clone, Copy, PartialEq)]
struct Grade {
    lift: Color,
    luma: Color,
    light: f64,
    light_tint: Color,
    light_strength: f64,
}

impl Grade {
    fn for_theme(theme: Theme) -> Self {
        let tint = theme.dark_tint();
        Self {
            lift: mix((0.007, 0.009, 0.010), tint, 0.072),
            luma: mix((0.20, 0.20, 0.20), tint, 0.86),
            light: f64::from(theme.mode == Mode::Light),
            light_tint: theme.light_tint(),
            light_strength: if theme.light_index() == 0 { 0.0 } else { 0.88 },
        }
    }

    fn blend(self, target: Self, amount: f64) -> Self {
        if amount >= 1.0 {
            return target;
        }
        Self {
            lift: mix(self.lift, target.lift, amount),
            luma: mix(self.luma, target.luma, amount),
            light: self.light + (target.light - self.light) * amount,
            light_tint: mix(self.light_tint, target.light_tint, amount),
            light_strength: self.light_strength
                + (target.light_strength - self.light_strength) * amount,
        }
    }

    #[cfg(not(feature = "native-vulkan"))]
    fn names() -> [UniformName<'static>; 2] {
        [
            UniformName::new("tone_lift", UniformType::_3f),
            UniformName::new("tone_luma", UniformType::_3f),
        ]
    }

    #[cfg(not(feature = "native-vulkan"))]
    fn uniforms(self) -> [Uniform<'static>; 2] {
        [
            Uniform::new(
                "tone_lift",
                (self.lift.0 as f32, self.lift.1 as f32, self.lift.2 as f32),
            ),
            Uniform::new(
                "tone_luma",
                (self.luma.0 as f32, self.luma.1 as f32, self.luma.2 as f32),
            ),
        ]
    }
}

pub struct Wallpaper {
    contours: SceneTexture,
    opal: SceneTexture,
    #[cfg(not(feature = "native-vulkan"))]
    shader: TextureProgram,
    #[cfg(not(feature = "native-vulkan"))]
    light_shader: TextureProgram,
    current: Option<(Theme, Grade, Transition)>,
    cached: Option<(Size<i32, Physical>, Grade, SceneTexture)>,
    live: Option<SceneTexture>,
    custom: HashMap<AssetId, Option<SceneTexture>>,
}

impl Wallpaper {
    pub fn reset_custom(&mut self) {
        self.custom.clear();
    }

    pub fn override_texture(
        &mut self,
        renderer: &mut SceneRenderer,
        choice: WallpaperChoice,
    ) -> Option<SceneTexture> {
        match choice {
            WallpaperChoice::Palette => None,
            WallpaperChoice::Contours => Some(self.contours.clone()),
            WallpaperChoice::Opal => Some(self.opal.clone()),
            WallpaperChoice::Custom(id) => self.custom.entry(id).or_insert_with(|| {
                match load_custom(renderer, id) {
                    Ok(texture) => Some(texture),
                    Err(error) => {
                        eprintln!("Using the built-in wallpaper after an imported image failed to load: {error}");
                        None
                    }
                }
            }).clone(),
        }
    }

    pub fn new(renderer: &mut SceneRenderer) -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Self {
            contours: load(renderer, Mode::Dark)?,
            opal: load(renderer, Mode::Light)?,
            #[cfg(not(feature = "native-vulkan"))]
            shader: renderer
                .compile_custom_texture_shader(include_str!("wallpaper.frag"), &Grade::names())?,
            #[cfg(not(feature = "native-vulkan"))]
            light_shader: renderer.compile_custom_texture_shader(
                include_str!("wallpaper-light.frag"),
                &[
                    UniformName::new("palette_tint", UniformType::_3f),
                    UniformName::new("palette_strength", UniformType::_1f),
                ],
            )?,
            current: None,
            cached: None,
            live: None,
            custom: HashMap::new(),
        })
    }

    pub fn live_contours(
        &mut self,
        renderer: &mut SceneRenderer,
        size: Size<i32, Physical>,
        elapsed: Duration,
        local_minutes: Option<u16>,
    ) -> Result<SceneTexture, SceneError> {
        let scale = (1920.0 / f64::from(size.w))
            .min(1080.0 / f64::from(size.h))
            .min(1.0);
        let render_size: Size<i32, Physical> = (
            (f64::from(size.w) * scale).round().max(1.0) as i32,
            (f64::from(size.h) * scale).round().max(1.0) as i32,
        )
            .into();
        if self.live.as_ref().is_none_or(|texture| {
            texture.size().w != render_size.w || texture.size().h != render_size.h
        }) {
            self.live = Some(
                renderer.create_buffer(Fourcc::Abgr8888, (render_size.w, render_size.h).into())?,
            );
        }
        let texture = self
            .live
            .as_mut()
            .expect("live wallpaper texture allocated");
        let mut target = renderer.bind(texture)?;
        let bounds = Rectangle::from_size(render_size);
        let mut frame = renderer.render(&mut target, render_size, Transform::Normal)?;
        let mut source = cover(self.contours.size(), render_size);
        let phase = std::f64::consts::TAU * (elapsed.as_secs_f64() % 90.0) / 90.0;
        let margin_x = source.size.w * 0.035;
        let margin_y = source.size.h * 0.035;
        source.loc.x += margin_x * (1.0 + 0.85 * phase.sin());
        source.loc.y += margin_y * (1.0 + 0.70 * phase.cos());
        source.size.w -= 2.0 * margin_x;
        source.size.h -= 2.0 * margin_y;
        Frame::render_texture_from_to(
            &mut frame,
            &self.contours,
            source,
            bounds,
            &[bounds],
            &[],
            Transform::Normal,
            1.0,
        )?;
        if let Some(minutes) = local_minutes {
            let angle = std::f64::consts::TAU * (f64::from(minutes) - 720.0) / 1440.0;
            let shade = (0.12 * (1.0 - angle.cos())) as f32;
            frame.draw_solid(bounds, &[bounds], [0.0, 0.0, 0.0, shade].into())?;
        }
        let _ = frame.finish()?;
        drop(target);
        Ok(texture.clone())
    }

    fn grade(&mut self, theme: Theme, now: Instant, reduce_motion: bool) -> Grade {
        let target = Grade::for_theme(theme);
        let from = match &self.current {
            Some((previous, from, motion)) if *previous == theme && !reduce_motion => {
                return from.blend(target, motion.value(now));
            }
            Some((previous, from, motion)) if !reduce_motion => {
                from.blend(Grade::for_theme(*previous), motion.value(now))
            }
            _ => target,
        };
        let duration = if self.current.is_none() || reduce_motion {
            Duration::ZERO
        } else {
            Duration::from_millis(420)
        };
        self.current = Some((
            theme,
            from,
            Transition::new(0.0, 1.0, now, duration, Ease::Smooth),
        ));
        from.blend(
            target,
            self.current
                .as_ref()
                .expect("wallpaper tone set")
                .2
                .value(now),
        )
    }

    pub fn animating(&self, now: Instant) -> bool {
        self.current
            .as_ref()
            .is_some_and(|(_, _, motion)| !motion.finished(now))
    }

    pub fn transition_amount(&self, now: Instant) -> f32 {
        self.current
            .as_ref()
            .map_or(1.0, |(_, _, motion)| motion.value(now) as f32)
    }

    #[cfg(not(feature = "native-vulkan"))]
    pub fn texture(
        &mut self,
        renderer: &mut SceneRenderer,
        size: Size<i32, Physical>,
        theme: Theme,
        now: Instant,
        reduce_motion: bool,
    ) -> Result<SceneTexture, SceneError> {
        let grade = self.grade(theme, now, reduce_motion);
        if grade.light >= 1.0 && grade.light_strength == 0.0 {
            return Ok(self.opal.clone());
        }
        if self
            .cached
            .as_ref()
            .is_none_or(|(old_size, _, _)| *old_size != size)
        {
            let texture = renderer.create_buffer(Fourcc::Abgr8888, (size.w, size.h).into())?;
            self.cached = Some((
                size,
                Grade {
                    light: -1.0,
                    ..grade
                },
                texture,
            ));
        }
        let (_, cached_grade, texture) = self.cached.as_mut().expect("wallpaper texture allocated");
        if grade != *cached_grade {
            let bounds = Rectangle::from_size(size);
            let mut target = renderer.bind(texture)?;
            let mut frame = renderer.render(&mut target, size, Transform::Normal)?;
            frame.render_texture_from_to(
                &self.contours,
                cover(self.contours.size(), size),
                bounds,
                &[bounds],
                &[],
                Transform::Normal,
                1.0,
                Some(&self.shader),
                &grade.uniforms(),
            )?;
            if grade.light > 0.0 {
                if grade.light_strength == 0.0 {
                    draw(&mut frame, &self.opal, bounds, grade.light as f32)?;
                } else {
                    let (r, g, b) = grade.light_tint;
                    frame.render_texture_from_to(
                        &self.opal,
                        cover(self.opal.size(), size),
                        bounds,
                        &[bounds],
                        &[],
                        Transform::Normal,
                        grade.light as f32,
                        Some(&self.light_shader),
                        &[
                            Uniform::new("palette_tint", (r as f32, g as f32, b as f32)),
                            Uniform::new("palette_strength", grade.light_strength as f32),
                        ],
                    )?;
                }
            }
            let _ = frame.finish()?;
            *cached_grade = grade;
        }
        Ok(texture.clone())
    }
    #[cfg(feature = "native-vulkan")]
    pub fn texture(
        &mut self,
        renderer: &mut SceneRenderer,
        size: Size<i32, Physical>,
        theme: Theme,
        now: Instant,
        _reduce_motion: bool,
    ) -> Result<SceneTexture, SceneError> {
        // No per-frame CPU recoloring: cache the graded image until appearance changes.
        let grade = self.grade(theme, now, true);
        if grade.light >= 1.0 && grade.light_strength == 0.0 {
            return Ok(self.opal.clone());
        }
        if let Some((_, cached_grade, texture)) = &self.cached
            && *cached_grade == grade
        {
            return Ok(texture.clone());
        }
        let mut image = image::load_from_memory(art(theme.mode))
            .map_err(|e| crate::render_backend::unavailable(&e.to_string()))?
            .into_rgba8();
        let smooth = |lo: f64, hi: f64, value: f64| {
            let t = ((value - lo) / (hi - lo)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        for pixel in image.pixels_mut() {
            let [r, g, b, _] = pixel.0;
            let source = (
                f64::from(r) / 255.0,
                f64::from(g) / 255.0,
                f64::from(b) / 255.0,
            );
            let luma = source.0 * 0.2126 + source.1 * 0.7152 + source.2 * 0.0722;
            let color = if theme.mode == Mode::Light {
                let tint = grade.light_tint;
                let denom = (tint.0 * 0.2126 + tint.1 * 0.7152 + tint.2 * 0.0722).max(0.01);
                let toned = mix(
                    (tint.0 / denom, tint.1 / denom, tint.2 / denom),
                    (1.0, 1.0, 1.0),
                    smooth(0.55, 1.0, luma) * 0.55,
                );
                mix(
                    source,
                    (
                        (luma * toned.0).clamp(0.0, 1.0),
                        (luma * toned.1).clamp(0.0, 1.0),
                        (luma * toned.2).clamp(0.0, 1.0),
                    ),
                    grade.light_strength,
                )
            } else {
                let factor = 0.16 + (0.61 - 0.16) * smooth(0.04, 0.43, source.0 - source.2);
                let (a, b, c) = grade.lift;
                let (x, y, z) = grade.luma;
                (
                    a + source.0 * factor + luma * x * 1.48,
                    b + source.1 * factor + luma * y * 1.48,
                    c + source.2 * factor + luma * z * 1.48,
                )
            };
            let channel = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            pixel.0 = [channel(color.0), channel(color.1), channel(color.2), 255];
        }
        let texture = renderer.import_memory(
            image.as_raw(),
            Fourcc::Abgr8888,
            (image.width() as i32, image.height() as i32).into(),
            false,
        )?;
        self.cached = Some((size, grade, texture.clone()));
        Ok(texture)
    }
}

pub fn draw(
    frame: &mut SceneFrame<'_, '_>,
    texture: &SceneTexture,
    target: Rectangle<i32, Physical>,
    alpha: f32,
) -> Result<(), SceneError> {
    Frame::render_texture_from_to(
        frame,
        texture,
        cover(texture.size(), target.size),
        target,
        &[Rectangle::from_size(target.size)],
        &[],
        Transform::Normal,
        alpha,
    )
}

pub fn art(mode: Mode) -> &'static [u8] {
    match mode {
        Mode::Dark => include_bytes!("../assets/contours.png"),
        Mode::Light => include_bytes!("../assets/opal.png"),
    }
}

pub fn art_for(choice: WallpaperChoice, palette_mode: Mode) -> Cow<'static, [u8]> {
    match choice {
        WallpaperChoice::Palette => Cow::Borrowed(art(palette_mode)),
        WallpaperChoice::Contours => Cow::Borrowed(art(Mode::Dark)),
        WallpaperChoice::Opal => Cow::Borrowed(art(Mode::Light)),
        WallpaperChoice::Custom(id) => id
            .bytes()
            .map_or_else(|_| Cow::Borrowed(art(palette_mode)), Cow::Owned),
    }
}

pub fn matching_palette(choice: WallpaperChoice, mode: Mode) -> std::io::Result<Theme> {
    let artwork = art_for(choice, mode);
    let sample = wallpaper_asset::decode_png(&artwork)?
        .thumbnail(80, 80)
        .into_rgb8();
    let normalize = |[r, g, b]: [f64; 3]| {
        let mean = (r + g + b) / 3.0;
        [r - mean, g - mean, b - mean]
    };
    let mut weighted = [0.0; 3];
    for pixel in sample.pixels() {
        let rgb = pixel.0.map(|value| f64::from(value) / 255.0);
        let high = rgb.into_iter().fold(0.0, f64::max);
        let low = rgb.into_iter().fold(1.0, f64::min);
        let weight = (high - low) * high;
        for (total, channel) in weighted.iter_mut().zip(normalize(rgb)) {
            *total += channel * weight;
        }
    }
    let length = |value: [f64; 3]| {
        value
            .into_iter()
            .map(|channel| channel * channel)
            .sum::<f64>()
            .sqrt()
    };
    let strength = length(weighted);
    if strength < 0.002 * f64::from(sample.width()) * f64::from(sample.height()) {
        return Ok(match mode {
            Mode::Dark => Theme::from_key(mode, "charcoal"),
            Mode::Light => Theme::from_key(mode, "porcelain"),
        });
    }
    let choices: Vec<_> = match mode {
        Mode::Dark => (0..crate::palette::DARK_COLORS.len())
            .map(Theme::dark)
            .collect(),
        Mode::Light => (0..crate::palette::LIGHT_COLORS.len())
            .map(Theme::light)
            .collect(),
    };
    let similarity = |theme: &Theme| {
        let (r, g, b) = if mode == Mode::Dark {
            theme.dark_tint()
        } else {
            theme.light_tint()
        };
        let chroma = normalize([r, g, b]);
        weighted
            .into_iter()
            .zip(chroma)
            .map(|(from, to)| from * to)
            .sum::<f64>()
            / length(chroma).max(f64::EPSILON)
    };
    Ok(choices
        .into_iter()
        .max_by(|left, right| similarity(left).total_cmp(&similarity(right)))
        .unwrap_or_default())
}

fn load_custom(
    renderer: &mut SceneRenderer,
    id: AssetId,
) -> Result<SceneTexture, Box<dyn std::error::Error>> {
    let image = wallpaper_asset::decode_png(&id.bytes()?)?.into_rgba8();
    let size = (image.width().try_into()?, image.height().try_into()?).into();
    Ok(renderer.import_memory(image.as_raw(), Fourcc::Abgr8888, size, false)?)
}

fn load(
    renderer: &mut SceneRenderer,
    mode: Mode,
) -> Result<SceneTexture, Box<dyn std::error::Error>> {
    let mut image =
        image::load_from_memory_with_format(art(mode), image::ImageFormat::Png)?.into_rgba8();
    // Use the same navy shadows and warm highlights as the Pi 4 shell.
    if mode == Mode::Dark {
        for pixel in image.pixels_mut() {
            let [r, g, b, _] = pixel.0.map(u32::from);
            let cool = [(3 * r + g) / 8, (3 * g + b) / 5, b];
            let warm = [r, (3 * g + r) / 4, 3 * b / 4];
            let warmth = ((r.saturating_sub(b)) * 6).min(256);
            for (index, channel) in pixel.0[..3].iter_mut().enumerate() {
                *channel = ((cool[index] * (256 - warmth) + warm[index] * warmth) / 256) as u8;
            }
        }
    }
    let size = (image.width().try_into()?, image.height().try_into()?).into();
    Ok(renderer.import_memory(image.as_raw(), Fourcc::Abgr8888, size, false)?)
}

pub fn cover(source: Size<i32, Buffer>, target: Size<i32, Physical>) -> Rectangle<f64, Buffer> {
    let source = source.to_f64();
    let target = target.to_f64();
    let scale = (target.w / source.w).max(target.h / source.h);
    let visible = (target.w / scale, target.h / scale);
    Rectangle::new(
        ((source.w - visible.0) / 2.0, (source.h - visible.1) / 2.0).into(),
        visible.into(),
    )
}

#[cfg(test)]
mod grade_tests {
    use super::*;
    #[test]
    fn light_palette_is_distinct_and_transition_continuous() {
        let opal = Grade::for_theme(Theme::light(0));
        assert_eq!(opal.light_strength, 0.0);
        for index in 1..crate::palette::LIGHT_COLORS.len() {
            let next = Grade::for_theme(Theme::light(index));
            assert!(next.light_strength > 0.0);
            assert_ne!(opal.light_tint, next.light_tint);
            let mid = opal.blend(next, 0.5);
            assert!(mid.light_strength > 0.0 && mid.light_strength < next.light_strength);
            assert!(mid.light_tint == mix(opal.light_tint, next.light_tint, 0.5));
        }
    }
}
