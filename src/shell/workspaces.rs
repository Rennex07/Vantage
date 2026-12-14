use std::time::{Duration, Instant};

use vantage::ui_motion::WORKSPACE_SWITCH;

use super::timeline::{Animation, Ease};

pub const WORKSPACE_COUNT: usize = 3;

#[derive(Default)]
pub struct Workspaces {
    pub active: usize,
    slide: Animation,
    wheel: f64,
}

impl Workspaces {
    pub fn reset_wheel(&mut self) {
        self.wheel = 0.0;
    }

    pub fn scroll(&mut self, delta: f64) -> Option<usize> {
        if !delta.is_finite() || delta == 0.0 {
            return None;
        }
        if self.wheel.signum() != delta.signum() {
            self.reset_wheel();
        }
        self.wheel += delta;
        // High-resolution wheels report fractions of a 120-unit detent.
        let steps = (self.wheel / 120.0).trunc() as isize;
        self.wheel %= 120.0;
        let next = self
            .active
            .saturating_add_signed(steps)
            .min(WORKSPACE_COUNT - 1);
        (next != self.active).then_some(next)
    }

    pub fn select(&mut self, index: usize, now: Instant, animate: bool) {
        if index >= WORKSPACE_COUNT || index == self.active {
            return;
        }
        let target = index as f64;
        let distance = (target - self.slide.value(now)).abs();
        // Full workspace switches retain their normal duration. A small
        // reversal should not spend another full 300 ms crawling back.
        let duration = if animate {
            WORKSPACE_SWITCH.mul_f64(distance.clamp(0.30, 1.0))
        } else {
            Duration::ZERO
        };
        self.slide.retarget(target, now, duration, Ease::Smooth);
        self.active = index;
    }

    pub fn position(&self, now: Instant) -> f64 {
        self.slide.value(now)
    }

    pub fn is_animating(&self) -> bool {
        self.slide.is_animating()
    }

    pub fn finish_frame(&mut self, now: Instant) {
        self.slide.finish_frame(now);
    }

