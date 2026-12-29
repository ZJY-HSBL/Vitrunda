//! The UI supplies the clock. Sampling and reversing a transition never touch a window.
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Motion {
    Hidden,
    Visible,
    Moving {
        started: Instant,
        duration: Duration,
        from: f32,
        opening: bool,
    },
}

impl Motion {
    pub fn targets_visible(self) -> bool {
        matches!(self, Self::Visible | Self::Moving { opening: true, .. })
    }

    pub fn start(&mut self, opening: bool, now: Instant, full_duration: Duration) {
        if opening == self.targets_visible() {
            return;
        }
        let from = self.sample(now);
        let distance = if opening { 1. - from } else { from };
        *self = Self::Moving {
            started: now,
            duration: full_duration
                .mul_f64(distance.max(0.05) as f64)
                .max(Duration::from_millis(1)),
            from,
            opening,
        };
    }

    pub fn sample(&mut self, now: Instant) -> f32 {
        let (started, duration, from, opening) = match *self {
            Self::Hidden => return 0.,
            Self::Visible => return 1.,
            Self::Moving {
                started,
                duration,
                from,
                opening,
            } => (started, duration, from, opening),
        };
        let elapsed = now.saturating_duration_since(started);
        let target = if opening { 1. } else { 0. };
        if elapsed >= duration {
            *self = if opening { Self::Visible } else { Self::Hidden };
            return target;
        }
        let t = elapsed.as_secs_f32() / duration.as_secs_f32();
        let smooth = t * t * (3. - 2. * t);
        let ripple = (t * std::f32::consts::PI * 3.).sin() * (1. - t) * 0.012;
        from + (target - from) * (smooth + ripple).clamp(0., 1.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const LENGTH: Duration = Duration::from_millis(400);
    #[test]
    fn reverse_starts_at_current_position() {
        let start = Instant::now();
        let mid = start + LENGTH / 2;
        let mut motion = Motion::Hidden;
        motion.start(true, start, LENGTH);
        let before = motion.sample(mid);
        assert!((0.4..0.6).contains(&before));
        motion.start(false, mid, LENGTH);
        assert_eq!(before, motion.sample(mid));
        assert!(!motion.targets_visible());
        assert_eq!(motion.sample(mid + LENGTH), 0.);
        assert_eq!(motion, Motion::Hidden);
    }
    #[test]
    fn endpoints_are_exact_and_samples_stay_in_range() {
        let start = Instant::now();
        let mut motion = Motion::Hidden;
        for opening in [true, false] {
            motion.start(opening, start, LENGTH);
            for millis in 0..400 {
                assert!((0.0..=1.0).contains(&motion.sample(start + Duration::from_millis(millis))));
            }
            assert_eq!(motion.sample(start + LENGTH), if opening { 1. } else { 0. });
        }
    }
    #[test]
    fn repeated_open_does_not_restart_the_clock() {
        let now = Instant::now();
        let mut m = Motion::Hidden;
        m.start(true, now, LENGTH);
        m.start(true, now + LENGTH / 2, LENGTH);
        assert_eq!(m.sample(now + LENGTH), 1.);
    }
}
