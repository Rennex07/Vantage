use crate::render_backend::{
    FrameShaderExt, RendererShaderExt, SceneError, SceneRenderer, SceneTexture, ShaderParameters,
    TextureProgram, finish_offscreen,
};
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Bind, Offscreen, Renderer, Texture,
            element::{Element, Id},
            gles::{Uniform, UniformName, UniformType},
            utils::{CommitCounter, draw_render_elements},
        },
    },
    utils::{Buffer, Physical, Rectangle, Size, Transform},
};

use crate::{
    palette::{Mode, Theme},
    wallpaper,
    wayland::WindowScene,
};

// FBO pixels are sampled as a top-down texture by subsequent Smithay passes.
const SURFACE_TRANSFORM: Transform = Transform::Normal;

pub struct FrostedWindow {
    pub behind: usize,
    pub bounds: Rectangle<i32, Physical>,
    pub opacity: f32,
    pub radius: f32,
    pub theme: Theme,
}

pub struct GlassStyle<'a> {
    pub overview: f32,
    pub full_effects: bool,
    pub theme: Theme,
    pub wallpaper_moving: bool,
    pub surface_epoch: u64,
    pub surface_epochs: &'a std::collections::HashMap<Id, u64>,
}

pub struct Glass {
    gaussian: TextureProgram,
    frost: TextureProgram,
    textures: Option<Buffers>,
    lock: Option<LockBlur>,
    backdrops: Vec<BackdropCache>,
    metrics: BlurMetrics,
}

// Reuse a bounded set of independent backdrops. Include layer order, source,
// geometry, opacity, relevant surface commits and opacity regions. Nested
// frost keeps the conservative epoch because its inputs can extend farther
// than a panel's direct sampling footprint.
#[derive(PartialEq)]
struct BackdropKey {
    theme: Theme,
    overview: u32,
    surface_epoch: u64,
    elements: Vec<ElementKey>,
    prior_frost: Vec<FrostKey>,
    region: Rectangle<i32, Physical>,
}

struct BackdropCache {
    key: Option<BackdropKey>,
    texture: SceneTexture,
}

#[derive(Clone, PartialEq)]
struct FrostKey {
    behind: usize,
    bounds: Rectangle<i32, Physical>,
    opacity: u32,
    radius: u32,
    theme: Theme,
}

#[derive(PartialEq)]
struct ElementKey {
    id: Id,
    commit: CommitCounter,
    epoch: u64,
    opaque: Vec<Rectangle<i32, Physical>>,
    geometry: Rectangle<i32, Physical>,
    source: Rectangle<f64, Buffer>,
    transform: Transform,
    alpha: u32,
}

#[derive(Default)]
struct BlurMetrics {
    enabled: bool,
    hits: u64,
    misses: u64,
    passes: u64,
}

impl BlurMetrics {
    fn record(&mut self, hit: bool) {
        if !self.enabled {
            return;
        }
        if hit {
            self.hits += 1;
        } else {
            self.misses += 1;
            self.passes += 3;
        }
        if self.hits + self.misses >= 300 {
            self.report();
        }
    }
    fn report(&mut self) {
        if self.hits + self.misses == 0 {
            return;
        }
        eprintln!(
            "Backdrop blur: {} cache hits, {} recomputes, {} Gaussian/downsample passes",
            self.hits, self.misses, self.passes
        );
        self.hits = 0;
        self.misses = 0;
        self.passes = 0;
    }
}
impl Drop for BlurMetrics {
    fn drop(&mut self) {
        self.report();
    }
}

struct LockBlur {
    size: Size<i32, Physical>,
    theme: Theme,
    moving: bool,
    horizontal: SceneTexture,
    vertical: SceneTexture,
}

struct Buffers {
    scene: SceneTexture,
    horizontal: SceneTexture,
    blurred: SceneTexture,
    downsample: i32,
}

