use crate::profile::Cursor;

#[derive(Default)]
pub(crate) struct Motion([f64; 2]);

impl Motion {
    pub(crate) fn reset(&mut self) {
        self.0 = [0.0; 2];
    }
    pub(crate) fn cursor_delta(
        &mut self,
        axes: [i16; 2],
        stick: &Cursor,
        elapsed: f64,
    ) -> ([i32; 2], bool) {
        self.advance(axes.map(|value| stick.rate(value)), elapsed)
    }

    pub(crate) fn wheel_delta(
        &mut self,
        axes: [i16; 2],
        stick: &Cursor,
        elapsed: f64,
    ) -> ([i32; 2], bool) {
        // Profile speeds are in notches/s. Quantize only after converting to
        // Windows high-resolution wheel units, preserving sub-unit motion.
        const UNITS_PER_NOTCH: f64 = 120.0;
        let rates = axes.map(|value| stick.rate(value) * UNITS_PER_NOTCH);
        for (residual, rate) in self.0.iter_mut().zip(rates) {
            if rate == 0.0 || rate.signum() != residual.signum() {
                *residual = 0.0;
            }
        }
        self.advance(rates, elapsed)
    }

    fn advance(&mut self, rates: [f64; 2], elapsed: f64) -> ([i32; 2], bool) {
        if rates == [0.0; 2] {
            self.reset();
            return ([0, 0], false);
        }
        let delta = std::array::from_fn(|axis| {
            self.0[axis] += rates[axis] * elapsed;
            let steps = self.0[axis] as i32;
            self.0[axis] -= f64::from(steps);
            steps
        });
        (delta, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stick() -> Cursor {
        Cursor {
            horizontal_axis: 2,
            dead_zone: 0.1,
            speed: 20.0,
            acceleration: 1.0,
        }
    }

    #[test]
    fn cursor_accumulates_fractions_until_the_stick_returns_to_center() {
        let mut motion = Motion::default();
        let stick = stick();
        let axes = [i16::MAX, i16::MIN];
        assert_eq!(motion.cursor_delta(axes, &stick, 0.03), ([0, 0], true));
        assert_eq!(motion.cursor_delta(axes, &stick, 0.03), ([1, -1], true));
        assert_eq!(motion.cursor_delta([0, 0], &stick, 0.03), ([0, 0], false));
        assert_eq!(motion.cursor_delta(axes, &stick, 0.045), ([0, 0], true));
    }

    #[test]
    fn wheel_sends_small_deltas_at_the_poll_rate_without_losing_distance() {
        let stick = stick();
        let mut motion = Motion::default();
        let mut total = [0; 2];
        for _ in 0..125 {
            let ([x, y], active) = motion.wheel_delta([i16::MAX, i16::MIN], &stick, 0.008);
            assert!(active && (19..=20).contains(&x) && y == -x);
            total[0] += x;
            total[1] += y;
        }
        // A fraction of a unit may still be queued for the next poll.
        for (axis, expected) in [2400.0, -2400.0].into_iter().enumerate() {
            let pending = motion.0[axis];
            assert!(pending.abs() < 1.0);
            assert!((f64::from(total[axis]) + pending - expected).abs() < 1e-9);
        }
    }

    #[test]
    fn wheel_tracks_tilt_and_resets_each_axis_on_release_or_reversal() {
        let stick = stick();
        let mut motion = Motion::default();
        let ([slow, fast], _) = motion.wheel_delta([6000, 18000], &stick, 0.008);
        assert!(slow > 0 && slow < fast && fast < 19);
        assert_eq!(
            motion.wheel_delta([100, -100], &stick, 0.008),
            ([0, 0], false)
        );
        let tiny = [4000, 4000];
        assert_eq!(motion.wheel_delta(tiny, &stick, 0.008), ([0, 0], true));
        motion.wheel_delta([0, -4000], &stick, 0.008);
        assert_eq!(motion.0[0], 0.0);
        assert!(motion.0[1] < -0.4);
        assert_eq!(motion.wheel_delta([4000, -4000], &stick, 0.008).0, [0, 0]);
        assert_eq!(motion.wheel_delta([4000, -4000], &stick, 0.008).0, [0, -1]);
    }
}
