//! `Shape` — what a band is (type, frequency, gain, Q, slope) — and the
//! filter that realizes it: up to four state-variable stages, each the
//! bilinear (trapezoidal) image of an analog second-order section,
//! prewarped at the band's frequency. That is exactly the RBJ cookbook's
//! response, in a topology (Simper's TPT SVF) that stays clean while
//! its frequency and gain move. The engine runs these stages and the
//! face draws their curve, from this one definition.
//!
//! A stage's output mixes the input `v0`, the band-pass `v1` and the
//! low-pass `v2`:
//!
//! ```text
//!   H(s) = m0 + (m1·s + m2) / (s² + k·s + 1),   s normalized to g
//! ```

use core::f64::consts::{FRAC_1_SQRT_2, PI};

/// The most stages a band uses (a 48 dB/oct cut).
pub const MAX_STAGES: usize = 4;

/// A band's filter type, in the order of the TYPE parameter.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Bell,
    LowShelf,
    HighShelf,
    Notch,
    LowCut,
    HighCut,
}

impl Kind {
    pub const ALL: [Kind; 6] = [Kind::Bell, Kind::LowShelf, Kind::HighShelf, Kind::Notch, Kind::LowCut, Kind::HighCut];

    pub fn from_index(i: u32) -> Kind {
        Kind::ALL[(i as usize).min(Kind::ALL.len() - 1)]
    }

    /// Bells and shelves have a gain, and so can be dynamic.
    pub fn has_gain(self) -> bool {
        matches!(self, Kind::Bell | Kind::LowShelf | Kind::HighShelf)
    }

    pub fn is_cut(self) -> bool {
        matches!(self, Kind::LowCut | Kind::HighCut)
    }
}

/// Butterworth section Qs for 12, 24, 36 and 48 dB/oct.
const BUTTERWORTH: [&[f64]; 4] = [
    &[FRAC_1_SQRT_2],
    &[0.541_196_100_146_197, 1.306_562_964_876_376_5],
    &[0.517_638_090_205_041_5, FRAC_1_SQRT_2, 1.931_851_652_578_136_6],
    &[0.509_795_579_104_159_2, 0.601_344_886_935_045_3, 0.899_976_223_136_415_7, 2.562_915_447_741_505],
];

/// One SVF stage: `g` the warped cutoff, `k` the damping (1/Q), and the
/// output mix.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Stage {
    pub g: f64,
    pub k: f64,
    pub m0: f64,
    pub m1: f64,
    pub m2: f64,
}

impl Stage {
    /// The stage's gain (dB) at `freq`, the sample rate `sr`.
    pub fn db(&self, freq: f64, sr: f64) -> f64 {
        let t = (PI * freq.min(0.4999 * sr) / sr).tan() / self.g;
        let re_den = 1.0 - t * t;
        let im_den = t * self.k;
        let re_num = self.m0 * re_den + self.m2;
        let im_num = t * (self.m0 * self.k + self.m1);
        10.0 * ((re_num * re_num + im_num * im_num) / (re_den * re_den + im_den * im_den)).max(1e-30).log10()
    }
}

/// The warped cutoff of `freq` (clamped below Nyquist).
fn warp(freq: f64, sr: f64) -> f64 {
    (PI * freq.clamp(1.0, 0.49 * sr) / sr).tan()
}

/// A constant-peak (0 dB) band-pass at `freq`: the detector and the solo.
pub fn bandpass(freq: f64, q: f64, sr: f64) -> Stage {
    let k = 1.0 / q;
    Stage { g: warp(freq, sr), k, m0: 0.0, m1: k, m2: 0.0 }
}

/// What a band is.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Shape {
    pub kind: Kind,
    pub freq: f64,
    /// dB; bells and shelves only.
    pub gain: f64,
    pub q: f64,
    /// 0..=3: 12, 24, 36, 48 dB/oct; cuts only.
    pub slope: usize,
}

impl Shape {
    /// How many stages this shape runs.
    pub fn sections(&self) -> usize {
        if self.kind.is_cut() {
            self.slope.min(3) + 1
        } else {
            1
        }
    }

    /// The stages realizing this shape at `sr`; the first [`sections`](Self::sections) are live.
    pub fn stages(&self, sr: f64) -> [Stage; MAX_STAGES] {
        let mut out = [Stage::default(); MAX_STAGES];
        let g = warp(self.freq, sr);
        let q = self.q.max(0.05);
        let a = 10f64.powf(self.gain / 40.0);
        match self.kind {
            Kind::Bell => {
                let k = 1.0 / (q * a);
                out[0] = Stage { g, k, m0: 1.0, m1: k * (a * a - 1.0), m2: 0.0 };
            }
            Kind::LowShelf => {
                let k = 1.0 / q;
                out[0] = Stage { g: g / a.sqrt(), k, m0: 1.0, m1: k * (a - 1.0), m2: a * a - 1.0 };
            }
            Kind::HighShelf => {
                let k = 1.0 / q;
                out[0] = Stage { g: g * a.sqrt(), k, m0: a * a, m1: k * (1.0 - a) * a, m2: 1.0 - a * a };
            }
            Kind::Notch => {
                let k = 1.0 / q;
                out[0] = Stage { g, k, m0: 1.0, m1: -k, m2: 0.0 };
            }
            Kind::LowCut | Kind::HighCut => {
                let qs = BUTTERWORTH[self.slope.min(3)];
                let n = qs.len();
                for (i, &bq) in qs.iter().enumerate() {
                    // The 12 dB cut's Q is the knob; a steeper cut is
                    // Butterworth, its sharpest section scaled by the knob.
                    let sq = if n == 1 { q } else if i == n - 1 { bq * q / FRAC_1_SQRT_2 } else { bq };
                    let k = 1.0 / sq;
                    out[i] = if self.kind == Kind::LowCut {
                        Stage { g, k, m0: 1.0, m1: -k, m2: -1.0 }
                    } else {
                        Stage { g, k, m0: 0.0, m1: 0.0, m2: 1.0 }
                    };
                }
            }
        }
        out
    }

    /// The band's gain (dB) at `freq`.
    pub fn db(&self, freq: f64, sr: f64) -> f64 {
        let stages = self.stages(sr);
        stages[..self.sections()].iter().map(|s| s.db(freq, sr)).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f64 = 48_000.0;

    fn shape(kind: Kind, gain: f64, q: f64, slope: usize) -> Shape {
        Shape { kind, freq: 1_000.0, gain, q, slope }
    }

    #[test]
    fn bells_and_shelves_reach_their_gain() {
        assert!((shape(Kind::Bell, 6.0, 1.0, 0).db(1_000.0, SR) - 6.0).abs() < 1e-9);
        assert!((shape(Kind::LowShelf, -9.0, 0.71, 0).db(20.0, SR) + 9.0).abs() < 0.05);
        assert!((shape(Kind::HighShelf, 4.0, 0.71, 0).db(18_000.0, SR) - 4.0).abs() < 0.05);
        // A shelf is half its gain at its frequency.
        assert!((shape(Kind::LowShelf, -9.0, 0.71, 0).db(1_000.0, SR) + 4.5).abs() < 1e-9);
    }

    #[test]
    fn cuts_are_3_db_down_at_the_corner_and_a_notch_is_deep() {
        for slope in 0..4 {
            let d = shape(Kind::LowCut, 0.0, FRAC_1_SQRT_2, slope).db(1_000.0, SR);
            assert!((d + 3.0103).abs() < 0.01, "slope {slope}: {d}");
        }
        assert!(shape(Kind::Notch, 0.0, 2.0, 0).db(1_000.0, SR) < -100.0);
    }
}