    pub fn settle(&mut self) {
        self.slide.settle();
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SwipeAction {
    Workspace(usize),
    Up,
    Down,
}

#[derive(Default)]
pub struct Swipe {
    delta: Option<(f64, f64)>,
}
impl Swipe {
    pub fn begin(&mut self, fingers: u32, eligible: bool) {
        self.delta = (fingers == 3 && eligible).then_some((0.0, 0.0));
    }
    pub fn update(&mut self, x: f64, y: f64) {
        if let Some((dx, dy)) = &mut self.delta {
            *dx += x;
            *dy += y;
        }
    }
    pub fn cancel(&mut self) {
        self.delta = None;
    }
    pub fn end(&mut self, cancelled: bool, current: usize) -> Option<SwipeAction> {
        let (x, y) = self.delta.take()?;
        if cancelled || !x.is_finite() || !y.is_finite() {
            return None;
        }
        if y.abs() >= 70.0 && y.abs() >= x.abs() * 1.5 {
            return Some(if y < 0.0 {
                SwipeAction::Up
            } else {
                SwipeAction::Down
            });
        }
        if x.abs() < 70.0 || x.abs() < y.abs() * 1.5 {
            return None;
        }
        let next = current.checked_add_signed(if x < 0.0 { 1 } else { -1 })?;
        (next < WORKSPACE_COUNT).then_some(SwipeAction::Workspace(next))
    }
}

/// Three-finger spread opens overview; pinch inward returns to the desktop.
#[derive(Default)]
pub struct Pinch {
    scale: Option<f64>,
}
impl Pinch {
    pub fn begin(&mut self, fingers: u32, eligible: bool) {
        self.scale = (fingers == 3 && eligible).then_some(1.0);
    }
    pub fn update(&mut self, scale: f64) {
        if self.scale.is_some() {
            self.scale = (scale.is_finite() && scale > 0.0).then_some(scale);
        }
    }
    pub fn cancel(&mut self) {
        self.scale = None;
    }
    pub fn end(&mut self, cancelled: bool) -> Option<bool> {
        let scale = self.scale.take()?;
        if cancelled {
            None
        } else if scale >= 1.20 {
            Some(true)
        } else if scale <= 0.83 {
            Some(false)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overview_pinch_checks_scale_fingers_and_cancellation() {
        let mut p = Pinch::default();
        for (fingers, scale, cancelled, result) in [
            (3, 1.3, false, Some(true)),
            (3, 0.7, false, Some(false)),
            (2, 1.4, false, None),
            (3, 1.1, false, None),
            (3, 1.4, true, None),
            (3, f64::NAN, false, None),
        ] {
            p.begin(fingers, true);
            p.update(scale);
            assert_eq!(p.end(cancelled), result);
        }
        p.begin(3, true);
        p.cancel();
        p.update(1.5);
        assert_eq!(p.end(false), None);
    }

    #[test]
    fn three_finger_swipe_checks_direction_threshold_cancel_and_edges() {
        let mut s = Swipe::default();
        s.begin(3, true);
        s.update(-80.0, 5.0);
        assert_eq!(s.end(false, 0), Some(SwipeAction::Workspace(1)));
        s.begin(3, true);
        s.update(90.0, 0.0);
        assert_eq!(s.end(false, 1), Some(SwipeAction::Workspace(0)));
        s.begin(2, true);
        s.update(-100.0, 0.0);
        assert_eq!(s.end(false, 0), None);
        s.begin(3, true);
        s.update(-100.0, 0.0);
        assert_eq!(s.end(true, 0), None);
        s.begin(3, true);
        s.update(-100.0, 100.0);
        assert_eq!(s.end(false, 0), None);
        s.begin(3, true);
        s.update(-100.0, 0.0);
        s.update(90.0, 0.0);
        assert_eq!(s.end(false, 0), None);
        s.begin(3, true);
        s.update(-100.0, 0.0);
        assert_eq!(s.end(false, 2), None);
    }

    #[test]
    fn vertical_swipes_require_a_clear_direction_and_fire_once() {
        let mut swipe = Swipe::default();
        for (x, y, expected) in [
            (5., -70., Some(SwipeAction::Up)),
            (-20., 90., Some(SwipeAction::Down)),
            (50., 70., None),
            (0., 69., None),
            (0., f64::INFINITY, None),
        ] {
            swipe.begin(3, true);
            swipe.update(x, y);
            assert_eq!(swipe.end(false, 1), expected);
            assert_eq!(swipe.end(false, 1), None);
        }
        swipe.begin(3, true);
        swipe.update(0., -150.);
        assert_eq!(swipe.end(true, 1), None);
    }

    #[test]
    fn wheel_accumulates_detents_and_stops_at_edges() {
        let mut spaces = Workspaces::default();
        assert_eq!(spaces.scroll(-120.0), None);
        assert_eq!(spaces.scroll(60.0), None);
        assert_eq!(spaces.scroll(60.0), Some(1));
        spaces.select(1, Instant::now(), false);
        assert_eq!(spaces.scroll(30.0), None);
        assert_eq!(spaces.scroll(-120.0), Some(0));
        assert_eq!(spaces.scroll(360.0), Some(2));
        assert_eq!(spaces.scroll(f64::NAN), None);
        spaces.reset_wheel();
        assert_eq!(spaces.scroll(90.0), None);
    }

    #[test]
    fn short_workspace_reversal_finishes_without_full_switch_delay() {
        let start = Instant::now();
        let mut workspaces = Workspaces::default();
        workspaces.select(1, start, true);
        let reversal = start + WORKSPACE_SWITCH / 5;
        let visible = workspaces.position(reversal);
        assert!(visible > 0.0 && visible < 0.3);
        workspaces.select(0, reversal, true);
        assert_eq!(workspaces.position(reversal), visible);
        assert_eq!(
            workspaces.position(reversal + Duration::from_millis(90)),
            0.0
        );
        workspaces.finish_frame(reversal + Duration::from_millis(90));
        assert!(!workspaces.is_animating());
    }

    #[test]
    fn switching_again_continues_from_the_visible_position() {
        let start = Instant::now();
        let midway = start + WORKSPACE_SWITCH / 2;
        let mut workspaces = Workspaces::default();
        workspaces.select(2, start, true);
        assert_eq!(workspaces.position(midway), 1.0);
        workspaces.select(0, midway, true);
        assert_eq!(workspaces.position(midway), 1.0);
        assert_eq!(workspaces.position(midway + WORKSPACE_SWITCH), 0.0);
        workspaces.finish_frame(midway + WORKSPACE_SWITCH);
        assert!(!workspaces.is_animating());
    }
}