impl Glass {
    pub fn new(renderer: &mut SceneRenderer) -> Result<Self, SceneError> {
        Ok(Self {
            gaussian: renderer.compile_shell_texture(
                include_str!("gaussian.frag"),
                &[
                    UniformName::new("direction", UniformType::_2f),
                    UniformName::new("texel", UniformType::_2f),
                ],
            )?,
            frost: renderer.compile_shell_texture(
                include_str!("frost.frag"),
                &[
                    UniformName::new("panel_origin", UniformType::_2f),
                    UniformName::new("output_size", UniformType::_2f),
                    UniformName::new("panel_size", UniformType::_2f),
                    UniformName::new("blur_texel", UniformType::_2f),
                    UniformName::new("corner_radius", UniformType::_1f),
                    UniformName::new("surface_color", UniformType::_3f),
                    UniformName::new("daylight", UniformType::_1f),
                    UniformName::new("accent_color", UniformType::_3f),
                    UniformName::new("full_quality", UniformType::_1f),
                ],
            )?,
            textures: None,
            lock: None,
            backdrops: Vec::new(),
            metrics: BlurMetrics {
                enabled: std::env::var_os("VANTAGE_FRAME_METRICS").is_some_and(|v| v == "1"),
                ..Default::default()
            },
        })
    }

    pub fn invalidate_backdrop(&mut self) {
        self.backdrops.clear();
    }

    pub fn invalidate_lock_blur(&mut self) {
        self.lock = None;
    }

    pub fn lock_blur(
        &mut self,
        renderer: &mut SceneRenderer,
        wallpaper: &SceneTexture,
        size: Size<i32, Physical>,
        theme: Theme,
        moving: bool,
    ) -> Result<SceneTexture, SceneError> {
        if let Some(cache) = &self.lock
            && cache.size == size
            && cache.theme == theme
            && !moving
            && !cache.moving
        {
            return Ok(cache.vertical.clone());
        }
        let reduced = ((size.w / 12).max(1), (size.h / 12).max(1));
        if self.lock.as_ref().is_none_or(|cache| cache.size != size) {
            self.lock = Some(LockBlur {
                size,
                theme,
                moving,
                horizontal: renderer.create_buffer(Fourcc::Abgr8888, reduced.into())?,
                vertical: renderer.create_buffer(Fourcc::Abgr8888, reduced.into())?,
            });
        }
        let cache = self.lock.as_mut().expect("lock blur buffers allocated");
        {
            let mut target = renderer.bind(&mut cache.vertical)?;
            let mut frame = renderer.render(&mut target, reduced.into(), SURFACE_TRANSFORM)?;
            wallpaper::draw(
                &mut frame,
                wallpaper,
                Rectangle::from_size(reduced.into()),
                1.0,
            )?;
            finish_offscreen(frame)?;
        }
        blur_pass(
            renderer,
            &self.gaussian,
            &cache.vertical,
            &mut cache.horizontal,
            (1.0 / reduced.0 as f32, 0.0),
        )?;
        blur_pass(
            renderer,
            &self.gaussian,
            &cache.horizontal,
            &mut cache.vertical,
            (0.0, 1.0 / reduced.1 as f32),
        )?;
        cache.theme = theme;
        cache.moving = moving;
        Ok(cache.vertical.clone())
    }

