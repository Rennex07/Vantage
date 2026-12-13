use crate::render_backend::{SceneRenderer, SceneTexture};
use std::{error::Error, path::Path};

use smithay::utils::{Logical, Physical, Point, Rectangle, Size};
use vte4::gtk::cairo::{Context, Error as CairoError, FontWeight, Format, ImageSurface, LineCap};

use super::theme;
use crate::palette::{Mode, Theme, mix};
use crate::preferences::LockClock;

type ClockKey = (String, String, Option<(u8, bool)>, i32, LockClock, (i8, i8));
const SIGN_WIDTH: i32 = 388;
const SIGN_HEIGHT: i32 = 250;
const FIELD: (f64, f64, f64, f64) = (34.0, 160.0, 320.0, 56.0);
const SUBMIT_X: f64 = 325.0;
const SUBMIT_Y: f64 = 188.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SignInStatus {
    #[default]
    Ready,
    Checking,
    Incorrect,
    Unavailable,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SignIn<'a> {
    pub user: &'a str,
    pub dots: usize,
    pub status: SignInStatus,
    pub caps_lock: bool,
}

#[derive(PartialEq, Eq)]
struct SignKey {
    user: String,
    dots: usize,
    status: SignInStatus,
    caps_lock: bool,
    colors: Theme,
    width: i32,
    solid: bool,
}

#[derive(Default)]
pub struct LockScreen {
    clock: Option<(ClockKey, SceneTexture)>,
    hint: Option<(Theme, SceneTexture)>,
    sign: Option<(SignKey, SceneTexture)>,
}

impl LockScreen {
    pub fn clock(
        &mut self,
        renderer: &mut SceneRenderer,
        output: Size<i32, Physical>,
        time: &str,
        (date, battery): (&str, Option<(u8, bool)>),
        style: LockClock,
        raster_shift: (i8, i8),
    ) -> Result<&SceneTexture, Box<dyn Error>> {
        let preferred = (output.h * 9 / 10).clamp(1, 1440);
        let width = (f64::from((output.w - 24).clamp(1, preferred)) * style.scale())
            .round()
            .max(1.0) as i32;
        let key = (
            time.to_owned(),
            date.to_owned(),
            battery,
            width,
            style,
            raster_shift,
        );
        if self.clock.as_ref().is_none_or(|(old, _)| *old != key) {
            let texture = theme::texture_pixels(
                renderer,
                (width, (width * 7 / 20).max(1)).into(),
                |ctx| {
                    let scale = f64::from(width) / 560.0;
                    ctx.scale(scale, scale);
                    let face = |size| match style {
                        LockClock::Classic => theme::font(ctx, size, FontWeight::Normal),
                        LockClock::Contours | LockClock::Compact => theme::display_font(ctx, size),
                    };
                    face(146.0);
                    let measured = ctx.text_extents(time)?.x_advance();
                    if measured > 520.0 {
                        face(146.0 * 520.0 / measured);
                    }
                    theme::ink(ctx, (0.04, 0.035, 0.055), 0.43);
                    centered(ctx, time, 280.0, 132.0)?;
                    theme::ink(ctx, (1.0, 1.0, 1.0), 1.0);
                    centered(ctx, time, 280.0, 128.0)?;
                    theme::font(ctx, 19.0, FontWeight::Bold);
                    theme::ink(ctx, (1.0, 1.0, 1.0), 1.0);
                    if let Some(value) = battery {
                        let date = theme::fit_text(ctx, date, 425.)?;
                        let span = ctx.text_extents(&date)?.x_advance();
                        let gap = if date.is_empty() { 0. } else { 14. };
                        let start = (560. - span - gap - theme::PILL_WIDTH) / 2.;
                        centered(ctx, &date, start + span / 2., 171.)?;
                        theme::battery_pill(ctx, start + span + gap, 151., value, (1., 1., 1.))
                    } else {
                        centered(ctx, date, 280., 171.)
                    }
                },
                |pixels| {
                    let phase = match raster_shift {
                        (-1, -1) => 0,
                        (1, -1) => 1,
                        (1, 1) => 2,
                        (-1, 1) => 3,
                        _ => return,
                    };
                    mask_clock_and_date(pixels, width as usize, phase, true);
                },
            )?;
            self.clock = Some((key, texture));
        }
        Ok(&self.clock.as_ref().expect("lock clock rendered").1)
    }

