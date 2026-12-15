//! The band splits HARMONIC and SPIRAL move. Each split is
//! complementary by construction (the top band is the input less the
//! bands under it), and a band's gain is applied as a change on the
//! input, `x + Σ (g − 1)·band`, so with every gain at 1 the input comes
//! out bit for bit.
//!
//! * `Harmonic` — the brownface split: one first-order low-pass at
//!   CROSSOVER, the high band the rest. The two bands are in quadrature
//!   (90° apart at every frequency), so their powers add: gains on an
//!   equal-power pair keep the summed level steady while the tone tilts
//!   from dark to bright and back.
//! * `Spiral` — five bands from four cascaded second-order low-passes,
//!   their edges spread around CROSSOVER (÷5.2, ÷1.7, ×1.7, ×5.2: the
//!   bands' centres CROSSOVER ×3^(k−2), each a little over 1½ octaves).

use core::f64::consts::PI;

/// SPIRAL's band count.
pub const SPIRAL_BANDS: usize = 5;
/// SPIRAL's band edges, as multiples of CROSSOVER.
const SPIRAL_EDGES: [f64; SPIRAL_BANDS - 1] = [0.192_450_09, 0.577_350_27, 1.732_050_8, 5.196_152_4];
/// The highest a cutoff is set, as a share of the sample rate.
const TOP: f64 = 0.45;

/// The TPT warp of `hz` at `sample_rate`.
#[inline]
fn warp(hz: f64, sample_rate: f64) -> f64 {
    (PI * hz.min(TOP * sample_rate) / sample_rate).tan()
}

/// A first-order TPT low-pass.
#[derive(Clone, Copy, Default)]
struct OnePole {
    g: f64,
    s: f64,
}

impl OnePole {
    fn tune(&mut self, w: f64) {
        self.g = w / (1.0 + w);
    }

    #[inline]
    fn low(&mut self, x: f64) -> f64 {
        let v = (x - self.s) * self.g;
        let y = v + self.s;
        self.s = y + v;
        y
    }
}

/// A second-order TPT (state-variable) low-pass, Butterworth.
#[derive(Clone, Copy, Default)]
struct TwoPole {
    g: f64,
    k: f64,
    a1: f64,
    s1: f64,
    s2: f64,
}

impl TwoPole {
    fn tune(&mut self, w: f64) {
        self.g = w;
        self.k = core::f64::consts::SQRT_2;
        self.a1 = 1.0 / (1.0 + w * (w + self.k));
    }

    #[inline]
    fn low(&mut self, x: f64) -> f64 {
        let v1 = self.a1 * (self.s1 + self.g * (x - self.s2));
        let v2 = self.s2 + self.g * v1;
        self.s1 = 2.0 * v1 - self.s1;
        self.s2 = 2.0 * v2 - self.s2;
        v2
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Harmonic {
    lp: [OnePole; 2],
}

impl Harmonic {
    pub(super) fn reset(&mut self) {
        for lp in &mut self.lp {
            lp.s = 0.0;
        }
    }

    pub(super) fn tune(&mut self, crossover: f64, sample_rate: f64) {
        let w = warp(crossover, sample_rate);
        for lp in &mut self.lp {
            lp.tune(w);
        }
    }

    /// Channel `c`: the low band at gain `low`, the high band at `high`.
    #[inline]
    pub(super) fn tick(&mut self, c: usize, x: f64, low: f64, high: f64) -> f64 {
        let lo = self.lp[c].low(x);
        let hi = x - lo;
        x + (low - 1.0) * lo + (high - 1.0) * hi
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Spiral {
    lp: [[TwoPole; SPIRAL_BANDS - 1]; 2],
}

impl Spiral {
    pub(super) fn reset(&mut self) {
        for ch in &mut self.lp {
            for lp in ch {
                (lp.s1, lp.s2) = (0.0, 0.0);
            }
        }
    }

    pub(super) fn tune(&mut self, crossover: f64, sample_rate: f64) {
        for (j, m) in SPIRAL_EDGES.iter().enumerate() {
            let w = warp(crossover * m, sample_rate);
            for ch in &mut self.lp {
                ch[j].tune(w);
            }
        }
    }

    /// Channel `c`, each band at its gain.
    #[inline]
    pub(super) fn tick(&mut self, c: usize, x: f64, gains: &[f64; SPIRAL_BANDS]) -> f64 {
        let mut rest = x;
        let mut change = 0.0;
        for (lp, g) in self.lp[c].iter_mut().zip(gains) {
            let band = lp.low(rest);
            rest -= band;
            change += (g - 1.0) * band;
        }
        change += (gains[SPIRAL_BANDS - 1] - 1.0) * rest;
        x + change
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unity_gains_pass_the_input_bit_exact() {
        let mut h = Harmonic::default();
        h.tune(700.0, 48_000.0);
        let mut s = Spiral::default();
        s.tune(700.0, 48_000.0);
        for i in 0..2_000 {
            let x = ((i as f64) * 0.37).sin() * 0.7;
            assert_eq!(h.tick(0, x, 1.0, 1.0).to_bits(), x.to_bits());
            assert_eq!(s.tick(1, x, &[1.0; SPIRAL_BANDS]).to_bits(), x.to_bits());
        }
    }

    #[test]
    fn the_spiral_bands_sum_to_the_input() {
        let mut s = Spiral::default();
        s.tune(700.0, 48_000.0);
        // Every band at 0 but one at 2: the bands together are the input.
        let mut total = vec![0.0f64; 4_000];
        for b in 0..SPIRAL_BANDS {
            let mut s = s;
            let mut g = [1.0; SPIRAL_BANDS];
            g[b] = 2.0;
            for (i, t) in total.iter_mut().enumerate() {
                let x = ((i as f64) * 0.11).sin();
                *t += s.tick(0, x, &g) - x;
            }
        }
        for (i, t) in total.iter().enumerate() {
            let x = ((i as f64) * 0.11).sin();
            assert!((t - x).abs() < 1e-9, "sample {i}");
        }
    }
}
