//! `Formant` — the choir's mouth: two band-passes per side at the first
//! two formants of a sung vowel, swept A → E → I → O → U by VOWEL, their
//! width set by FOCUS. The bands are TPT state-variable filters (stable
//! while their frequency moves every sample); their level is held as
//! FOCUS narrows them, so the knob changes the colour, not the volume.
//! A little of the unfiltered choir stays under the bands so a vowel
//! never thins to a whistle.

use core::f32::consts::PI;

/// The vowels, in VOWEL's order.
pub const LETTERS: [&str; 5] = ["A", "E", "I", "O", "U"];

/// Each vowel's first two formants (Hz): an adult voice, sung.
const VOWELS: [(f32, f32); 5] = [
    (730.0, 1090.0), // A
    (530.0, 1840.0), // E
    (270.0, 2290.0), // I
    (570.0, 840.0),  // O
    (300.0, 870.0),  // U
];

/// The second formant's level against the first.
const F2_LEVEL: f32 = 0.7;
/// The bands' level once their width is normalised.
const BANDS: f32 = 1.1;
/// The unfiltered choir kept under the bands.
const DRY: f32 = 0.2;
/// FOCUS's span of damping (k = 1/Q): wide at 0, narrow at 1.
const K_WIDE: f32 = 0.9;
const K_NARROW: f32 = 0.12;

/// The two formants (Hz) at VOWEL position `t` (0..1), glided in log
/// frequency between neighbouring vowels.
pub fn formants(t: f32) -> (f32, f32) {
    let scaled = t.clamp(0.0, 1.0) * 4.0;
    let i = (scaled as usize).min(3);
    let frac = scaled - i as f32;
    let (a1, a2) = VOWELS[i];
    let (b1, b2) = VOWELS[i + 1];
    let glide = |a: f32, b: f32| a * (b / a).powf(frac);
    (glide(a1, b1), glide(a2, b2))
}

/// The bands' damping (k = 1/Q) at FOCUS `focus` (0..1).
pub fn damping(focus: f32) -> f32 {
    K_WIDE * (K_NARROW / K_WIDE).powf(focus.clamp(0.0, 1.0))
}

/// The level the band outputs take at damping `k`: a band-pass of
/// damping k peaks at 1/k and passes a share of broadband energy in
/// proportion to k, so √k holds its loudness as it narrows.
fn band_gain(k: f32) -> f32 {
    BANDS * k.sqrt()
}

/// The mouth's magnitude response at `hz` for VOWEL `vowel` and FOCUS
/// `focus` (the analog prototype; what the face draws).
pub fn response(hz: f32, vowel: f32, focus: f32) -> f32 {
    let (f1, f2) = formants(vowel);
    let k = damping(focus);
    let band = |fc: f32| {
        let w = hz / fc;
        w / ((1.0 - w * w).powi(2) + (k * w).powi(2)).sqrt()
    };
    DRY + band_gain(k) * (band(f1) + F2_LEVEL * band(f2))
}

/// One TPT state-variable band-pass.
#[derive(Clone, Copy, Debug, Default)]
struct Band {
    s1: f32,
    s2: f32,
}

impl Band {
    #[inline]
    fn tick(&mut self, x: f32, g: f32, k: f32) -> f32 {
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = x - self.s2;
        let v1 = a1 * self.s1 + a2 * v3;
        let v2 = self.s2 + a2 * self.s1 + a3 * v3;
        self.s1 = 2.0 * v1 - self.s1;
        self.s2 = 2.0 * v2 - self.s2;
        v1
    }
}

pub struct Formant {
    sample_rate: f32,
    first: [Band; 2],
    second: [Band; 2],
    /// The coefficients and what they were computed for.
    g1: f32,
    g2: f32,
    k: f32,
    gain: f32,
    at: Option<(f32, f32)>,
}

impl Formant {
    pub fn new() -> Self {
        Self {
            sample_rate: 48_000.0,
            first: [Band::default(); 2],
            second: [Band::default(); 2],
            g1: 0.0,
            g2: 0.0,
            k: 1.0,
            gain: 0.0,
            at: None,
        }
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.at = None;
        self.reset();
    }

    pub fn reset(&mut self) {
        self.first = [Band::default(); 2];
        self.second = [Band::default(); 2];
    }

    /// Aim the bands (cheap when nothing moved).
    #[inline]
    pub fn set(&mut self, vowel: f32, focus: f32) {
        if self.at == Some((vowel, focus)) {
            return;
        }
        self.at = Some((vowel, focus));
        let (f1, f2) = formants(vowel);
        let warp = |hz: f32| (PI * (hz / self.sample_rate).min(0.45)).tan();
        self.g1 = warp(f1);
        self.g2 = warp(f2);
        self.k = damping(focus);
        self.gain = band_gain(self.k);
    }

    #[inline]
    pub fn tick(&mut self, x: [f32; 2]) -> [f32; 2] {
        let mut y = [0.0; 2];
        for ch in 0..2 {
            let a = self.first[ch].tick(x[ch], self.g1, self.k);
            let b = self.second[ch].tick(x[ch], self.g2, self.k);
            y[ch] = DRY * x[ch] + self.gain * (a + F2_LEVEL * b);
        }
        y
    }
}

impl Default for Formant {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_vowels_land_on_their_formants() {
        assert_eq!(formants(0.0), VOWELS[0]);
        let (f1, f2) = formants(1.0);
        assert!((f1 - VOWELS[4].0).abs() < 0.01 && (f2 - VOWELS[4].1).abs() < 0.01);
        let (f1, _) = formants(0.5);
        assert!((f1 - VOWELS[2].0).abs() < 0.01);
    }

    #[test]
    fn the_response_peaks_at_the_first_formant() {
        let (f1, _) = formants(0.0);
        let peak = response(f1, 0.0, 0.8);
        assert!(peak > response(f1 * 0.5, 0.0, 0.8) && peak > response(150.0, 0.0, 0.8));
    }
}