    pub fn hint(
        &mut self,
        renderer: &mut SceneRenderer,
        colors: Theme,
    ) -> Result<&SceneTexture, Box<dyn Error>> {
        if self.hint.as_ref().is_none_or(|(old, _)| *old != colors) {
            let tint = colors.colors().surface;
            let texture = theme::texture(renderer, (184, 44).into(), |ctx| {
                theme::glass_surface(ctx, (2.0, 2.0, 180.0, 40.0), 20.0, tint, 0.72)?;
                theme::font(ctx, 13.0, FontWeight::Bold);
                theme::ink(ctx, (1.0, 1.0, 1.0), 1.0);
                centered(ctx, "Press a key to unlock", 96.0, 27.0)?;
                ctx.set_line_width(1.4);
                ctx.set_line_cap(LineCap::Round);
                ctx.move_to(22.0, 24.0);
                ctx.line_to(26.0, 20.0);
                ctx.line_to(30.0, 24.0);
                ctx.stroke()
            })?;
            self.hint = Some((colors, texture));
        }
        Ok(&self.hint.as_ref().expect("lock hint rendered").1)
    }

    pub fn sign_in(
        &mut self,
        renderer: &mut SceneRenderer,
        width: i32,
        colors: Theme,
        sign: SignIn<'_>,
        solid: bool,
    ) -> Result<&SceneTexture, Box<dyn Error>> {
        let key = SignKey {
            user: sign.user.to_owned(),
            dots: sign.dots,
            status: sign.status,
            caps_lock: sign.caps_lock,
            colors,
            width,
            solid,
        };
        if self.sign.as_ref().is_none_or(|(old, _)| *old != key) {
            let height = sign_height(width);
            let texture = theme::texture(renderer, (width, height).into(), |ctx| {
                let scale = f64::from(width) / f64::from(SIGN_WIDTH);
                ctx.scale(scale, scale);
                paint_sign_in(ctx, colors, sign, solid)
            })?;
            self.sign = Some((key, texture));
        }
        Ok(&self.sign.as_ref().expect("sign-in rendered").1)
    }
}

fn mask_clock_and_date(pixels: &mut [u8], width: usize, phase: usize, half_mask: bool) {
    if !half_mask {
        mask_aod_pixels(pixels, width, phase, false);
        return;
    }
    // Logical y=148 is the gap between the clock (baseline 128/132)
    // and the smaller date (baseline 171). Align to the 4-row tile grid.
    // Run the old mask over the original full raster to preserve the date
    // exactly, including phase assignment and antialiased edge coverage.
    let split = (width * 148 / 560 / 4 * 4 * width * 4).min(pixels.len());
    let mut clock = pixels[..split].to_vec();
    mask_aod_pixels(pixels, width, phase, false);
    mask_aod_pixels(&mut clock, width, phase, true);
    brighten_clock(&mut clock);
    pixels[..split].copy_from_slice(&clock);
}

// Compensate the change from three lit pixels per tile to two wherever
// white glyph coverage has headroom. Scale premultiplied RGB and alpha
// together, saturating at full coverage; never relight masked pixels,
// alter the shadow, or request increased physical panel brightness.
fn brighten_clock(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let word = u32::from_ne_bytes(*pixel);
        let a = word >> 24;
        let r = (word >> 16) & 255;
        let g = (word >> 8) & 255;
        let b = word & 255;
        if a == 0 || r.min(g).min(b) * 10 < a * 9 {
            continue;
        }
        let gain = |v: u32| (3 * v).div_ceil(2).min(255);
        *pixel = ((gain(a) << 24) | (gain(r) << 16) | (gain(g) << 8) | gain(b)).to_ne_bytes();
    }
}