    pub fn compose(
        &mut self,
        renderer: &mut SceneRenderer,
        wallpaper: &SceneTexture,
        size: Size<i32, Physical>,
        windows: &WindowScene,
        style: GlassStyle<'_>,
    ) -> Result<&SceneTexture, SceneError> {
        let downsample = if style.full_effects { 4 } else { 8 };
        if !self.textures.as_ref().is_some_and(|buffers| {
            buffers.scene.size().w == size.w
                && buffers.scene.size().h == size.h
                && buffers.downsample == downsample
        }) {
            self.backdrops.clear();
            let full = (size.w, size.h).into();
            let reduced = (
                (size.w + downsample - 1) / downsample,
                (size.h + downsample - 1) / downsample,
            )
                .into();
            self.textures = Some(Buffers {
                scene: renderer.create_buffer(Fourcc::Abgr8888, full)?,
                horizontal: renderer.create_buffer(Fourcc::Abgr8888, reduced)?,
                blurred: renderer.create_buffer(Fourcc::Abgr8888, reduced)?,
                downsample,
            });
        }
        // Cache at most four reduced-resolution textures. Keep a separate
        // output per panel and reuse allocations even when content changes.
        const CACHE_LIMIT: usize = 4;
        let mut old = std::mem::take(&mut self.backdrops);
        let mut next = Vec::new();
        let mut prior_frost = Vec::new();
        let buffers = self.textures.as_mut().expect("glass textures allocated");
        let bounds = Rectangle::from_size(size);
        let mut scene = renderer.bind(&mut buffers.scene)?;
        {
            let mut frame = renderer.render(&mut scene, size, SURFACE_TRANSFORM)?;
            wallpaper::draw(&mut frame, wallpaper, bounds, 1.0)?;
            crate::session::dim_wallpaper(&mut frame, bounds, style.overview, style.theme)?;
            finish_offscreen(frame)?;
        }

        // The element list runs front to back. Frost only what has already been drawn
        // behind each Files window, then add that window with its text at full detail.
        let mut remaining = windows.elements.len();
        for panel in windows.glass.iter().rev() {
            let Some(visible) = panel.bounds.intersection(bounds) else {
                continue;
            };
            if panel.behind != remaining {
                let mut frame = renderer.render(&mut scene, size, SURFACE_TRANSFORM)?;
                draw_render_elements(
                    &mut frame,
                    1.0,
                    &windows.elements[panel.behind..remaining],
                    &[bounds],
                )?;
                finish_offscreen(frame)?;
            }
            remaining = panel.behind;
            // The framebuffer binding retains a reference to the scene texture.
            drop(scene);
            let low_size = buffers.horizontal.size();
            let low: Size<i32, Physical> = (low_size.w, low_size.h).into();
            let behind = &windows.elements[panel.behind..];
            // Wallpaper-only panels share a complete texture footprint,
            // so moving them does not require new blur passes. Other panels
            // snap their padded regions to 32-texel tiles.
            let region = if behind.is_empty() && prior_frost.is_empty() {
                Rectangle::from_size(low)
            } else {
                tile_region(blur_region(visible, size, low), low)
            };
            let footprint = source_footprint(region, size, low);
            let nested = prior_frost
                .iter()
                .any(|frost: &FrostKey| frost.bounds.intersection(footprint).is_some());
            let retain = next.len() < CACHE_LIMIT;
            let key = if retain && !style.wallpaper_moving {
                Some(BackdropKey {
                    theme: style.theme,
                    overview: style.overview.to_bits(),
                    surface_epoch: if nested { style.surface_epoch } else { 0 },
                    elements: behind
                        .iter()
                        .filter(|element| {
                            nested
                                || element
                                    .geometry(1.0.into())
                                    .intersection(footprint)
                                    .is_some()
                        })
                        .map(|element| ElementKey {
                            id: element.id().clone(),
                            commit: element.current_commit(),
                            epoch: style
                                .surface_epochs
                                .get(element.id())
                                .copied()
                                .unwrap_or(style.surface_epoch),
                            opaque: element.opaque_regions(1.0.into()).iter().copied().collect(),
                            geometry: element.geometry(1.0.into()),
                            source: element.src(),
                            transform: element.transform(),
                            alpha: element.alpha().to_bits(),
                        })
                        .collect(),
                    prior_frost: if nested {
                        prior_frost.clone()
                    } else {
                        Vec::new()
                    },
                    region,
                })
            } else {
                None
            };
            let mut entry = if retain {
                // Exact-key lookup is independent of the panel's stack
                // index, preserving cached results when another panel closes.
                let hit = key
                    .as_ref()
                    .and_then(|key| old.iter().position(|entry| entry.key.as_ref() == Some(key)));
                Some(
                    match hit.map(|i| old.swap_remove(i)).or_else(|| {
                        let reuse = old.iter().position(|entry| {
                            entry.key.is_none()
                                || entry
                                    .key
                                    .as_ref()
                                    .is_some_and(|old_key| old_key.region == region)
                        });
                        reuse.map(|i| old.swap_remove(i))
                    }) {
                        Some(entry) => entry,
                        None => BackdropCache {
                            key: None,
                            texture: renderer
                                .create_buffer(Fourcc::Abgr8888, (low_size.w, low_size.h).into())?,
                        },
                    },
                )
            } else {
                None
            };
            let cached = key.is_some() && entry.as_ref().is_some_and(|entry| entry.key == key);
            self.metrics.record(cached);
            if !cached {
                blur_pass_region(
                    renderer,
                    &self.gaussian,
                    &buffers.scene,
                    &mut buffers.blurred,
                    (0.0, 0.0),
                    region,
                )?;
                blur_pass_region(
                    renderer,
                    &self.gaussian,
                    &buffers.blurred,
                    &mut buffers.horizontal,
                    (1.0 / low_size.w as f32, 0.0),
                    region,
                )?;
                blur_pass_region(
                    renderer,
                    &self.gaussian,
                    &buffers.horizontal,
                    entry
                        .as_mut()
                        .map_or(&mut buffers.blurred, |entry| &mut entry.texture),
                    (0.0, 1.0 / low_size.h as f32),
                    region,
                )?;
            }
            scene = renderer.bind(&mut buffers.scene)?;
            let mut frame = renderer.render(&mut scene, size, SURFACE_TRANSFORM)?;
            let x = f64::from(panel.bounds.loc.x) / f64::from(size.w);
            let y = f64::from(panel.bounds.loc.y) / f64::from(size.h);
            let (r, g, b) = panel.theme.colors().surface;
            let (ar, ag, ab) = panel.theme.colors().accent;
            let daylight = f32::from(panel.theme.mode == Mode::Light);
            let source = Rectangle::new(
                (x * f64::from(low_size.w), y * f64::from(low_size.h)).into(),
                (
                    (f64::from(panel.bounds.size.w) / f64::from(size.w)) * f64::from(low_size.w),
                    (f64::from(panel.bounds.size.h) / f64::from(size.h)) * f64::from(low_size.h),
                )
                    .into(),
            );
            frame.render_shell_texture(
                entry
                    .as_ref()
                    .map_or(&buffers.blurred, |entry| &entry.texture),
                source,
                panel.bounds,
                &[Rectangle::new(visible.loc - panel.bounds.loc, visible.size)],
                ShaderParameters {
                    program: &self.frost,
                    alpha: panel.opacity,
                    uniforms: &[
                        Uniform::new("panel_origin", (x as f32, y as f32)),
                        Uniform::new("output_size", (size.w as f32, size.h as f32)),
                        Uniform::new(
                            "blur_texel",
                            (1.0 / low_size.w as f32, 1.0 / low_size.h as f32),
                        ),
                        Uniform::new("corner_radius", panel.radius),
                        Uniform::new("surface_color", (r as f32, g as f32, b as f32)),
                        Uniform::new("daylight", daylight),
                        Uniform::new("accent_color", (ar as f32, ag as f32, ab as f32)),
                        Uniform::new("full_quality", f32::from(style.full_effects)),
                        Uniform::new(
                            "panel_size",
                            (panel.bounds.size.w as f32, panel.bounds.size.h as f32),
                        ),
                    ],
                },
            )?;
            finish_offscreen(frame)?;
            if let Some(mut entry) = entry {
                entry.key = key;
                next.push(entry);
            }
            prior_frost.push(FrostKey {
                behind: panel.behind,
                bounds: panel.bounds,
                opacity: panel.opacity.to_bits(),
                radius: panel.radius.to_bits(),
                theme: panel.theme,
            });
        }
        if remaining > 0 {
            let mut frame = renderer.render(&mut scene, size, SURFACE_TRANSFORM)?;
            draw_render_elements(&mut frame, 1.0, &windows.elements[..remaining], &[bounds])?;
            finish_offscreen(frame)?;
        }
        drop(scene);
        // Publish only after the entire composition succeeded.
        self.backdrops = next;
        Ok(&buffers.scene)
    }
}

