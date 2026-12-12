use crate::render_backend::{
    FrameShaderExt, RendererShaderExt, SceneError, SceneFrame, SceneRenderer, SceneTexture,
    ShaderParameters, TextureProgram,
};
use std::{
    collections::HashMap,
    error::Error,
    path::Path,
    time::{Duration, Instant},
};

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            Frame, ImportMem, Texture,
            gles::{Uniform, UniformName, UniformType},
        },
    },
    utils::{Logical, Physical, Point, Rectangle, Transform},
};

use vte4::gtk::{cairo::FontWeight, gdk_pixbuf::Pixbuf};

use crate::{
    palette::Theme,
    preferences::{DockAlignment, DockPin},
};

use super::{
    launch::{self, App, Target},
    theme,
    timeline::{Animation, Ease, progress},
};

const RESERVE: f64 = 86.0;
const BASE_WIDTH: f64 = 146.0;
const HEIGHT: f64 = 72.0;
const SLOT_WIDTH: f64 = 62.0;

fn panel_width(pins: usize) -> f64 {
    BASE_WIDTH + (pins + 1) as f64 * SLOT_WIDTH
}

fn fit_scale(output: smithay::utils::Size<i32, Physical>, scale: f64, pins: usize) -> f64 {
    (scale * super::CHROME_SCALE)
        .min(f64::from(output.w) / (panel_width(pins) + 24.0))
        .min(f64::from(output.h) / (HEIGHT + 36.0))
}

pub fn reserve(output: smithay::utils::Size<i32, Physical>, scale: f64, pins: usize) -> i32 {
    (RESERVE * fit_scale(output, scale, pins)).ceil() as i32
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Action {
    Launch(Target),
    Add,
}

pub struct DockHits {
    panel: Rectangle<f64, Logical>,
    width: f64,
    actions: Vec<Action>,
}

impl DockHits {
    pub fn contains(&self, point: smithay::utils::Point<f64, Logical>) -> bool {
        self.panel.contains(point)
    }

    pub fn top(&self) -> f64 {
        self.panel.loc.y
    }

    pub fn anchor(&self, slot: usize) -> Point<f64, Logical> {
        self.panel.loc + self.anchor_offset(slot)
    }

    fn anchor_offset(&self, slot: usize) -> Point<f64, Logical> {
        Point::from((
            (42.0 + SLOT_WIDTH * slot as f64) * self.panel.size.w / self.width,
            35.0 * self.panel.size.h / HEIGHT,
        ))
    }

    pub fn anchor_for(&self, target: &Target) -> Option<Point<f64, Logical>> {
        self.actions
            .iter()
            .position(|action| matches!(action, Action::Launch(app) if app == target))
            .map(|slot| self.anchor(slot))
    }

    pub fn slot_at(&self, point: Point<f64, Logical>) -> Option<usize> {
        let x = (point.x - self.panel.loc.x) * self.width / self.panel.size.w;
        let y = (point.y - self.panel.loc.y) * HEIGHT / self.panel.size.h;
        if (9.0..63.0).contains(&y) {
            for slot in 0..self.actions.len() {
                let center = 42.0 + SLOT_WIDTH * slot as f64;
                if (center - 28.0..center + 28.0).contains(&x) {
                    return Some(slot);
                }
            }
        }
        None
    }

    pub fn action_at(&self, point: Point<f64, Logical>) -> Option<&Action> {
        self.slot_at(point).map(|slot| &self.actions[slot])
    }
}

// The light travels between slots while its intensity fades independently.
// Keep the last location on exit so re-entry never sweeps in from slot zero.
#[derive(Default)]
struct Spotlight {
    position: Animation,
    intensity: Animation,
}

impl Spotlight {
    fn sample(&mut self, slot: Option<usize>, now: Instant, reduced: bool) -> (f32, f32) {
        let duration = if reduced {
            Duration::ZERO
        } else {
            vantage::ui_motion::CONTROL_FEEDBACK
        };
        if let Some(index) = slot {
            let travel = if self.intensity.value(now) == 0.0 {
                Duration::ZERO
            } else {
                duration
            };
            self.position
                .retarget(index as f64, now, travel, Ease::Smooth);
        } else if reduced {
            self.position.settle();
        }
        self.intensity
            .retarget(f64::from(slot.is_some()), now, duration, Ease::Out);
        (
            self.position.value(now) as f32,
            self.intensity.value(now) as f32,
        )
    }

    fn finish_frame(&mut self, now: Instant) {
        self.position.finish_frame(now);
        self.intensity.finish_frame(now);
    }

    fn active(&self) -> bool {
        self.position.is_animating() || self.intensity.is_animating()
    }
}

// Same smooth falloff as dock.frag, so pinned and built-in icons move together.
fn influence((position, intensity): (f32, f32), slot: usize) -> f64 {
    let t = f64::from((position - slot as f32).abs().min(1.0));
    f64::from(intensity) * (1.0 - t * t * (3.0 - 2.0 * t))
}

pub struct DockFrame<'a> {
    pub scale: f64,
    pub alignment: DockAlignment,
    pub now: Instant,
    pub pressed: Option<&'a Action>,
    pub pointer: Point<f64, Logical>,
    pub launching: (f32, f32),
    pub running: &'a [Target],
    pub focused: Option<&'a Target>,
    pub opacity: f32,
    pub solid: bool,
    pub full: bool,
    pub reduce_motion: bool,
    pub theme: Theme,
}

