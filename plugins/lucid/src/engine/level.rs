//! `LevelMatch` — LEVEL MATCH: the loudness the curve adds or takes,
//! taken back out slowly, so switching Lucid in and out compares sound,
//! not level.
//!
//! The change is predicted rather than measured: each analysis, the
//! frame's band powers (what is sounding, not the ear's longer look)
//! weighted by K-weighting (BS.1770's high shelf and low
//! cut, at the band centres), with and
//! without the curve as it is realized now, are each followed over
//! [`TAU_S`] (loud passages count for more, as in integrated loudness).
//! Their ratio is the loudness change; the compensation is its inverse,
//! held to ±[`LIMIT_DB`]. While the input is gated nothing is followed
//! and the compensation holds. A flat curve predicts exactly 0 dB.

use crate::bands::{centre, BANDS};

/// The loudness follow time (s).
const TAU_S: f64 = 3.0;
pub(super) const LIMIT_DB: f64 = 12.0;

/// K-weighting's response (dB) at `hz`: BS.1770's two filters (the
/// high shelf and the RLB low cut), as specified at 48 kHz.
fn k_weight_db(hz: f64) -> f64 {
    let biquad = |b: [f64; 3], a: [f64; 2]| {
        let w = core::f64::consts::TAU * hz / 48_000.0;
        let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
        let (nr, ni) = (b[0] + b[1] * c1 + b[2] * c2, -(b[1] * s1 + b[2] * s2));
        let (dr, di) = (1.0 + a[0] * c1 + a[1] * c2, -(a[0] * s1 + a[1] * s2));
        10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di)).log10()
    };
    biquad([1.535_124_859_586_97, -2.691_696_189_406_38, 1.198_392_810_852_85], [-1.690_659_293_182_41, 0.732_480_774_215_85])
        + biquad([1.0, -2.0, 1.0], [-1.990_047_454_833_98, 0.990_072_250_366_21])
}

pub(super) struct LevelMatch {
    weight: [f64; BANDS],
    dry: f64,
    wet: f64,
    follow: f64,
    primed: bool,
}

impl LevelMatch {
    pub(super) fn new() -> LevelMatch {
        LevelMatch { weight: core::array::from_fn(|k| 10f64.powf(k_weight_db(centre(k)) / 10.0)), dry: 0.0, wet: 0.0, follow: 0.01, primed: false }
    }

    /// `hop` samples between updates at `sr`.
    pub(super) fn prepare(&mut self, sr: f32, hop: usize) {
        self.follow = 1.0 - (-(hop as f64) / (TAU_S * f64::from(sr))).exp();
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        self.dry = 0.0;
        self.wet = 0.0;
        self.primed = false;
    }

    /// One analysis: the band powers and the curve applied now (dB).
    pub(super) fn update(&mut self, power: &[f64; BANDS], curve: &[f32; BANDS]) {
        let (mut dry, mut wet) = (0.0, 0.0);
        for k in 0..BANDS {
            let p = power[k] * self.weight[k];
            dry += p;
            wet += if curve[k] == 0.0 { p } else { p * 10f64.powf(f64::from(curve[k]) / 10.0) };
        }
        if self.primed {
            self.dry += (dry - self.dry) * self.follow;
            self.wet += (wet - self.wet) * self.follow;
        } else {
            (self.dry, self.wet, self.primed) = (dry, wet, true);
        }
    }

    /// The compensation (dB).
    pub(super) fn gain_db(&self) -> f64 {
        if self.wet <= 0.0 || self.dry <= 0.0 || self.wet == self.dry {
            return 0.0;
        }
        (10.0 * (self.dry / self.wet).log10()).clamp(-LIMIT_DB, LIMIT_DB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn k_weighting_is_flat_at_1k_and_cuts_the_lows() {
        assert!(k_weight_db(1_000.0).abs() < 1.0);
        assert!((k_weight_db(10_000.0) - 4.0).abs() < 0.5);
        assert!(k_weight_db(40.0) < -2.0);
    }

    #[test]
    fn a_flat_curve_needs_nothing_and_a_boost_is_taken_back() {
        let mut m = LevelMatch::new();
        m.prepare(48_000.0, 1_024);
        let power = [1e-3; BANDS];
        m.update(&power, &[0.0; BANDS]);
        assert_eq!(m.gain_db(), 0.0);
        m.reset();
        m.update(&power, &[3.0; BANDS]);
        assert!((m.gain_db() + 3.0).abs() < 1e-9);
    }
}
