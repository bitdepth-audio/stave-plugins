//! `HarmonicFilter` — where the generated harmonics may live: above
//! FREQ and below the mids.
//!
//! * High-pass at FREQ, fourth order (two Butterworth sections, the
//!   LR4 shape, −6 dB at FREQ, 24 dB/octave): the harmonics add nothing
//!   under the split, so turning INTENSITY up never adds sub energy.
//!   It also removes DC: the analytic powers have none on a steady note,
//!   but an even harmonic's envelope moves with the note, and a
//!   fourth-order high-pass at ≥ 40 Hz takes that out with it (no
//!   separate DC blocker needed).
//! * Low-pass at 5 × FREQ, second-order Butterworth (−3 dB there,
//!   12 dB/octave): the 5th harmonic of a note at FREQ passes, the
//!   intermodulation above it rolls off before the mids. Gentle on
//!   purpose: a steeper slope would carve the top harmonics of the
//!   highest notes the generator sees.

use stave::dsp::units::hz;
use stave::dsp::{Biquad, FilterSpec, Stage};

const BUTTERWORTH_Q: f32 = core::f32::consts::FRAC_1_SQRT_2;
/// The low-pass sits this many times above FREQ.
pub const LOWPASS_RATIO: f32 = 5.0;

#[derive(Clone, Copy, Debug)]
pub struct HarmonicFilter {
    highpass: [Biquad; 2],
    lowpass: Biquad,
    sample_rate: f32,
}

impl HarmonicFilter {
    pub fn new() -> Self {
        Self { highpass: [Biquad::passthrough(); 2], lowpass: Biquad::passthrough(), sample_rate: 48_000.0 }
    }

    /// Retune to FREQ (state kept).
    pub fn set(&mut self, frequency_hz: f32) {
        let highpass = FilterSpec::Highpass { frequency: hz(frequency_hz), q: BUTTERWORTH_Q };
        for s in &mut self.highpass {
            s.set(highpass);
        }
        let top = (frequency_hz * LOWPASS_RATIO).min(0.45 * self.sample_rate);
        self.lowpass.set(FilterSpec::Lowpass { frequency: hz(top), q: BUTTERWORTH_Q });
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        for s in &mut self.highpass {
            s.prepare(sample_rate);
        }
        self.lowpass.prepare(sample_rate);
    }

    pub fn reset(&mut self) {
        for s in &mut self.highpass {
            s.reset();
        }
        self.lowpass.reset();
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let y = self.highpass[0].tick(x);
        let y = self.highpass[1].tick(y);
        self.lowpass.tick(y)
    }
}
