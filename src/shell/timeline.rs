use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub enum Ease {
    Out,
    Smooth,
}

impl Ease {
    pub fn sample(self, phase: f64) -> f64 {
        match self {
            Self::Out => 1.0 - (1.0 - phase).powi(3),
            Self::Smooth => phase * phase * (3.0 - 2.0 * phase),
        }
    }
}

pub fn progress(now: Instant, start: Instant, duration: Duration) -> f64 {
    if duration.is_zero() {
        return 1.0;
    }
    (now.saturating_duration_since(start).as_secs_f64() / duration.as_secs_f64()).min(1.0)
}

pub struct Transition {
    from: f64,
    to: f64,
    start: Instant,
    duration: Duration,
    initial_velocity: f64,
    lower: f64,
    upper: f64,
}

impl Transition {
    pub fn new(from: f64, to: f64, start: Instant, duration: Duration, easing: Ease) -> Self {
        let velocity = if duration.is_zero() {
            0.0
        } else {
            match easing {
                Ease::Out => 3.0 * (to - from) / duration.as_secs_f64(),
                Ease::Smooth => 0.0,
            }
        };
        Self::with_velocity(
            from,
            to,
            start,
            duration,
            velocity,
            from.min(to),
            from.max(to),
        )
    }

    fn with_velocity(
        from: f64,
        to: f64,
        start: Instant,
        mut duration: Duration,
        velocity: f64,
        lower: f64,
        upper: f64,
    ) -> Self {
        // Keep the Bezier control points in the union of the old and new
        // ranges. This preserves speed on reversal without unbounded overshoot.
        if velocity != 0.0 {
            let room = if velocity > 0.0 {
                upper - from
            } else {
                from - lower
            };
            let limit = (3.0 * room.max(0.0) / velocity.abs()).max(0.0);
            duration = duration.min(Duration::from_secs_f64(limit.min(duration.as_secs_f64())));
        }
        Self {
            from,
            to,
            start,
            duration,
            initial_velocity: velocity,
            lower,
            upper,
        }
    }

    fn velocity(&self, now: Instant) -> f64 {
        if self.duration.is_zero() || self.finished(now) || now < self.start {
            return 0.0;
        }
        let t = progress(now, self.start, self.duration);
        let d = self.duration.as_secs_f64();
        6.0 * t * (1.0 - t) * (self.to - self.from) / d
            + (1.0 - 4.0 * t + 3.0 * t * t) * self.initial_velocity
    }

    pub fn value(&self, now: Instant) -> f64 {
        let phase = progress(now, self.start, self.duration);
        if phase == 1.0 {
            return self.to;
        }
        let t = phase;
        self.from
            + (self.to - self.from) * (t * t * (3.0 - 2.0 * t))
            + self.initial_velocity * self.duration.as_secs_f64() * t * (1.0 - t) * (1.0 - t)
    }

    pub fn finished(&self, now: Instant) -> bool {
        progress(now, self.start, self.duration) == 1.0
    }
}

#[derive(Default)]
pub struct Animation {
    target: f64,
    transition: Option<Transition>,
}

impl Animation {
    pub fn value(&self, now: Instant) -> f64 {
        self.transition
            .as_ref()
            .map_or(self.target, |track| track.value(now))
    }

    pub fn retarget(&mut self, target: f64, now: Instant, duration: Duration, easing: Ease) {
        if duration.is_zero() {
            self.target = target;
            self.settle();
        } else if target != self.target {
            let from = self.value(now);
            let previous = self
                .transition
                .as_ref()
                .filter(|track| !track.finished(now));
            self.transition = if let Some(track) = previous {
                let velocity = track.velocity(now);
                Some(Transition::with_velocity(
                    from,
                    target,
                    now,
                    duration,
                    velocity,
                    track.lower.min(target),
                    track.upper.max(target),
                ))
            } else {
                (from != target).then(|| Transition::new(from, target, now, duration, easing))
            };
            self.target = target;
        }
    }

    pub fn is_animating(&self) -> bool {
        self.transition.is_some()
    }

    pub fn finish_frame(&mut self, now: Instant) {
        if self
            .transition
            .as_ref()
            .is_some_and(|track| track.finished(now))
        {
            self.settle();
        }
    }

    pub fn settle(&mut self) {
        self.transition = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_retargeted_transition_keeps_the_current_pose() {
        let now = Instant::now();
        let duration = Duration::from_millis(200);
        let forward = Transition::new(0.0, 1.0, now, duration, Ease::Out);
        let reverse_at = now + duration / 2;
        let visible = forward.value(reverse_at);
        let reverse = Transition::new(visible, 0.0, reverse_at, duration, Ease::Out);
        assert_eq!(reverse.value(reverse_at), visible);
        assert!(reverse.value(reverse_at + duration / 2) < visible);
        assert_eq!(reverse.value(reverse_at + duration), 0.0);
        assert!(reverse.finished(reverse_at + duration));
    }

    #[test]
    fn clock_samples_before_start_and_immediate_transitions_are_defined() {
        let now = Instant::now();
        let duration = Duration::from_millis(100);
        let forward = Transition::new(2.0, 4.0, now + duration, duration, Ease::Smooth);
        assert_eq!(forward.value(now), 2.0);
        assert!(!forward.finished(now));
        let immediate = Transition::new(2.0, 4.0, now, Duration::ZERO, Ease::Smooth);
        assert_eq!(immediate.value(now), 4.0);
        assert!(immediate.finished(now));
    }

    #[test]
    fn retarget_preserves_velocity_and_stays_within_bounds() {
        let start = Instant::now();
        let mut a = Animation::default();
        let duration = Duration::from_millis(200);
        a.retarget(1.0, start, duration, Ease::Smooth);
        let now = start + duration / 2;
        let before = a.transition.as_ref().unwrap().velocity(now);
        let pose = a.value(now);
        a.retarget(0.0, now, duration, Ease::Smooth);
        assert_eq!(a.value(now), pose);
        assert_eq!(a.transition.as_ref().unwrap().velocity(now), before);
        assert!(a.value(now + Duration::from_millis(1)) > pose);
        for ms in 0..=200 {
            assert!((0.0..=1.0).contains(&a.value(now + Duration::from_millis(ms))));
        }
        assert_eq!(a.value(now + duration), 0.0);
    }

    #[test]
    fn independent_tracks_reverse_without_jumping_and_can_snap() {
        let now = Instant::now();
        let duration = Duration::from_millis(200);
        let halfway = now + duration / 2;
        let mut overview = Animation::default();
        let mut panel = Animation::default();
        overview.retarget(1.0, now, duration, Ease::Smooth);
        panel.retarget(1.0, halfway, duration, Ease::Out);
        overview.retarget(0.0, halfway, duration, Ease::Smooth);
        assert_eq!(overview.value(halfway), 0.5);
        assert_eq!(panel.value(halfway), 0.0);
        panel.retarget(1.0, halfway, Duration::ZERO, Ease::Out);
        assert_eq!(panel.value(halfway), 1.0);
        assert!(!panel.is_animating());
        let end = halfway + duration;
        assert_eq!(overview.value(end), 0.0);
        overview.finish_frame(end);
        assert!(!overview.is_animating());
    }
}