fn mask_aod_pixels(pixels: &mut [u8], width: usize, phase: usize, half_mask: bool) {
    if width == 0 {
        return;
    }
    // Cairo ARGB32 rows are tightly packed, with alpha in the high byte.
    let pixels = pixels.as_chunks_mut::<4>().0;
    let height = pixels.len() / width;
    let mut next_partial_phase = 0;
    const TILES: [(usize, usize); 4] = [(0, 0), (2, 0), (0, 2), (2, 2)];
    const PIXELS: [(usize, usize); 4] = [(0, 0), (1, 1), (1, 0), (0, 1)];

    for block_y in (0..height).step_by(4) {
        for block_x in (0..width).step_by(4) {
            for (tile_x, tile_y) in TILES {
                let mut lit = [0; 4];
                let mut count = 0;
                for (dx, dy) in PIXELS {
                    let x = block_x + tile_x + dx;
                    let y = block_y + tile_y + dy;
                    if x < width && y < height {
                        let index = y * width + x;
                        let argb = u32::from_ne_bytes(pixels[index]);
                        if argb >> 24 != 0 && argb & 0x00ff_ffff != 0 {
                            lit[count] = index;
                            count += 1;
                        }
                    }
                }

                // Full 2×2 tiles use the same phase at each relative position.
                // Cycle through partial tiles in 4×4 blocks so each block and
                // the whole raster split their lit pixels evenly across phases.
                let start_phase = if count == 4 { 0 } else { next_partial_phase };
                let offset = (phase + 4 - start_phase) % 4;
                next_partial_phase = (next_partial_phase + count) % 4;
                for (i, &index) in lit[..count].iter().enumerate() {
                    let suppress = if half_mask {
                        // Full tiles alternate diagonal pairs. Partial tiles
                        // alternate individual lit pixels with balanced carry.
                        if count == 4 {
                            i / 2 == phase % 2
                        } else {
                            (start_phase + i) % 2 == phase % 2
                        }
                    } else {
                        i == offset
                    };
                    if !suppress {
                        continue;
                    }
                    // Clear the premultiplied color while retaining edge coverage.
                    // This composites to black on black, while partial coverage
                    // lets the wallpaper contribute through antialiased edges.
                    let alpha = u32::from_ne_bytes(pixels[index]) & 0xff00_0000;
                    pixels[index] = alpha.to_ne_bytes();
                }
            }
        }
    }
}

fn sign_height(width: i32) -> i32 {
    (width * SIGN_HEIGHT / SIGN_WIDTH).max(1)
}

pub fn sign_bounds(width: i32, height: i32) -> Rectangle<i32, Physical> {
    let w = (height * SIGN_WIDTH / 800)
        .clamp(300, 940)
        .min((width - 24).max(1));
    let h = sign_height(w);
    Rectangle::new(((width - w) / 2, (height - h) / 2).into(), (w, h).into())
}

pub fn submit_contains(width: i32, height: i32, point: Point<f64, Logical>) -> bool {
    let bounds = sign_bounds(width, height);
    let scale = f64::from(bounds.size.w) / f64::from(SIGN_WIDTH);
    let x = (point.x - f64::from(bounds.loc.x)) / scale;
    let y = (point.y - f64::from(bounds.loc.y)) / scale;
    (x - SUBMIT_X).hypot(y - SUBMIT_Y) <= 23.0
}

