use std::time::{Duration, Instant};

const BATCH_SIZE: usize = 300;

/// Bounded CPU, DRM callback and monotonic page-flip timing statistics.
pub struct FrameMetrics {
    backend: &'static str,
    enabled: bool,
    binding: Vec<Duration>,
    drawing: Vec<Duration>,
    submission: Vec<Duration>,
    presentation: Vec<Duration>,
    pending: Option<Instant>,
    frame_budget: Option<Duration>,
    over_budget: usize,
    animation: bool,
    previous_sequence: Option<u32>,
    previous_animation_callback: Option<Instant>,
    animation_intervals: Vec<Duration>,
    previous_flip: Option<Duration>,
    flip_intervals: Vec<Duration>,
    valid_flips: usize,
    missing_flips: usize,
    invalid_intervals: usize,
    sequence_samples: usize,
    extra_intervals: u64,
    cancelled: usize,
}

impl FrameMetrics {
    pub fn new(backend: &'static str, refresh: Option<i32>) -> Self {
        let enabled = std::env::var_os("VANTAGE_FRAME_METRICS").is_some_and(|v| v == "1");
        if enabled {
            eprintln!(
                "Frame metrics enabled ({backend}): CPU wall times; reports every {BATCH_SIZE} frames and on exit"
            );
        }
        Self {
            backend,
            enabled,
            binding: Vec::new(),
            drawing: Vec::new(),
            submission: Vec::new(),
            presentation: Vec::new(),
            pending: None,
            frame_budget: refresh
                .filter(|&refresh| refresh > 0)
                .map(|refresh| Duration::from_nanos(1_000_000_000_000 / refresh as u64)),
            over_budget: 0,
            animation: false,
            previous_sequence: None,
            previous_animation_callback: None,
            animation_intervals: Vec::new(),
            previous_flip: None,
            flip_intervals: Vec::new(),
            valid_flips: 0,
            missing_flips: 0,
            invalid_intervals: 0,
            sequence_samples: 0,
            extra_intervals: 0,
            cancelled: 0,
        }
    }

    pub fn start(&self) -> Option<Instant> {
        self.enabled.then(Instant::now)
    }

    pub fn submitted(
        &mut self,
        start: Option<Instant>,
        draw_start: Option<Instant>,
        submit_start: Option<Instant>,
    ) {
        if let (Some(start), Some(draw_start), Some(submit_start)) =
            (start, draw_start, submit_start)
        {
            let now = Instant::now();
            self.binding.push(draw_start.duration_since(start));
            self.drawing.push(submit_start.duration_since(draw_start));
            self.submission.push(now.duration_since(submit_start));
            if self
                .frame_budget
                .is_some_and(|budget| now.duration_since(start) > budget)
            {
                self.over_budget += 1;
            }
            if self.backend == "native DRM" {
                self.pending = Some(now);
            } else if self.drawing.len() == BATCH_SIZE {
                self.report();
            }
        }
    }

    // Reset the comparison across idle periods, VT switches and non-animation
    // draws: a gap in page flips is normal when nothing needs repainting.
    pub fn animation_frame(&mut self, active: bool) {
        if !active {
            self.previous_sequence = None;
            self.previous_animation_callback = None;
            self.previous_flip = None;
        }
        self.animation = active;
    }

    pub fn presented(&mut self, sequence: Option<u32>, flip: Option<Duration>) {
        if let Some(submitted) = self.pending.take() {
            self.presentation.push(submitted.elapsed());
            if flip.is_some() {
                self.valid_flips += 1;
            } else {
                self.missing_flips += 1;
            }
            if self.animation {
                if let (Some(previous), Some(current)) = (self.previous_flip, flip) {
                    match current.checked_sub(previous) {
                        Some(interval) if !interval.is_zero() => self.flip_intervals.push(interval),
                        _ => self.invalid_intervals += 1,
                    }
                }
                // Never bridge a missing or non-monotonic timestamp.
                self.previous_flip = flip.filter(|current| {
                    self.previous_flip
                        .is_none_or(|previous| *current > previous)
                });
                let now = Instant::now();
                if let Some(previous) = self.previous_animation_callback.replace(now) {
                    self.animation_intervals
                        .push(now.saturating_duration_since(previous));
                }
                if let (Some(previous), Some(current)) = (self.previous_sequence, sequence)
                    && let Some(extra) = extra_intervals(previous, current)
                {
                    self.sequence_samples += 1;
                    self.extra_intervals += u64::from(extra);
                }
                self.previous_sequence = sequence;
            } else {
                self.previous_sequence = None;
                self.previous_animation_callback = None;
                self.previous_flip = None;
            }
            if self.drawing.len() == BATCH_SIZE {
                self.report();
            }
        }
    }

    pub fn cancel_pending(&mut self) {
        if self.pending.take().is_some() {
            self.cancelled += 1;
        }
        self.previous_sequence = None;
        self.previous_animation_callback = None;
        self.previous_flip = None;
        if self.drawing.len() == BATCH_SIZE {
            self.report();
        }
    }