pub struct Dock {
    shader: TextureProgram,
    started: Option<Instant>,
    pins: Vec<DockPin>,
    icon_theme: Theme,
    icons: Vec<SceneTexture>,
    hints: Vec<SceneTexture>,
    add_hint: SceneTexture,
    hover: Spotlight,
    press: Spotlight,
    motion: HashMap<String, (Animation, Animation)>,
}

impl Dock {
    pub fn new(renderer: &mut SceneRenderer) -> Result<Self, Box<dyn Error>> {
        let shader = renderer.compile_shell_texture(
            include_str!("dock.frag"),
            &[
                UniformName::new("wallpaper_origin", UniformType::_2f),
                UniformName::new("wallpaper_step", UniformType::_2f),
                UniformName::new("panel_width", UniformType::_1f),
                UniformName::new("surface_color", UniformType::_3f),
                UniformName::new("pressed", UniformType::_2f),
                UniformName::new("hovered", UniformType::_2f),
                UniformName::new("launching", UniformType::_2f),
                UniformName::new("accent_color", UniformType::_3f),
                UniformName::new("full_quality", UniformType::_1f),
                UniformName::new("solid", UniformType::_1f),
                UniformName::new("reduce_motion", UniformType::_1f),
            ],
        )?;
        Ok(Self {
            shader,
            started: Some(Instant::now()),
            pins: Vec::new(),
            icon_theme: Theme::default(),
            icons: Vec::new(),
            hints: vec![
                hint(renderer, "Console", Theme::default())?,
                hint(renderer, "Files", Theme::default())?,
            ],
            add_hint: hint(renderer, "Add apps", Theme::default())?,
            hover: Spotlight::default(),
            press: Spotlight::default(),
            motion: HashMap::new(),
        })
    }

    pub fn sync_apps(
        &mut self,
        renderer: &mut SceneRenderer,
        pins: &[DockPin],
        palette: Theme,
    ) -> Result<(), Box<dyn Error>> {
        let theme_changed = self.icon_theme != palette;
        if self.pins == pins && !theme_changed {
            return Ok(());
        }
        let mut icons = Vec::new();
        let mut hints = Vec::new();
        for pin in pins {
            if !theme_changed && let Some(index) = self.pins.iter().position(|old| old == pin) {
                icons.push(self.icons[index].clone());
                hints.push(self.hints[App::ALL.len() + index].clone());
                continue;
            }
            let name = launch::desktop_name(&pin.id);
            let icon = pin
                .icon
                .as_deref()
                .and_then(|path| load_icon(renderer, path));
            icons.push(if pin.id == crate::preferences::SETTINGS_APP_ID {
                settings_icon(renderer, palette)?
            } else {
                match icon {
                    Some(texture) => texture,
                    None => fallback_icon(renderer, &name, palette)?,
                }
            });
            hints.push(hint(renderer, &name, palette)?);
        }
        self.motion
            .retain(|id, _| pins.iter().any(|pin| &pin.id == id));
        self.pins = pins.to_vec();
        self.icons = icons;
        if theme_changed {
            self.hints = vec![
                hint(renderer, "Console", palette)?,
                hint(renderer, "Files", palette)?,
            ];
            self.add_hint = hint(renderer, "Add apps", palette)?;
        }
        self.icon_theme = palette;
        self.hints.truncate(App::ALL.len());
        self.hints.extend(hints);
        Ok(())
    }

