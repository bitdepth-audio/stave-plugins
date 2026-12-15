//! `Generator` — the harmonics of the low band, as powers of its
//! analytic signal.
//!
//! The low band `x` is turned into its analytic signal `z = re + j·im`
//! (an IIR Hilbert pair, zero latency). For one steady note `z` is a
//! phasor `A·e^{jφ}`, and `Re((z/A)ⁿ) = cos(nφ) = Tₙ(cos φ)`: the n-th
//! harmonic exactly, at the note's own level — Chebyshev polynomials
//! on a level-normalized signal, computed on the phasor so the
//! normalizer never sees a waveform's ripple. The generator is
//!
//! ```text
//!   D = max(E, |z|)               E: |z| followed, 2 ms up, 30 ms down
//!   u = z / D                     |u| ≤ 1
//!   h = D · Σ wₙ · Re(uⁿ)         n = 2..5
//! ```
//!
//! **Why this curve** (measured by `tests/generator_choice.rs`: two
//! notes at −10 dBFS each, the share of the energy each candidate puts
//! between FREQ and 6 × FREQ that lands on products which are neither
//! harmonics of either note nor sum tones `k·f₁ + m·f₂`):
//!
//! | candidate | 55 + 69 Hz | 41 + 62 Hz |
//! |---|---|---|
//! | Chebyshev on a peak-follower-normalized waveform | −11.0 dB | −9.7 dB |
//! | full-wave rectifier (even harmonics only) | −20.7 dB | −19.3 dB |
//! | analytic powers (this) | −22.5 dB | −22.8 dB |
//!
//! On one note all three hold their harmonic balance exactly from −40
//! to 0 dBFS (the rectifier is homogeneous; the other two normalize).
//! Powers of `z` contain only sum frequencies `k·f₁ + (n−k)·f₂` — the
//! difference tones that make a rectifier or a waveshaper growl on two
//! bass notes are absent except where `D` moves inside a beat. And the
//! rectifier cannot make odd harmonics at all, so CHARACTER needs a
//! normalizer anyway. The peak-normalized waveshaper also lifts a quiet
//! noise floor to full-scale harmonics; `D ≥ |z|` never amplifies.
//!
//! **Dynamics.** `D ≥ |z|` makes the attack instant: harmonics rise
//! with the note and never overshoot it (`|h| ≤ D·Σ|wₙ|`). The 30 ms
//! release is the shortest that bridges a full period of the lowest
//! note (40 Hz is 25 ms), so `D` rides the note, not the residual
//! quadrature ripple inside a cycle. A longer release buys only a few
//! dB less intermodulation (−23 → −27 dB at 200 ms, in the prototype
//! sweep of 20–200 ms) while making a decaying note's 3rd fall 3–11 dB
//! faster than the note. At 30 ms a note decaying with τ = 400 ms keeps
//! its H2 and H3 within 0.1 dB from 0.25 s to 1 s
//! (`tests/properties.rs`). There is no gain computer, so nothing
//! pumps: the generator is homogeneous of degree one (twice the input,
//! twice the harmonics).

use stave::dsp::primitives::filters::hilbert::Hilbert;
use stave::dsp::units::hz;
use stave::dsp::{EnvelopeFollower, EnvelopeTimes, Stage};

/// Normalizer attack and release (see the module doc).
pub const ATTACK_MS: f32 = 2.0;
pub const RELEASE_MS: f32 = 30.0;
/// −120 dBFS: a low band quieter than this makes no harmonics.
const FLOOR: f32 = 1e-6;
/// An alternating ±1e-20 under the Hilbert pair's input: its f64
/// allpass state then never decays into subnormals after silence.
const KEEP_ALIVE: f64 = 1e-20;
/// The Hilbert pair holds 90° ± 0.5° from here up.
const QUADRATURE_LOW_HZ: f32 = 15.0;

/// Within-family shape: the 4th at 0.6 of the 2nd, the 5th at 0.6 of
/// the 3rd (−4.4 dB), each family normalized to unit power so the even
/// and odd ends of CHARACTER are equally loud.
const UPPER: f32 = 0.6;

