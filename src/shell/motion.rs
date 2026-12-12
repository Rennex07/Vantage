use std::time::{Duration, Instant};

use smithay::utils::{Logical, Point, Rectangle, Size};

use super::{
    launch::App,
    timeline::{Ease, progress},
};

pub const LAUNCH_TIMEOUT: Duration = Duration::from_secs(6);
const LEAVE_DOCK: Duration = Duration::from_millis(145);
const UNFOLD: Duration = Duration::from_millis(330);
const OTHER_OPENING: Duration = Duration::from_millis(230);
pub const CLOSE_DURATION: Duration = Duration::from_millis(190);

pub struct WindowPlacement {
    from: Rectangle<f64, Logical>,
    start: Instant,
}

impl WindowPlacement {
    pub fn new(from: Rectangle<f64, Logical>, now: Instant) -> Self {
        Self { from, start: now }
    }

    pub fn active(&self, now: Instant) -> bool {
        now < self.start + vantage::ui_motion::NAVIGATION
    }

    pub fn rect(
        &self,
        target: Rectangle<f64, Logical>,
        offset: Point<i32, Logical>,
        now: Instant,
    ) -> Rectangle<f64, Logical> {
        if !self.active(now) {
            return target;
        }
        let phase = Ease::Out.sample(progress(now, self.start, vantage::ui_motion::NAVIGATION));
        let from = self.from.loc + offset.to_f64();
        Rectangle::new(
            from + (target.loc - from).upscale(phase),
            self.from.size + (target.size - self.from.size).upscale(phase),
        )
    }
}

pub fn closing_pose(rect: Rectangle<f64, Logical>, start: Instant, now: Instant) -> Pose {
    let p = progress(now, start, CLOSE_DURATION);
    let shape = Ease::Smooth.sample(p);
    let size = rect.size.upscale(1.0 - 0.055 * shape);
    Pose {
        rect: Rectangle::new(
            center(rect) - Point::from((size.w / 2.0, size.h / 2.0))
                + Point::from((0.0, 12.0 * shape)),
            size,
        ),
        opacity: (1.0 - shape) as f32,
        card: None,
    }
}

#[derive(Clone, Copy)]
pub struct Launch {
    pub app: App,
    pub started: Instant,
    pub anchor: Point<f64, Logical>,
    pub workspace: usize,
}

impl Launch {
    pub fn tile(self, now: Instant) -> Rectangle<f64, Logical> {
        let phase = progress(now, self.started, LEAVE_DOCK);
        let lift = Ease::Out.sample(phase);
        let size = Size::from((44.0 - 14.0 * lift, 39.0 - 19.0 * lift));
        let center = self.anchor - Point::from((0.0, 54.0 * lift));
        Rectangle::new(center - Point::from((size.w / 2.0, size.h / 2.0)), size)
    }
}

pub struct Opening {
    start: Instant,
    launch: Option<Launch>,
}

impl Opening {
    pub fn new(now: Instant, launch: Option<Launch>) -> Self {
        let start = launch.map_or(now, |launch| now.max(launch.started + LEAVE_DOCK));
        Self { start, launch }
    }

    pub fn active(&self, now: Instant) -> bool {
        let duration = if self.launch.is_some() {
            UNFOLD
        } else {
            OTHER_OPENING
        };
        now < self.start + duration
    }

    pub fn pose(&self, now: Instant, target: Rectangle<f64, Logical>) -> Pose {
        let Some(launch) = self.launch else {
            let p = Ease::Out.sample(progress(now, self.start, OTHER_OPENING));
            // Reverse the close gesture for windows opened outside the dock.
            let size = target.size.upscale(1.0 - 0.055 * (1.0 - p));
            let inset = (target.size - size).upscale(0.5);
            return Pose {
                rect: Rectangle::new(
                    target.loc + Point::from((inset.w, inset.h + 12.0 * (1.0 - p))),
                    size,
                ),
                opacity: (0.24 + 0.76 * p) as f32,
                card: None,
            };
        };
        if now < self.start {
            return Pose {
                rect: launch.tile(now),
                opacity: 0.0,
                card: Some((launch.app, 1.0)),
            };
        }
        let p = progress(now, self.start, UNFOLD);
        let origin = launch.tile(self.start);
        let from = center(origin);
        let to = center(target);
        let flight = Ease::Smooth.sample((p / 0.46).min(1.0));
        // Ease into expansion without a sudden velocity jump partway through flight.
        let expand = Ease::Smooth.sample(Ease::Out.sample(p * 0.72 + p * p * 0.28));
        let reveal = Ease::Smooth.sample(((p - 0.26) / 0.52).clamp(0.0, 1.0)) as f32;
        let size = origin.size + (target.size - origin.size).upscale(expand);
        let position = from + (to - from).upscale(flight);
        Pose {
            rect: Rectangle::new(position - Point::from((size.w / 2.0, size.h / 2.0)), size),
            opacity: reveal,
            card: (reveal < 1.0).then_some((launch.app, 1.0 - reveal)),
        }
    }
}

