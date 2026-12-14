use super::{
    status::{Icon, draw_icon},
    theme,
    timeline::{Animation, Ease},
};
use crate::{
    palette::Theme,
    render_backend::{SceneRenderer, SceneTexture},
    system_controls::Feedback,
};
use std::{
    error::Error,
    time::{Duration, Instant},
};
use vte4::gtk::cairo::FontWeight;

pub const SIZE: (i32, i32) = (292, 68);
const TRACK: f64 = 226.;
const ENTER: Duration = Duration::from_millis(150);
const HOLD: Duration = Duration::from_millis(1200);
const EXIT: Duration = Duration::from_millis(180);

fn level(event: Feedback) -> Option<u8> {
    match event {
        Feedback::Volume(value, _) | Feedback::Brightness(value) | Feedback::Keyboard(value) => {
            value
        }
        Feedback::Microphone(_) => None,
    }
}

#[derive(Default)]
pub struct Overlay {
    event: Option<Feedback>,
    hide_at: Option<Instant>,
    opacity: Animation,
    fill: Animation,
}

impl Overlay {
    pub fn show(&mut self, event: Feedback, previous: Option<u8>, now: Instant, reduced: bool) {
        let continuing = self.opacity.value(now) > 0.
            && self.event.is_some_and(|old| {
                std::mem::discriminant(&old) == std::mem::discriminant(&event)
                    && level(old).is_some()
            });
        if let Some(value) = level(event) {
            if !continuing {
                self.fill.retarget(
                    f64::from(previous.unwrap_or(value)),
                    now,
                    Duration::ZERO,
                    Ease::Out,
                );
            }
            self.fill.retarget(
                f64::from(value),
                now,
                if reduced {
                    Duration::ZERO
                } else {
                    vantage::ui_motion::SLIDER
                },
                Ease::Out,
            );
        } else {
            self.fill.settle();
        }
        self.event = Some(event);
        let enter = if reduced { Duration::ZERO } else { ENTER };
        self.opacity.retarget(1., now, enter, Ease::Out);
        self.hide_at = Some(now + enter + HOLD);
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.hide_at
    }

    pub fn expire(&mut self, now: Instant, reduced: bool) -> bool {
        if self.hide_at.is_some_and(|end| now >= end) {
            self.hide_at = None;
            self.opacity.retarget(
                0.,
                now,
                if reduced { Duration::ZERO } else { EXIT },
                Ease::Smooth,
            );
            true
        } else {
            false
        }
    }

    pub fn animating(&self) -> bool {
        self.opacity.is_animating() || self.fill.is_animating()
    }

    pub fn sample(&mut self, now: Instant, reduced: bool) -> Option<(Feedback, u16, f32)> {
        if reduced {
            self.opacity.settle();
            self.fill.settle();
        }
        self.opacity.finish_frame(now);
        self.fill.finish_frame(now);
        let alpha = self.opacity.value(now) as f32;
        if alpha <= 0. && self.hide_at.is_none() {
            self.event = None;
        }
        Some((
            self.event?,
            (self.fill.value(now) * TRACK * 2. / 100.).round() as u16,
            alpha,
        ))
    }
}

#[derive(Default)]
pub struct Cache(Option<(Feedback, u16, Theme, SceneTexture)>);