fn paint_sign_in(
    ctx: &Context,
    colors: Theme,
    sign: SignIn<'_>,
    solid: bool,
) -> Result<(), CairoError> {
    let palette = colors.colors();
    let light = colors.mode == Mode::Light;
    let frost = if light {
        mix(palette.surface, (0.51, 0.43, 0.36), 0.20)
    } else {
        mix(palette.surface, palette.accent, 0.11)
    };
    let contrast = if light {
        (0.17, 0.13, 0.12)
    } else {
        (0.98, 0.98, 1.0)
    };
    let card_opacity = if solid {
        1.0
    } else if light {
        0.83
    } else {
        0.70
    };
    theme::glass_surface(ctx, (2.0, 2.0, 384.0, 246.0), 37.0, frost, card_opacity)?;

    let center = f64::from(SIGN_WIDTH) / 2.0;
    let badge = mix(frost, palette.accent, if light { 0.28 } else { 0.24 });
    theme::glass_surface(ctx, (center - 33.0, 27.0, 66.0, 66.0), 30.0, badge, 0.79)?;
    theme::ink(ctx, contrast, 0.95);
    ctx.set_line_width(2.0);
    theme::dot(ctx, center, 55.0, 6.0)?;
    ctx.move_to(center - 12.0, 75.0);
    ctx.curve_to(
        center - 11.0,
        64.0,
        center + 11.0,
        64.0,
        center + 12.0,
        75.0,
    );
    ctx.set_line_cap(LineCap::Round);
    ctx.stroke()?;

    theme::font(ctx, 28.0, FontWeight::Bold);
    theme::ink(ctx, contrast, 1.0);
    ctx.save()?;
    ctx.rectangle(24.0, 98.0, 340.0, 48.0);
    ctx.clip();
    centered(ctx, sign.user, center, 130.0)?;
    ctx.restore()?;

    let field_color = mix(frost, contrast, if light { 0.10 } else { 0.05 });
    theme::glass_surface(ctx, FIELD, 28.0, field_color, 0.94)?;
    if sign.dots == 0 {
        theme::font(ctx, 16.0, FontWeight::Normal);
        theme::ink(ctx, contrast, 0.80);
        ctx.move_to(56.0, 194.0);
        ctx.show_text("Password")?;
    } else {
        theme::ink(ctx, contrast, 1.0);
        for index in 0..sign.dots {
            theme::dot(ctx, 58.0 + 8.3 * index as f64, 188.0, 2.6)?;
            ctx.fill()?;
        }
    }

    let button = mix(frost, palette.accent, if light { 0.38 } else { 0.29 });
    theme::glass_surface(
        ctx,
        (SUBMIT_X - 20.0, SUBMIT_Y - 20.0, 40.0, 40.0),
        20.0,
        button,
        1.0,
    )?;
    theme::ink(
        ctx,
        contrast,
        if sign.status == SignInStatus::Checking {
            0.45
        } else {
            0.95
        },
    );
    ctx.set_line_width(1.8);
    ctx.move_to(SUBMIT_X - 7.0, SUBMIT_Y);
    ctx.line_to(SUBMIT_X + 6.5, SUBMIT_Y);
    ctx.move_to(SUBMIT_X + 0.5, SUBMIT_Y - 6.0);
    ctx.line_to(SUBMIT_X + 6.5, SUBMIT_Y);
    ctx.line_to(SUBMIT_X + 0.5, SUBMIT_Y + 6.0);
    ctx.stroke()?;

    let (label, ink) = match sign.status {
        SignInStatus::Incorrect => (
            "Incorrect password",
            if light {
                (0.46, 0.07, 0.11)
            } else {
                (1.0, 0.72, 0.74)
            },
        ),
        SignInStatus::Unavailable => ("Could not verify the password", contrast),
        SignInStatus::Checking => ("Checking…", contrast),
        SignInStatus::Ready if sign.caps_lock => ("Caps Lock is on", contrast),
        SignInStatus::Ready => return Ok(()),
    };
    theme::font(ctx, 12.0, FontWeight::Bold);
    theme::ink(ctx, ink, 1.0);
    centered(ctx, label, center, 235.0)
}

fn centered(ctx: &Context, text: &str, x: f64, y: f64) -> Result<(), CairoError> {
    let extents = ctx.text_extents(text)?;
    ctx.move_to(x - extents.x_bearing() - extents.width() / 2.0, y);
    ctx.show_text(text)
}