/// The harmonic weights `[w2, w3, w4, w5]` for CHARACTER `odd` (0 =
/// all even, 1 = all odd), constant total power: `Σ wₙ² = 1`, so at
/// unity gain the harmonics carry the fundamental's own power.
pub fn weights(odd: f32) -> [f32; 4] {
    let odd = odd.clamp(0.0, 1.0);
    let norm = 1.0 / (1.0 + UPPER * UPPER).sqrt();
    let (even, odd) = ((1.0 - odd).sqrt() * norm, odd.sqrt() * norm);
    [even, odd, even * UPPER, odd * UPPER]
}

/// What a sample made: the summed harmonics, the note's envelope, and each harmonic's
/// envelope (`D·|u|ⁿ·|wₙ|`) for the ladder.
#[derive(Clone, Copy, Debug, Default)]
pub struct Generated {
    pub sum: f32,
    /// The low band's envelope `|z|`.
    pub fundamental: f32,
    pub levels: [f32; 4],
}

#[derive(Clone, Debug)]
pub struct Generator {
    hilbert: Hilbert,
    follower: EnvelopeFollower,
    keep_alive: f64,
}

impl Default for Generator {
    fn default() -> Self {
        Self::new()
    }
}

impl Generator {
    pub fn new() -> Self {
        Self {
            hilbert: Hilbert::new(hz(QUADRATURE_LOW_HZ), 0.5),
            follower: EnvelopeFollower::new(EnvelopeTimes {
                attack_ms: ATTACK_MS,
                release_ms: RELEASE_MS,
                slow_release_ms: None,
            }),
            keep_alive: KEEP_ALIVE,
        }
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.hilbert.prepare(sample_rate);
        self.follower.prepare(sample_rate);
    }

    pub fn reset(&mut self) {
        self.hilbert.reset();
        self.follower.reset();
    }

    /// One low-band sample through the generator with weights `w`.
    #[inline]
    pub fn tick(&mut self, low: f32, w: &[f32; 4]) -> Generated {
        self.keep_alive = -self.keep_alive;
        let (re, im) = self.hilbert.analytic_f64(f64::from(low) + self.keep_alive);
        let (re, im) = (re as f32, im as f32);
        let magnitude = (re * re + im * im).sqrt();
        let envelope = self.follower.tick(magnitude);
        if magnitude <= FLOOR {
            // Under −120 dBFS: no harmonics (and no subnormal powers).
            return Generated::default();
        }
        let d = envelope.max(magnitude);
        let (ur, ui) = (re / d, im / d);
        // Re(u²) … Re(u⁵) by complex multiplication.
        let (r2, i2) = (ur * ur - ui * ui, 2.0 * ur * ui);
        let r3 = r2 * ur - i2 * ui;
        let (r4, i4) = (r2 * r2 - i2 * i2, 2.0 * r2 * i2);
        let r5 = r4 * ur - i4 * ui;
        let sum = d * (w[0] * r2 + w[1] * r3 + w[2] * r4 + w[3] * r5);
        // |u|ⁿ for the ladder.
        let m1 = magnitude / d;
        let m2 = m1 * m1;
        let levels = [d * m2 * w[0], d * m2 * m1 * w[1], d * m2 * m2 * w[2], d * m2 * m2 * m1 * w[3]];
        Generated { sum, fundamental: magnitude, levels }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights_hold_constant_power_and_lean_with_character() {
        for c in [0.0f32, 0.2, 0.35, 0.5, 0.8, 1.0] {
            let w = weights(c);
            let power: f32 = w.iter().map(|x| x * x).sum();
            assert!((power - 1.0).abs() < 1e-5, "character {c}: power {power}");
        }
        assert_eq!(weights(0.0)[1], 0.0);
        assert_eq!(weights(1.0)[0], 0.0);
    }

    #[test]
    fn silence_makes_no_harmonics() {
        let mut g = Generator::new();
        g.prepare(48_000.0);
        let w = weights(0.35);
        for _ in 0..96_000 {
            let out = g.tick(0.0, &w);
            assert_eq!(out.sum, 0.0);
        }
    }
}