impl Cache {
    pub fn texture(
        &mut self,
        renderer: &mut SceneRenderer,
        theme: Theme,
        event: Feedback,
        pixels: u16,
    ) -> Result<SceneTexture, Box<dyn Error>> {
        if let Some((old, fill, palette, image)) = &self.0
            && (*old, *fill, *palette) == (event, pixels, theme)
        {
            return Ok(image.clone());
        }
        let colors = theme.colors();
        let (icon, label, state) = match event {
            Feedback::Volume(_, muted) => (
                if muted || level(event) == Some(0) {
                    Icon::VolumeMuted
                } else {
                    Icon::Volume
                },
                "Volume",
                muted.then_some("Muted"),
            ),
            Feedback::Brightness(_) => (Icon::Brightness, "Brightness", None),
            Feedback::Keyboard(_) => (Icon::Keyboard, "Keyboard light", None),
            Feedback::Microphone(muted) => (
                Icon::Microphone,
                "Microphone",
                muted.map(|m| if m { "Muted" } else { "On" }),
            ),
        };
        let value = level(event);
        let detail = match value {
            Some(v) if state.is_some() => format!("Muted · {v}%"),
            Some(v) => format!("{v}%"),
            None => state.unwrap_or("Unavailable").to_owned(),
        };
        let image = theme::texture(renderer, (SIZE.0 * 2, SIZE.1 * 2).into(), |ctx| {
            ctx.scale(2., 2.);
            theme::frost_surface(
                ctx,
                (1., 1., 290., 66.),
                12.,
                colors.base,
                colors.text,
                0.98,
            )?;
            draw_icon(ctx, icon, 25., 34., colors.text)?;
            let baseline = if value.is_some() { 29. } else { 39. };
            theme::font(ctx, 15., FontWeight::Bold);
            theme::ink(ctx, colors.text, 1.);
            ctx.move_to(46., baseline);
            ctx.show_text(label)?;
            theme::font(ctx, 14., FontWeight::Normal);
            ctx.move_to(272. - ctx.text_extents(&detail)?.x_advance(), baseline);
            ctx.show_text(&detail)?;
            if value.is_some() {
                theme::rounded(ctx, (46., 43., TRACK, 6.), 3.);
                theme::ink(ctx, colors.muted, 0.28);
                ctx.fill()?;
                let width = f64::from(pixels) / 2.;
                if width > 0. {
                    theme::rounded(ctx, (46., 43., width, 6.), 3.0_f64.min(width / 2.));
                    theme::ink(ctx, colors.accent, if state.is_some() { 0.5 } else { 1. });
                    ctx.fill()?;
                }
            }
            Ok(())
        })?;
        self.0 = Some((event, pixels, theme, image.clone()));
        Ok(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reverse_in_place_and_interrupt_exit() {
        let mut overlay = Overlay::default();
        let t = Instant::now();
        overlay.show(Feedback::Brightness(Some(90)), Some(50), t, false);
        let midway = t + Duration::from_millis(45);
        let (_, width, alpha) = overlay.sample(midway, false).unwrap();
        assert!(width > 226 && width < 407 && alpha > 0. && alpha < 1.);
        overlay.show(Feedback::Brightness(Some(30)), None, midway, false);
        assert_eq!(overlay.sample(midway, false).unwrap().1, width);
        overlay.sample(midway + ENTER, false);
        assert!(!overlay.animating());
        let end = midway + ENTER + HOLD;
        assert!(overlay.expire(end, false));
        let resume = end + EXIT / 2;
        let fading = overlay.sample(resume, false).unwrap().2;
        overlay.show(Feedback::Volume(Some(20), false), Some(15), resume, false);
        let (_, new_width, opacity) = overlay.sample(resume, false).unwrap();
        assert_eq!(new_width, 68);
        assert_eq!(opacity, fading);
        assert!(opacity > 0. && opacity < 1.);
        let end = overlay.deadline().unwrap();
        overlay.expire(end, false);
        assert!(overlay.sample(end + EXIT, false).is_none());
        assert!(!overlay.animating());
    }

    #[test]
    fn reduced_motion_keeps_feedback_without_frame_loop() {
        let mut overlay = Overlay::default();
        let now = Instant::now();
        overlay.show(Feedback::Microphone(None), None, now, true);
        assert_eq!(overlay.sample(now, true).unwrap().2, 1.);
        assert!(!overlay.animating());
        assert!(overlay.expire(now + HOLD, true));
        assert!(overlay.sample(now + HOLD, true).is_none());
    }
}
