//! Why the generator is analytic powers: the three candidate curves,
//! measured on the two things a bass enhancer must get right.
//!
//! 1. Harmonic balance across level (one note, −40 vs 0 dBFS).
//! 2. Intermodulation on two bass notes: of the energy each candidate
//!    puts between FREQ and 6 × FREQ, how much lands on products that
//!    are neither harmonics of either note nor sum tones `k·f₁ + m·f₂`
//!    (difference tones and spread — the growl and mud).
//!
//! Every candidate gets the same low band and the same harmonic filter
//! (fourth-order high-pass at FREQ, second-order low-pass at 5 × FREQ).
//! Tones are whole hertz and the analysis one second, so every product
//! lands on an exact bin.

use stave::dsp::units::hz;
use stave::dsp::{Biquad, EnvelopeFollower, EnvelopeTimes, FilterSpec, Stage};
use stave_ballast_vst3::{weights, Generator};

const FS: f32 = 48_000.0;
const SPLIT: f32 = 90.0;
const SECOND: usize = 48_000;
const CHARACTER: f32 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Candidate {
    /// Chebyshev polynomials on the waveform divided by a peak follower
    /// (instant attack, 150 ms release).
    PeakNormalizedChebyshev,
    /// |x|: homogeneous, so level-stable, but even harmonics only.
    FullWaveRectifier,
    /// Ballast's generator.
    AnalyticPowers,
}

fn generate(candidate: Candidate, x: &[f32]) -> Vec<f32> {
    let w = weights(CHARACTER);
    let raw: Vec<f32> = match candidate {
        Candidate::PeakNormalizedChebyshev => {
            let mut follower = EnvelopeFollower::new(EnvelopeTimes { attack_ms: 0.0, release_ms: 150.0, slow_release_ms: None });
            follower.prepare(FS);
            x.iter()
                .map(|v| {
                    let e = follower.tick(v.abs()).max(1e-9);
                    let u = (v / e).clamp(-1.0, 1.0);
                    let t2 = 2.0 * u * u - 1.0;
                    let t3 = 2.0 * u * t2 - u;
                    let t4 = 2.0 * u * t3 - t2;
                    let t5 = 2.0 * u * t4 - t3;
                    e * (w[0] * t2 + w[1] * t3 + w[2] * t4 + w[3] * t5)
                })
                .collect()
        }
        Candidate::FullWaveRectifier => x.iter().map(|v| v.abs()).collect(),
        Candidate::AnalyticPowers => {
            let mut g = Generator::new();
            g.prepare(FS);
            x.iter().map(|v| g.tick(*v, &w).sum).collect()
        }
    };
    let q = core::f32::consts::FRAC_1_SQRT_2;
    let mut filters = [
        Biquad::new(FilterSpec::Highpass { frequency: hz(SPLIT), q }),
        Biquad::new(FilterSpec::Highpass { frequency: hz(SPLIT), q }),
        Biquad::new(FilterSpec::Lowpass { frequency: hz(5.0 * SPLIT), q }),
    ];
    for f in &mut filters {
        f.prepare(FS);
    }
    raw.iter().map(|v| filters.iter_mut().fold(*v, |y, f| f.tick(y))).collect()
}

fn sine(freq: f64, amplitude: f64, n: usize) -> Vec<f32> {
    (0..n).map(|i| ((core::f64::consts::TAU * freq * i as f64 / f64::from(FS)).sin() * amplitude) as f32).collect()
}

/// Power at whole-hertz `freq` over the last second.
fn power(x: &[f32], freq: u32) -> f64 {
    let start = x.len() - SECOND;
    let w = core::f64::consts::TAU * f64::from(freq) / f64::from(FS);
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for (i, v) in x[start..].iter().enumerate() {
        let t = w * (start + i) as f64;
        s += f64::from(*v) * t.sin();
        c += f64::from(*v) * t.cos();
    }
    (s * s + c * c) * 4.0 / (SECOND as f64 * SECOND as f64)
}

fn db10(x: f64) -> f64 {
    10.0 * x.max(1e-30).log10()
}

/// The share of in-band energy on difference tones and spread, dB.
fn intermodulation_db(candidate: Candidate, f1: u32, f2: u32) -> f64 {
    let n = 2 * SECOND;
    let x: Vec<f32> = sine(f64::from(f1), 0.316, n).iter().zip(sine(f64::from(f2), 0.316, n)).map(|(a, b)| a + b).collect();
    let y = generate(candidate, &x);
    let band = (0.7 * SPLIT) as u32..(6.0 * SPLIT) as u32;
    let harmonic = |f: u32| f.is_multiple_of(f1) || f.is_multiple_of(f2);
    let sum_tone = |f: u32| (1..8).any(|k| (1..8).any(|m| k * f1 + m * f2 == f));
    let (mut total, mut other) = (0.0, 0.0);
    for f in band {
        let p = power(&y, f);
        total += p;
        if !harmonic(f) && !sum_tone(f) {
            other += p;
        }
    }
    db10(other / total)
}

/// How far H2 (or H3) re the note moves between −40 and 0 dBFS, dB.
fn level_drift_db(candidate: Candidate) -> f64 {
    let at = |level_db: f64, k: u32| {
        let amplitude = 10f64.powf(level_db / 20.0);
        let y = generate(candidate, &sine(60.0, amplitude, 2 * SECOND));
        db10(power(&y, 60 * k) / (amplitude * amplitude))
    };
    // (The rectifier has no H3 at either level: both read −300 dB.)
    (at(0.0, 2) - at(-40.0, 2)).abs().max((at(0.0, 3) - at(-40.0, 3)).abs())
}

#[test]
fn analytic_powers_win_on_intermodulation_and_hold_level() {
    let candidates = [Candidate::PeakNormalizedChebyshev, Candidate::FullWaveRectifier, Candidate::AnalyticPowers];
    let pairs = [(55u32, 69u32), (41, 62)];
    let mut table = Vec::new();
    for c in candidates {
        let imd: Vec<f64> = pairs.iter().map(|(a, b)| intermodulation_db(c, *a, *b)).collect();
        let drift = level_drift_db(c);
        eprintln!("{c:?}: off-harmonic/difference energy {imd:.1?} dB of in-band (pairs {pairs:?}); level drift {drift:.3} dB");
        table.push((c, imd, drift));
    }
    let (_, ours, drift) = table.iter().find(|(c, ..)| *c == Candidate::AnalyticPowers).unwrap();
    assert!(*drift < 0.1, "analytic powers drift {drift:.2} dB with level");
    for (c, imd, _) in &table {
        if *c != Candidate::AnalyticPowers {
            for (k, v) in imd.iter().enumerate() {
                assert!(ours[k] < *v, "{c:?} beats analytic powers on {:?}: {v:.1} vs {:.1} dB", pairs[k], ours[k]);
            }
        }
    }
}