// Keep a conservative 24-texel halo for both Gaussian passes, bilinear
// sampling, and the frost shader's refraction/reflection offsets. Texture
// coordinates remain global; only destination damage is restricted.
fn blur_region(
    visible: Rectangle<i32, Physical>,
    full: Size<i32, Physical>,
    low: Size<i32, Physical>,
) -> Rectangle<i32, Physical> {
    fn axis(a: i32, span: i32, full: i32, low: i32) -> (i32, i32) {
        let scale = f64::from(low) / f64::from(full);
        let start = ((f64::from(a) * scale).floor() as i32 - 24).clamp(0, low);
        let end = ((f64::from(a + span) * scale).ceil() as i32 + 24).clamp(start, low);
        (start, end - start)
    }
    let (x, w) = axis(visible.loc.x, visible.size.w, full.w, low.w);
    let (y, h) = axis(visible.loc.y, visible.size.h, full.h, low.h);
    Rectangle::new((x, y).into(), (w, h).into())
}

// Round out to stable tiles so tiny movement does not change the key.
fn tile_region(
    region: Rectangle<i32, Physical>,
    low: Size<i32, Physical>,
) -> Rectangle<i32, Physical> {
    const TILE: i32 = 32;
    fn axis(start: i32, span: i32, limit: i32) -> (i32, i32) {
        let a = (start / TILE * TILE).clamp(0, limit);
        let b = (((start + span + TILE - 1) / TILE) * TILE).clamp(a, limit);
        (a, b - a)
    }
    let (x, w) = axis(region.loc.x, region.size.w, low.w);
    let (y, h) = axis(region.loc.y, region.size.h, low.h);
    Rectangle::new((x, y).into(), (w, h).into())
}

