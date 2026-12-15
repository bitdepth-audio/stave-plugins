//! `Saw` — the choir's oscillator: a sawtooth with its step smoothed by
//! a two-sample polynomial (PolyBLEP), so a high note does not fold its
//! harmonics back below Nyquist as a naive ramp does. A partial that
//! would land past Nyquist (a high key, the shimmer octave, a bend up)
//! fades out over the last few hundred hertz instead of aliasing.

/// Above this increment (cycles a sample) the saw fades out.
const FADE_FROM: f32 = 0.42;
/// And by this one it is silent.
const FADE_TO: f32 = 0.48;

#[derive(Clone, Copy, Debug, Default)]
pub struct Saw {
    phase: f32,
}

impl Saw {
    /// A saw starting at `phase` (0..1): the choir's saws start apart so
    /// a chord's first cycle is not one stacked edge.
    pub fn at(phase: f32) -> Self {
        Self { phase }
    }

    /// One sample, −1..1, advancing by `inc` cycles a sample.
    #[inline]
    pub fn tick(&mut self, inc: f32) -> f32 {
        let p = self.phase;
        self.phase += inc;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        if inc >= FADE_TO {
            return 0.0;
        }
        let y = 2.0 * p - 1.0 - blep(p, inc);
        if inc > FADE_FROM {
            y * (FADE_TO - inc) / (FADE_TO - FADE_FROM)
        } else {
            y
        }
    }
}

/// The step's correction at phase `t` for increment `dt`: nonzero only
/// within one sample either side of the wrap.
#[inline]
fn blep(t: f32, dt: f32) -> f32 {
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_saw_stays_in_range_and_averages_zero() {
        let mut s = Saw::at(0.3);
        let inc = 440.0 / 48_000.0;
        let n = 48_000;
        let mut sum = 0.0f64;
        for _ in 0..n {
            let y = s.tick(inc);
            assert!((-1.05..=1.05).contains(&y), "{y}");
            sum += f64::from(y);
        }
        assert!((sum / n as f64).abs() < 1e-3, "mean {}", sum / n as f64);
    }

    #[test]
    fn a_partial_past_nyquist_is_silent() {
        let mut s = Saw::default();
        for _ in 0..100 {
            assert_eq!(s.tick(0.5), 0.0);
        }
    }
}