    pub fn hint(&self, slot: usize) -> &SceneTexture {
        self.hints.get(slot).unwrap_or(&self.add_hint)
    }

    pub fn is_animating(&self) -> bool {
        self.started.is_some()
            || self.hover.active()
            || self.press.active()
            || self
                .motion
                .values()
                .any(|(x, y)| x.is_animating() || y.is_animating())
    }

    pub fn reveal(&self, now: Instant) -> f64 {
        self.started.map_or(1.0, |start| {
            Ease::Out.sample(progress(now, start, vantage::ui_motion::DOCK_REVEAL))
        })
    }

    pub fn finish_frame(&mut self, now: Instant) {
        if self.reveal(now) >= 1.0 {
            self.started = None;
        }
        self.hover.finish_frame(now);
        self.press.finish_frame(now);
        for (x, y) in self.motion.values_mut() {
            x.finish_frame(now);
            y.finish_frame(now);
        }
    }

    pub fn reset_motion(&mut self) {
        self.hover = Spotlight::default();
        self.press = Spotlight::default();
        self.motion.clear();
    }

    pub fn draw(
        &mut self,
        frame: &mut SceneFrame<'_, '_>,
        wallpaper: &SceneTexture,
        bounds: Rectangle<i32, Physical>,
        view: DockFrame<'_>,
    ) -> Result<Option<DockHits>, SceneError> {
        let reveal = if view.reduce_motion {
            1.0
        } else {
            self.reveal(view.now)
        };
        let opacity = reveal as f32 * view.opacity;
        let panel_width = panel_width(self.pins.len());
        let scale = fit_scale(bounds.size, view.scale, self.pins.len());
        let width = (panel_width * scale).round() as i32;
        let height = (HEIGHT * scale).round() as i32;
        let bottom = ((12.0 - 30.0 * (1.0 - reveal)) * scale).round() as i32;
        if width == 0 || height == 0 || reveal == 0.0 {
            return Ok(None);
        }
        let gap = (12.0 * scale).round() as i32;
        let x = match view.alignment {
            DockAlignment::Left => gap,
            DockAlignment::Center => (bounds.size.w - width) / 2,
            DockAlignment::Right => bounds.size.w - width - gap,
        };
        let panel = Rectangle::new(
            (x, bounds.size.h - height - bottom).into(),
            (width, height).into(),
        );

        let source = crate::wallpaper::cover(wallpaper.size(), bounds.size);
        let pixels_per_screen_pixel = (
            source.size.w / f64::from(bounds.size.w),
            source.size.h / f64::from(bounds.size.h),
        );
        let region = Rectangle::new(
            (
                source.loc.x + f64::from(panel.loc.x) * pixels_per_screen_pixel.0,
                source.loc.y + f64::from(panel.loc.y) * pixels_per_screen_pixel.1,
            )
                .into(),
            (
                f64::from(panel.size.w) * pixels_per_screen_pixel.0,
                f64::from(panel.size.h) * pixels_per_screen_pixel.1,
            )
                .into(),
        );
        let texture_size = wallpaper.size().to_f64();
        let origin = (
            (region.loc.x / texture_size.w) as f32,
            (region.loc.y / texture_size.h) as f32,
        );
        let step = (
            (region.size.w / panel_width / texture_size.w) as f32,
            (region.size.h / HEIGHT / texture_size.h) as f32,
        );
        // The entrance can start below the output. Damage is local to the panel.
        let Some(visible) = panel.intersection(bounds) else {
            return Ok(None);
        };
        let hits = DockHits {
            panel: panel.to_f64().to_logical(1.0),
            width: panel_width,
            actions: App::ALL
                .into_iter()
                .map(|app| Action::Launch(Target::BuiltIn(app)))
                .chain(
                    self.pins
                        .iter()
                        .map(|pin| Action::Launch(Target::Desktop(pin.id.clone()))),
                )
                .chain(std::iter::once(Action::Add))
                .collect(),
        };
        let pressed = view
            .pressed
            .and_then(|pressed| hits.actions.iter().position(|action| action == pressed));
        let hovered = hits.slot_at(view.pointer);
        let light = self.hover.sample(hovered, view.now, view.reduce_motion);
        let pressure = self.press.sample(pressed, view.now, view.reduce_motion);
        let colors = view.theme.colors();
        let gpu = |(r, g, b)| (r as f32, g as f32, b as f32);
        frame.render_shell_texture(
            wallpaper,
            region,
            panel,
            &[Rectangle::new(visible.loc - panel.loc, visible.size)],
            ShaderParameters {
                program: &self.shader,
                alpha: opacity,
                uniforms: &[
                    Uniform::new("wallpaper_origin", origin),
                    Uniform::new("wallpaper_step", step),
                    Uniform::new("panel_width", panel_width as f32),
                    Uniform::new("surface_color", gpu(colors.surface)),
                    Uniform::new("pressed", pressure),
                    Uniform::new("accent_color", gpu(colors.accent)),
                    Uniform::new("full_quality", f32::from(view.full)),
                    Uniform::new("hovered", light),
                    Uniform::new("launching", view.launching),
                    Uniform::new("solid", if view.solid { 1.0_f32 } else { 0.0_f32 }),
                    Uniform::new(
                        "reduce_motion",
                        if view.reduce_motion { 1.0_f32 } else { 0.0_f32 },
                    ),
                ],
            },
        )?;
        let dragging = pressed
            .filter(|&slot| slot >= App::ALL.len() && slot < App::ALL.len() + self.icons.len())
            .filter(|&slot| {
                (view.pointer - hits.anchor(slot)).to_f64().x.abs() > 10.0 * scale
                    || (view.pointer.y - hits.anchor(slot).y).abs() > 10.0 * scale
            });
        let drop_slot = hovered
            .filter(|&slot| slot >= App::ALL.len() && slot < App::ALL.len() + self.icons.len());
        let mut animated_centers = HashMap::new();
        let indices = (0..self.icons.len())
            .filter(|index| dragging != Some(App::ALL.len() + index))
            .chain(dragging.map(|slot| slot - App::ALL.len()));
        for index in indices {
            let icon = &self.icons[index];
            let slot = App::ALL.len() + index;
            let preview_slot = match (dragging, drop_slot) {
                (Some(from), Some(to)) if from < to && slot > from && slot <= to => slot - 1,
                (Some(from), Some(to)) if from > to && slot >= to && slot < from => slot + 1,
                _ => slot,
            };
            // The reveal moves the whole dock. Track reorder and hover within it
            // so that the reveal itself cannot restart each icon's transition.
            let mut center = hits.anchor_offset(preview_slot);
            let mut icon_scale = scale;
            if dragging == Some(slot) {
                center = view.pointer - hits.panel.loc;
            }
            let track = self
                .motion
                .entry(self.pins[index].id.clone())
                .or_insert_with(|| {
                    let mut x = Animation::default();
                    let mut y = Animation::default();
                    x.retarget(center.x, view.now, Duration::ZERO, Ease::Out);
                    y.retarget(center.y, view.now, Duration::ZERO, Ease::Out);
                    (x, y)
                });
            let duration = if view.reduce_motion || dragging == Some(slot) {
                Duration::ZERO
            } else {
                vantage::ui_motion::DOCK_REORDER
            };
            track.0.retarget(center.x, view.now, duration, Ease::Out);
            track.1.retarget(center.y, view.now, duration, Ease::Out);
            center =
                hits.panel.loc + Point::from((track.0.value(view.now), track.1.value(view.now)));
            if dragging != Some(slot) && !view.reduce_motion {
                let hover = influence(light, slot);
                let down = influence(pressure, slot);
                center.y += (3.5 * down - 4.0 * hover) * scale;
                icon_scale *= 1.0 + 0.09 * hover - 0.14 * down;
            }
            animated_centers.insert(slot, center);
            let ratio = icon_scale * 30.0 / f64::from(icon.size().w.max(icon.size().h));
            let size = icon.size().to_f64().upscale(ratio).to_i32_round();
            let destination = Rectangle::new(
                (
                    center.x.round() as i32 - size.w / 2,
                    center.y.round() as i32 - size.h / 2,
                )
                    .into(),
                (size.w, size.h).into(),
            );
            if let Some(visible) = destination.intersection(bounds) {
                Frame::render_texture_from_to(
                    frame,
                    icon,
                    Rectangle::from_size(icon.size().to_f64()),
                    destination,
                    &[Rectangle::new(visible.loc - destination.loc, visible.size)],
                    &[],
                    Transform::Normal,
                    opacity,
                )?;
            }
        }
        for (slot, action) in hits.actions.iter().enumerate() {
            let Action::Launch(target) = action else {
                continue;
            };
            if !view.running.contains(target) {
                continue;
            }
            let center = animated_centers
                .get(&slot)
                .copied()
                .unwrap_or_else(|| hits.anchor(slot));
            let width = if view.focused == Some(target) {
                11.0
            } else {
                5.0
            };
            let width = (width * scale).round().max(2.0) as i32;
            let height = (2.0 * scale).round().max(1.0) as i32;
            let rect = Rectangle::new(
                (
                    center.x.round() as i32 - width / 2,
                    (center.y + 26.0 * scale).round() as i32,
                )
                    .into(),
                (width, height).into(),
            );
            if let Some(visible) = rect.intersection(bounds) {
                let (r, g, b) = colors.accent;
                frame.draw_solid(
                    visible,
                    &[Rectangle::from_size(visible.size)],
                    [
                        r as f32 * opacity,
                        g as f32 * opacity,
                        b as f32 * opacity,
                        opacity,
                    ]
                    .into(),
                )?;
            }
        }
        Ok(Some(hits))
    }
}