// Map the padded texture region conservatively into the full-resolution
// source. The additional pixels cover the downsample shader's 2-texel
// offset plus bilinear taps. Include the full Gaussian padding as well.
fn source_footprint(
    region: Rectangle<i32, Physical>,
    full: Size<i32, Physical>,
    low: Size<i32, Physical>,
) -> Rectangle<i32, Physical> {
    fn axis(a: i32, span: i32, full: i32, low: i32) -> (i32, i32) {
        let ratio = f64::from(full) / f64::from(low);
        let start = ((f64::from(a) * ratio).floor() as i32 - 4).clamp(0, full);
        let end = ((f64::from(a + span) * ratio).ceil() as i32 + 4).clamp(start, full);
        (start, end - start)
    }
    let (x, w) = axis(region.loc.x, region.size.w, full.w, low.w);
    let (y, h) = axis(region.loc.y, region.size.h, full.h, low.h);
    Rectangle::new((x, y).into(), (w, h).into())
}

fn blur_pass(
    renderer: &mut SceneRenderer,
    shader: &TextureProgram,
    source: &SceneTexture,
    destination: &mut SceneTexture,
    direction: (f32, f32),
) -> Result<(), SceneError> {
    let dimensions = destination.size();
    let region = Rectangle::from_size((dimensions.w, dimensions.h).into());
    blur_pass_region(renderer, shader, source, destination, direction, region)
}

fn blur_pass_region(
    renderer: &mut SceneRenderer,
    shader: &TextureProgram,
    source: &SceneTexture,
    destination: &mut SceneTexture,
    direction: (f32, f32),
    region: Rectangle<i32, Physical>,
) -> Result<(), SceneError> {
    let dimensions = destination.size();
    let size = (dimensions.w, dimensions.h).into();
    let bounds = Rectangle::from_size(size);
    let mut target = renderer.bind(destination)?;
    let mut frame = renderer.render(&mut target, size, SURFACE_TRANSFORM)?;
    frame.render_shell_texture(
        source,
        Rectangle::from_size(source.size().to_f64()),
        bounds,
        &[region],
        ShaderParameters {
            program: shader,
            alpha: 1.0,
            uniforms: &[
                Uniform::new("direction", direction),
                Uniform::new(
                    "texel",
                    (
                        1.0_f32 / source.size().w as f32,
                        1.0_f32 / source.size().h as f32,
                    ),
                ),
            ],
        },
    )?;
    finish_offscreen(frame)?;
    Ok(())
}

#[cfg(test)]
mod region_tests {
    use super::*;
    #[test]
    fn tiled_footprint_is_stable_and_includes_downsample_edges() {
        let full = (1920, 1080).into();
        let low = (480, 270).into();
        let a = Rectangle::new((400, 400).into(), (400, 200).into());
        let b = Rectangle::new((399, 399).into(), (400, 200).into());
        let crossing = Rectangle::new((401, 401).into(), (400, 200).into());
        let ra = tile_region(blur_region(a, full, low), low);
        assert_eq!(ra, tile_region(blur_region(b, full, low), low));
        assert_ne!(ra, tile_region(blur_region(crossing, full, low), low));
        assert_eq!(ra, Rectangle::new((64, 64).into(), (160, 128).into()));
        let f = source_footprint(ra, full, low);
        assert_eq!(f, Rectangle::new((252, 252).into(), (648, 520).into()));
        assert!(
            f.intersection(Rectangle::new((1500, 100).into(), (100, 100).into()))
                .is_none()
        );
        assert!(
            f.intersection(Rectangle::new((250, 250).into(), (10, 10).into()))
                .is_some()
        );
        assert_eq!(
            source_footprint(Rectangle::from_size(low), full, low),
            Rectangle::from_size(full)
        );
    }

    #[test]
    fn region_has_halo_and_clips_at_edges() {
        let full = (1920, 1080).into();
        let low = (480, 270).into();
        assert_eq!(
            blur_region(
                Rectangle::new((400, 400).into(), (400, 200).into()),
                full,
                low
            ),
            Rectangle::new((76, 76).into(), (148, 98).into())
        );
        assert_eq!(
            blur_region(Rectangle::new((0, 0).into(), (40, 40).into()), full, low),
            Rectangle::new((0, 0).into(), (34, 34).into())
        );
        assert_eq!(
            blur_region(Rectangle::from_size(full), full, low),
            Rectangle::from_size(low)
        );
    }
}