    fn report(&mut self) {
        if self.drawing.is_empty() {
            return;
        }
        eprintln!(
            "Frame metrics ({}): {} submitted frames",
            self.backend,
            self.drawing.len()
        );
        print_stats("CPU buffer bind", &mut self.binding);
        print_stats("CPU scene draw", &mut self.drawing);
        print_stats("CPU submission", &mut self.submission);
        if self.presentation.is_empty() {
            eprintln!("  DRM callback latency: unavailable");
        } else {
            print_stats("DRM submit-to-callback latency", &mut self.presentation);
        }
        if let Some(budget) = self.frame_budget {
            eprintln!(
                "  CPU frames over {:.3} ms mode interval: {}",
                budget.as_secs_f64() * 1000.0,
                self.over_budget,
            );
        }
        if self.backend == "native DRM" {
            eprintln!(
                "  DRM monotonic flip timestamps: {}; unavailable: {}; invalid intervals: {}",
                self.valid_flips, self.missing_flips, self.invalid_intervals
            );
            if !self.flip_intervals.is_empty() {
                print_stats(
                    "Animation DRM presentation interval (kernel timestamp)",
                    &mut self.flip_intervals,
                );
            } else {
                eprintln!("  Animation DRM presentation interval: unavailable");
            }
            if !self.animation_intervals.is_empty() {
                print_stats(
                    "Animation DRM callback interval (not hardware flip time)",
                    &mut self.animation_intervals,
                );
            }
            eprintln!(
                "  Continuous animation DRM sequence samples: {}; extra refresh intervals: {}; cancelled submissions: {}",
                self.sequence_samples, self.extra_intervals, self.cancelled
            );
        }
        self.sequence_samples = 0;
        self.extra_intervals = 0;
        self.cancelled = 0;
        self.over_budget = 0;
        self.binding.clear();
        self.drawing.clear();
        self.submission.clear();
        self.presentation.clear();
        self.animation_intervals.clear();
        self.flip_intervals.clear();
        self.valid_flips = 0;
        self.missing_flips = 0;
        self.invalid_intervals = 0;
    }
}

impl Drop for FrameMetrics {
    fn drop(&mut self) {
        self.report();
    }
}

fn extra_intervals(previous: u32, current: u32) -> Option<u32> {
    let delta = current.wrapping_sub(previous);
    // Duplicate or discontinuous counters are not reliable pacing samples.
    (1..=1000).contains(&delta).then(|| delta - 1)
}

fn percentile(sorted: &[Duration], percent: usize) -> Duration {
    sorted[(sorted.len() * percent).div_ceil(100).saturating_sub(1)]
}

fn print_stats(label: &str, samples: &mut [Duration]) {
    samples.sort_unstable();
    let ms = |duration: Duration| duration.as_secs_f64() * 1000.0;
    eprintln!(
        "  {label}: n={} median={:.3} ms p95={:.3} ms p99={:.3} ms",
        samples.len(),
        ms(percentile(samples, 50)),
        ms(percentile(samples, 95)),
        ms(percentile(samples, 99))
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animation_callback_intervals_do_not_cross_idle_or_cancelled_frames() {
        let mut m = FrameMetrics::new("native DRM", Some(60000));
        m.animation_frame(true);
        m.pending = Some(Instant::now());
        m.presented(None, None);
        m.pending = Some(Instant::now());
        m.presented(None, None);
        assert_eq!(m.animation_intervals.len(), 1);
        m.animation_frame(false);
        m.animation_frame(true);
        m.pending = Some(Instant::now());
        m.presented(None, None);
        assert_eq!(m.animation_intervals.len(), 1);
        m.cancel_pending();
        m.pending = Some(Instant::now());
        m.presented(None, None);
        assert_eq!(m.animation_intervals.len(), 1);
    }

    #[test]
    fn presentation_uses_kernel_intervals_and_rejects_missing_or_reversed_time() {
        let mut m = FrameMetrics::new("native DRM", Some(60000));
        m.animation_frame(true);
        for value in [
            Some(1000),
            Some(1017),
            Some(1050),
            None,
            Some(1100),
            Some(1090),
            Some(1117),
            Some(1134),
        ] {
            m.pending = Some(Instant::now());
            m.presented(None, value.map(Duration::from_millis));
        }
        assert_eq!(
            m.flip_intervals,
            vec![
                Duration::from_millis(17),
                Duration::from_millis(33),
                Duration::from_millis(17)
            ]
        );
        assert_eq!(m.invalid_intervals, 1);
        assert_eq!(m.missing_flips, 1);
        assert_eq!(m.valid_flips, 7);
        m.animation_frame(false);
        m.animation_frame(true);
        m.pending = Some(Instant::now());
        m.presented(None, Some(Duration::from_secs(2)));
        assert_eq!(m.flip_intervals.len(), 3);
    }

    #[test]
    fn sequence_gaps_count_only_valid_forward_intervals() {
        assert_eq!(extra_intervals(8, 9), Some(0));
        assert_eq!(extra_intervals(8, 11), Some(2));
        assert_eq!(extra_intervals(u32::MAX, 0), Some(0));
        assert_eq!(extra_intervals(8, 8), None);
        assert_eq!(extra_intervals(9, 8), None);
    }

    #[test]
    fn nearest_rank_percentiles_include_tail() {
        let values: Vec<_> = (1..=100).map(Duration::from_millis).collect();
        assert_eq!(percentile(&values, 50), Duration::from_millis(50));
        assert_eq!(percentile(&values, 95), Duration::from_millis(95));
        assert_eq!(percentile(&values, 99), Duration::from_millis(99));
        assert_eq!(percentile(&values[..1], 99), Duration::from_millis(1));
    }
}