fn load_icon(renderer: &mut SceneRenderer, path: &Path) -> Option<SceneTexture> {
    if !path.is_file() {
        return None;
    }
    let icon = Pixbuf::from_file_at_scale(path, 96, 96, true).ok()?;
    let (width, height) = (icon.width() as usize, icon.height() as usize);
    let (stride, channels) = (icon.rowstride() as usize, icon.n_channels() as usize);
    let pixels = icon.read_pixel_bytes();
    let mut rgba = Vec::with_capacity(width * height * 4);
    for row in (0..height).map(|index| &pixels[index * stride..index * stride + width * channels]) {
        for pixel in row.chunks_exact(channels) {
            let alpha = pixel.get(3).copied().unwrap_or(255);
            rgba.extend(
                pixel[..3]
                    .iter()
                    .map(|value| ((u16::from(*value) * u16::from(alpha) + 127) / 255) as u8),
            );
            rgba.push(alpha);
        }
    }
    renderer
        .import_memory(
            &rgba,
            Fourcc::Abgr8888,
            (icon.width(), icon.height()).into(),
            false,
        )
        .ok()
}

fn settings_icon(
    renderer: &mut SceneRenderer,
    palette: Theme,
) -> Result<SceneTexture, Box<dyn Error>> {
    theme::texture(renderer, (32, 32).into(), |ctx| {
        use std::f64::consts::TAU;
        theme::ink(ctx, palette.colors().text, 1.0);
        for tooth in 0..8 {
            ctx.save()?;
            ctx.translate(16.0, 16.0);
            ctx.rotate(f64::from(tooth) * TAU / 8.0);
            ctx.rectangle(-2.0, -14.0, 4.0, 6.0);
            ctx.fill()?;
            ctx.restore()?;
        }
        ctx.arc(16.0, 16.0, 10.5, 0.0, TAU);
        ctx.new_sub_path();
        ctx.arc_negative(16.0, 16.0, 4.6, TAU, 0.0);
        ctx.fill()
    })
}
fn fallback_icon(
    renderer: &mut SceneRenderer,
    name: &str,
    palette: Theme,
) -> Result<SceneTexture, Box<dyn Error>> {
    let letter = name
        .chars()
        .find(|ch| ch.is_alphanumeric())
        .map_or_else(|| "?".into(), |ch| ch.to_uppercase().collect::<String>());
    theme::texture(renderer, (32, 32).into(), |context| {
        let colors = palette.colors();
        theme::frost_surface(
            context,
            (1.0, 1.0, 30.0, 30.0),
            9.0,
            colors.surface,
            colors.text,
            0.96,
        )?;
        theme::font(context, 16.0, FontWeight::Bold);
        theme::ink(context, colors.text, 1.0);
        let width = context.text_extents(&letter)?.x_advance();
        context.move_to((32.0 - width) / 2.0, 22.0);
        context.show_text(&letter)
    })
}

