//! FOLLOW: the song's chord or scale (the host's harmony) picks which of
//! the twelve strings the detector may wake. Each string's gate glides
//! to open or shut over ~30 ms, so a chord change re-tunes the harp
//! without a step in its drive; a string already ringing rings out.
//! Open gates are exactly 1, so FOLLOW OFF is the harp unchanged.

use stave::prelude::*;

use super::detect::CLASSES;
use crate::params::Follow;

/// Every string awake.
const ALL: u16 = (1 << CLASSES) - 1;
/// The gates' glide.
const GLIDE_S: f32 = 0.03;
/// A gate this close to its target lands on it (−60 dB). It has to be
/// wide: near 1 a glide's step falls under half an `f32` ulp and stalls
/// (at 48 kHz about 4e-5 short; further at higher rates).
const SNAP: f32 = 1e-3;

pub struct Awake {
    gate: [f32; CLASSES],
    coeff: f32,
}

impl Awake {
    pub fn new() -> Self {
        Self { gate: [1.0; CLASSES], coeff: 0.0 }
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.coeff = (-1.0 / (GLIDE_S * sample_rate)).exp();
    }

    pub fn reset(&mut self) {
        self.gate = [1.0; CLASSES];
    }

    /// The strings FOLLOW leaves awake this block, as pitch-class bits
    /// (bit 0 = C): all of them without harmony, with N.C. for CHORD, or
    /// with no key for SCALE.
    pub fn mask(follow: Follow, harmony: Option<&HarmonyContext>) -> u16 {
        let bits = match (follow.0, harmony) {
            (1, Some(h)) if h.root().is_some() => h.chord_tones().bits(),
            (2, Some(h)) if h.key().is_some() => h.scale().bits(),
            _ => ALL,
        };
        if bits == 0 { ALL } else { bits }
    }

    /// Scale each string's excitation by its gate, gliding the gates
    /// toward `mask`. Nothing to do once every gate is open and stays so.
    #[inline]
    pub fn tick(&mut self, mask: u16, exc: &mut [f32; CLASSES]) {
        if mask == ALL && self.gate == [1.0; CLASSES] {
            return;
        }
        for (c, (g, e)) in self.gate.iter_mut().zip(exc.iter_mut()).enumerate() {
            let target = if mask & (1 << c) != 0 { 1.0 } else { 0.0 };
            let next = target + (*g - target) * self.coeff;
            *g = if (next - target).abs() < SNAP { target } else { next };
            *e *= *g;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gates_glide_shut_and_land_open_exactly() {
        for rate in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
            glide_at(rate);
        }
    }

    fn glide_at(rate: f32) {
        let mut a = Awake::new();
        a.prepare(rate);
        let c_only = 1;
        let mut exc = [1.0; CLASSES];
        a.tick(c_only, &mut exc);
        assert_eq!(exc[0], 1.0, "C stays open");
        assert!(exc[1] > 0.99 && exc[1] < 1.0, "C# starts to close, no step: {}", exc[1]);
        for _ in 0..rate as usize {
            exc = [1.0; CLASSES];
            a.tick(c_only, &mut exc);
        }
        assert_eq!(exc[1], 0.0, "shut after a second");
        for _ in 0..rate as usize {
            exc = [1.0; CLASSES];
            a.tick(ALL, &mut exc);
        }
        assert_eq!(a.gate, [1.0; CLASSES], "every gate back at exactly 1");
    }
}