pub fn boot_wordmark(path: &Path) -> Result<(), Box<dyn Error>> {
    const WIDTH: u32 = 420;
    const HEIGHT: u32 = 106;
    let mut surface = ImageSurface::create(Format::ARgb32, WIDTH as i32, HEIGHT as i32)?;
    {
        let ctx = Context::new(&surface)?;
        theme::display_font(&ctx, 72.0);
        theme::ink(&ctx, (0.91, 0.95, 1.0), 1.0);
        centered(&ctx, "VANTAGE", f64::from(WIDTH) / 2.0, 78.0)?;
    }
    let pixels = surface.data()?;
    let rgba = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| {
            let argb = u32::from_ne_bytes(*pixel);
            let [a, r, g, b] = argb.to_be_bytes();
            let straight = |value: u8| (u16::from(value) * 255 / u16::from(a.max(1))) as u8;
            [straight(r), straight(g), straight(b), a]
        })
        .collect::<Vec<_>>();
    image::save_buffer(path, &rgba, WIDTH, HEIGHT, image::ColorType::Rgba8)?;
    Ok(())
}

#[cfg(test)]
mod pixel_mask_tests {
    use super::{brighten_clock, mask_aod_pixels, mask_clock_and_date};

    fn masked(original: &[u32], width: usize, phase: usize) -> Vec<u32> {
        let mut pixels: Vec<_> = original.iter().flat_map(|p| p.to_ne_bytes()).collect();
        mask_aod_pixels(&mut pixels, width, phase, false);
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| u32::from_ne_bytes(*p))
            .collect()
    }

    #[test]
    fn compensation_respects_white_ceiling_and_mask() {
        let original = [
            0u32,
            0xff00_0000,
            0x8040_3030,
            0x8080_8080,
            0xc8c8_c8c8,
            0xffff_ffff,
        ];
        let mut bytes: Vec<_> = original.iter().flat_map(|p| p.to_ne_bytes()).collect();
        brighten_clock(&mut bytes);
        let after: Vec<_> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| u32::from_ne_bytes(*p))
            .collect();
        assert_eq!(
            after,
            [
                0,
                0xff00_0000,
                0x8040_3030,
                0xc0c0_c0c0,
                0xffff_ffff,
                0xffff_ffff
            ]
        );
    }

    #[test]
    fn stronger_clock_preserves_previous_date_raster() {
        let width = 56;
        let height = 20;
        let original = vec![255u8; width * height * 4];
        let split = width * 148 / 560 / 4 * 4 * width * 4;
        for phase in 0..4 {
            let mut standard = original.clone();
            let mut stronger = original.clone();
            mask_clock_and_date(&mut standard, width, phase, false);
            mask_clock_and_date(&mut stronger, width, phase, true);
            assert_eq!(standard[split..], stronger[split..]);
            assert_ne!(standard[..split], stronger[..split]);
        }
    }

    #[test]
    fn half_mask_balances_each_phase_and_rotates_diagonals() {
        for width in [1, 2, 5, 13] {
            let original: Vec<u32> = (0..width * 11)
                .map(|i| if i % 5 == 3 { 0 } else { 0x8060_6060 })
                .collect();
            let count = original.iter().filter(|&&v| v != 0).count();
            let mut visits = vec![0; original.len()];
            for phase in 0..4 {
                let mut bytes: Vec<_> = original.iter().flat_map(|p| p.to_ne_bytes()).collect();
                mask_aod_pixels(&mut bytes, width, phase, true);
                let after: Vec<_> = bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| u32::from_ne_bytes(*p))
                    .collect();
                let mut off = 0;
                for (i, (&a, &b)) in original.iter().zip(&after).enumerate() {
                    if a != b {
                        assert_eq!(b, 0x8000_0000);
                        off += 1;
                        visits[i] += 1;
                    }
                }
                assert!((count / 2..=count.div_ceil(2)).contains(&off));
                for y in (0..11).step_by(2) {
                    for x in (0..width).step_by(2) {
                        let mut local_lit = 0usize;
                        let mut local_off = 0;
                        for row in y..(y + 2).min(11) {
                            for col in x..(x + 2).min(width) {
                                let i = row * width + col;
                                local_lit += usize::from(original[i] != 0);
                                local_off += usize::from(original[i] != after[i]);
                            }
                        }
                        assert!((local_lit / 2..=local_lit.div_ceil(2)).contains(&local_off));
                    }
                }
            }
            for (before, visits) in original.into_iter().zip(visits) {
                assert_eq!(visits, if before == 0 { 0 } else { 2 });
            }
        }
        for phase in 0..4 {
            let mut bytes = vec![255u8; 4 * 4];
            mask_aod_pixels(&mut bytes, 2, phase, true);
            let off: Vec<_> = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| u32::from_ne_bytes(*p) == 0xff00_0000)
                .collect();
            assert_eq!(off[0], off[3]);
            assert_eq!(off[1], off[2]);
            assert_ne!(off[0], off[1]);
        }
    }

    #[test]
    fn phase_counts_and_coverage_on_uneven_rasters() {
        for width in [1, 2, 5, 13] {
            let height = 11;
            for lit_count in 0..=width * height {
                let mut original = vec![0; width * height];
                // A full permutation with holes spread across rows and tiles.
                for i in 0..lit_count {
                    let index = i * 17 % original.len();
                    original[index] = 0xffff_ffff;
                }
                let mut visits = vec![0; original.len()];
                for phase in [3, 1, 0, 2] {
                    let pixels = masked(&original, width, phase);
                    let mut count = 0;
                    for (i, (&before, &after)) in original.iter().zip(&pixels).enumerate() {
                        if before != after {
                            assert_eq!((before, after), (0xffff_ffff, 0xff00_0000));
                            visits[i] += 1;
                            count += 1;
                        }
                    }
                    assert!((lit_count / 4..=lit_count.div_ceil(4)).contains(&count));
                }
                for (before, visits) in original.into_iter().zip(visits) {
                    assert_eq!(visits, usize::from(before != 0));
                }
            }
        }
    }

    #[test]
    fn phases_are_locally_dispersed_in_solid_and_partial_tiles() {
        let width = 11;
        let height = 9;
        let original: Vec<_> = (0..height)
            .flat_map(|y| {
                (0..width).map(move |x| {
                    if x < 4 || (x + 2 * y) % 5 > 1 {
                        0xffff_ffff
                    } else {
                        0
                    }
                })
            })
            .collect();

        for phase in 0..4 {
            let pixels = masked(&original, width, phase);
            for size in [2, 4] {
                for y in (0..height).step_by(size) {
                    for x in (0..width).step_by(size) {
                        let mut lit = 0usize;
                        let mut off = 0;
                        for row in y..(y + size).min(height) {
                            for col in x..(x + size).min(width) {
                                let index = row * width + col;
                                lit += usize::from(original[index] != 0);
                                off += usize::from(pixels[index] != original[index]);
                            }
                        }
                        assert!((lit / 4..=lit.div_ceil(4)).contains(&off));
                    }
                }
            }
            // Check across tile borders inside the solid region as well.
            for y in 0..height - 2 {
                for x in 0..3 {
                    let i = y * width + x;
                    let square = [i, i + 1, i + width, i + width + 1];
                    assert_eq!(
                        square
                            .into_iter()
                            .filter(|&i| pixels[i] != original[i])
                            .count(),
                        1
                    );
                }
            }
        }
    }

    #[test]
    fn preserves_edge_alpha_and_leaves_background_untouched() {
        let original = [0, 0x0000_0001, 0x8000_0000, 0xff00_0000, 0x6020_3060];
        let mut masked_phases = 0;
        for phase in 0..4 {
            let pixels = masked(&original, original.len(), phase);
            assert_eq!(pixels[..4], original[..4]);
            if pixels[4] != original[4] {
                assert_eq!(pixels[4], 0x6000_0000);
                masked_phases += 1;
            }
        }
        assert_eq!(masked_phases, 1);
    }
}