fn hint(
    renderer: &mut SceneRenderer,
    name: &str,
    palette: Theme,
) -> Result<SceneTexture, Box<dyn Error>> {
    let name: String = name.chars().filter(|ch| !ch.is_control()).collect();
    let width = (24 + 11 * name.chars().count().min(26) as i32).max(76);
    theme::texture(renderer, (width, 34).into(), |context| {
        let colors = palette.colors();
        theme::frost_surface(
            context,
            (1.0, 1.0, f64::from(width) - 2.0, 32.0),
            9.0,
            colors.surface,
            colors.text,
            0.96,
        )?;
        theme::font(context, 15.0, FontWeight::Bold);
        theme::ink(context, colors.text, 1.0);
        let label = theme::fit_text(context, &name, f64::from(width - 20))?;
        let label_width = context.text_extents(&label)?.x_advance();
        context.move_to((f64::from(width) - label_width) / 2.0, 22.0);
        context.show_text(&label)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spotlight_reverses_continuously_and_stops_at_rest() {
        let mut light = Spotlight::default();
        let now = Instant::now();
        let d = vantage::ui_motion::CONTROL_FEEDBACK;
        assert_eq!(light.sample(Some(3), now, false), (3.0, 0.0));
        let next = now + d;
        light.sample(Some(2), next, false);
        let middle = next + d / 2;
        let halfway = light.sample(Some(2), middle, false);
        assert_eq!(influence(halfway, 2), 0.5);
        assert_eq!(influence(halfway, 3), 0.5);
        assert_eq!(light.sample(Some(3), middle, false), halfway);
        light.sample(None, middle, false);
        light.finish_frame(middle + d);
        assert!(!light.active());
        assert_eq!(light.sample(Some(1), middle + d, true), (1.0, 1.0));
        assert_eq!(light.sample(None, middle + d, true), (1.0, 0.0));
        assert!(!light.active());
    }

    #[test]
    fn reveal_moves_the_hit_anchor_without_retargeting_the_icon_track() {
        let mut hits = DockHits {
            panel: Rectangle::new((400.0, 670.0).into(), (320.0, 81.0).into()),
            width: panel_width(1),
            actions: vec![Action::Add; 4],
        };
        let now = Instant::now();
        let duration = vantage::ui_motion::DOCK_REORDER;
        let normal = hits.anchor_offset(2).y;
        let hovered = normal - 2.0;
        let mut track = Animation::default();
        track.retarget(normal, now, Duration::ZERO, Ease::Out);
        track.retarget(hovered, now, duration, Ease::Out);

        hits.panel.loc.y -= 25.0;
        let later = now + duration / 2;
        track.retarget(hits.anchor_offset(2).y - 2.0, later, duration, Ease::Out);

        assert_eq!(track.value(now + duration), hovered);
        assert_eq!(hits.anchor(2).y, hits.panel.loc.y + normal);
        assert_eq!(hits.slot_at(hits.anchor(2)), Some(2));
    }
}
