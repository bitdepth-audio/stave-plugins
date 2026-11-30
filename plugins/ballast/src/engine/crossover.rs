//! `Split` — the phase-coherent crossover at FREQ: an eighth-order
//! Linkwitz–Riley pair (a fourth-order Butterworth, squared), whose low
//! and high bands sum to an allpass of the input.
//!
//! Why eighth order and not the usual fourth: ORIGINAL at −∞ removes
//! the low band, and what is left below FREQ is the high band's skirt.
//! An LR4 high band passes a tone an octave under FREQ at −24.6 dB
//! (`r⁴/(1 + r⁴)`, r = ½), so turning ORIGINAL off would only thin the
//! sub; the LR8 skirt there is −48 dB (`r⁸/(1 + r⁸)`), which is what
//! "the low end is gone, the harmonics carry it" needs. Both orders sum
//! to an allpass (a Butterworth of even order N has its low and high
//! halves N·90° apart, in phase for N = 4), so transparency costs
//! nothing; the price is four biquads a side instead of two, and 720°
//! of phase rotation around FREQ instead of 360° (inaudible at a bass
//! corner, and the same rotation every LR8 PA crossover makes).

use stave::dsp::units::hz;
use stave::dsp::{Biquad, FilterSpec, Stage};

/// The two section Qs of a fourth-order Butterworth:
/// `1 / (2·cos(π/8))` and `1 / (2·cos(3π/8))`.
const BUTTERWORTH4_Q: [f32; 2] = [0.541_196_1, 1.306_563];

/// One side: B4 · B4 as four biquads.
#[derive(Clone, Copy, Debug)]
struct Lr8 {
    sections: [Biquad; 4],
    lowpass: bool,
}

impl Lr8 {
    fn new(lowpass: bool, corner_hz: f32) -> Self {
        let mut s = Self { sections: [Biquad::passthrough(); 4], lowpass };
        s.set(corner_hz);
        s
    }

    fn set(&mut self, corner_hz: f32) {
        for (i, section) in self.sections.iter_mut().enumerate() {
            let (frequency, q) = (hz(corner_hz), BUTTERWORTH4_Q[i % 2]);
            section.set(if self.lowpass {
                FilterSpec::Lowpass { frequency, q }
            } else {
                FilterSpec::Highpass { frequency, q }
            });
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        for s in &mut self.sections {
            s.prepare(sample_rate);
        }
    }

    fn reset(&mut self) {
        for s in &mut self.sections {
            s.reset();
        }
    }

    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        self.sections.iter_mut().fold(x, |y, s| s.tick(y))
    }
}

/// The split: `(low, high)`, with `low + high` an allpass of the input.
#[derive(Clone, Copy, Debug)]
pub struct Split {
    low: Lr8,
    high: Lr8,
}

impl Split {
    pub fn new(corner_hz: f32) -> Self {
        Self { low: Lr8::new(true, corner_hz), high: Lr8::new(false, corner_hz) }
    }

    /// Move the corner (state kept).
    pub fn set(&mut self, corner_hz: f32) {
        self.low.set(corner_hz);
        self.high.set(corner_hz);
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.low.prepare(sample_rate);
        self.high.prepare(sample_rate);
    }

    pub fn reset(&mut self) {
        self.low.reset();
        self.high.reset();
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> (f32, f32) {
        (self.low.tick(x), self.high.tick(x))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn level_db(f: &mut impl FnMut(f32) -> f32, freq: f32, fs: f32) -> f64 {
        let n = fs as usize;
        let (mut acc_in, mut acc_out) = (0.0f64, 0.0f64);
        for i in 0..2 * n {
            let x = (core::f64::consts::TAU * f64::from(freq) * i as f64 / f64::from(fs)).sin() as f32;
            let y = f(x);
            if i >= n {
                acc_in += f64::from(x) * f64::from(x);
                acc_out += f64::from(y) * f64::from(y);
            }
        }
        10.0 * (acc_out / acc_in).log10()
    }

    #[test]
    fn the_bands_sum_to_an_allpass() {
        let fs = 48_000.0;
        for freq in [20.0f32, 45.0, 90.0, 180.0, 1_000.0, 15_000.0] {
            let mut split = Split::new(90.0);
            split.prepare(fs);
            let g = level_db(&mut |x| {
                let (l, h) = split.tick(x);
                l + h
            }, freq, fs);
            assert!(g.abs() < 0.01, "sum at {freq} Hz: {g:.4} dB");
        }
    }

    #[test]
    fn the_high_band_leaves_an_octave_under_the_corner_48_db_down() {
        let fs = 48_000.0;
        let mut split = Split::new(90.0);
        split.prepare(fs);
        let g = level_db(&mut |x| split.tick(x).1, 45.0, fs);
        assert!((g + 48.2).abs() < 0.5, "high band at 45 Hz: {g:.2} dB");
        let mut split = Split::new(90.0);
        split.prepare(fs);
        let corner = level_db(&mut |x| split.tick(x).0, 90.0, fs);
        assert!((corner + 6.02).abs() < 0.05, "low band at the corner: {corner:.3} dB");
    }
}