pub struct Pose {
    pub rect: Rectangle<f64, Logical>,
    pub opacity: f32,
    pub card: Option<(App, f32)>,
}

fn center(rect: Rectangle<f64, Logical>) -> Point<f64, Logical> {
    rect.loc + Point::from((rect.size.w / 2.0, rect.size.h / 2.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_reversal_starts_at_the_visible_rect() {
        let start = Instant::now();
        let floating = Rectangle::new((200.0, 110.0).into(), (680.0, 460.0).into());
        let maximized = Rectangle::new((0.0, 50.0).into(), (1280.0, 650.0).into());
        let no_offset = (0, 0).into();
        let forward = WindowPlacement::new(floating, start);
        assert_eq!(forward.rect(maximized, no_offset, start), floating);
        let reversal = start + vantage::ui_motion::NAVIGATION / 3;
        let visible = forward.rect(maximized, no_offset, reversal);
        assert!(visible.size.w > floating.size.w && visible.size.w < maximized.size.w);
        let back = WindowPlacement::new(visible, reversal);
        assert_eq!(back.rect(floating, no_offset, reversal), visible);
        let settled = reversal + vantage::ui_motion::NAVIGATION;
        assert!(!back.active(settled));
        assert_eq!(back.rect(floating, no_offset, settled), floating);
    }

    #[test]
    fn closing_pose_starts_exact_and_fades_without_overshoot() {
        let start = Instant::now();
        let rect = Rectangle::new((100.0, 80.0).into(), (800.0, 600.0).into());
        let first = closing_pose(rect, start, start);
        assert_eq!(first.rect, rect);
        assert_eq!(first.opacity, 1.0);
        let half = closing_pose(rect, start, start + CLOSE_DURATION / 2);
        assert!(half.rect.size.w < rect.size.w);
        assert!(half.opacity > 0.0 && half.opacity < 1.0);
        assert!(center(half.rect).y > center(rect).y);
        let end = closing_pose(rect, start, start + CLOSE_DURATION);
        assert_eq!(end.opacity, 0.0);
        assert!(end.rect.size.w > 0.0);
    }

    #[test]
    fn regular_window_opens_from_its_closing_pose() {
        let start = Instant::now();
        let target = Rectangle::new((120.0, 50.0).into(), (800.0, 600.0).into());
        let opening = Opening::new(start, None);
        let closed = closing_pose(target, start, start + CLOSE_DURATION);
        assert_eq!(opening.pose(start, target).rect, closed.rect);
        assert_eq!(opening.pose(start + OTHER_OPENING, target).rect, target);
    }

    #[test]
    fn fast_client_starts_at_the_dock_and_unfolds_into_its_window() {
        let start = Instant::now();
        let launch = Launch {
            app: App::Console,
            started: start,
            anchor: (470.0, 670.0).into(),
            workspace: 0,
        };
        let opening = Opening::new(start, Some(launch));
        let target = Rectangle::new((260.0, 135.0).into(), (760.0, 420.0).into());
        let initial = opening.pose(start, target);
        assert_eq!(center(initial.rect), launch.anchor);
        assert_eq!(initial.opacity, 0.0);
        let flight = opening.pose(start + LEAVE_DOCK + Duration::from_millis(90), target);
        assert!(center(flight.rect).y < launch.tile(start + LEAVE_DOCK).loc.y);
        assert!(flight.rect.size.w < target.size.w);
        let end = start + LEAVE_DOCK + UNFOLD;
        let settled = opening.pose(end, target);
        assert_eq!(settled.rect, target);
        assert_eq!(settled.opacity, 1.0);
        assert!(!opening.active(end));
    }
}
