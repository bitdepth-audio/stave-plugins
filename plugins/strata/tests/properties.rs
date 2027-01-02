//! Strata's OWN properties — what only this plugin can promise.

use stave_strata_vst3::Strata;
use stave_test::PluginHarness;

const SR: f32 = 48_000.0;
const BLOCK: usize = 256;

/// Render `input` (both channels) through Strata set to `set`; returns
/// the left output and the reported latency.
fn render(set: &[(&str, f64)], input: &[f32]) -> (Vec<f32>, usize) {
    let mut b = PluginHarness::<Strata>::builder().sample_rate(SR).block_size(BLOCK);
    for (k, v) in set {
        b = b.set(k, *v);
    }
    let mut h = b.build();
    let lat = h.latency() as usize;
    let mut out = Vec::with_capacity(input.len());
    for chunk in input.chunks(BLOCK) {
        let mut buf = [0.0f32; BLOCK];
        buf[..chunk.len()].copy_from_slice(chunk);
        for ch in h.inputs_mut() {
            ch.copy_from_slice(&buf);
        }
        h.process(&[]);
        out.extend_from_slice(&h.outputs()[0][..chunk.len()]);
    }
    (out, lat)
}

fn sine(hz: f64, amp: f64, n: usize) -> Vec<f32> {
    (0..n).map(|i| (amp * (std::f64::consts::TAU * hz * i as f64 / f64::from(SR)).sin()) as f32).collect()
}

/// A plucked-string-ish test signal: decaying harmonic notes.
fn guitar(n: usize) -> Vec<f32> {
    let notes = [82.4, 110.0, 146.8, 196.0];
    (0..n)
        .map(|i| {
            let t = i as f64 / f64::from(SR);
            let k = (t * 2.0) as usize % notes.len();
            let tn = t % 0.5;
            let env = (-tn * 5.0).exp() * (tn * 400.0).min(1.0);
            let f = notes[k];
            let s: f64 = (1..8).map(|h| (std::f64::consts::TAU * f * h as f64 * tn).sin() / (h as f64).powf(1.3)).sum();
            (0.25 * env * s) as f32
        })
        .collect()
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}

/// Energy (dB re total) of everything that is NOT a harmonic of `f0`:
/// aliasing (and noise), measured with a Blackman-Harris windowed DFT.
fn inharmonic_db(x: &[f32], f0: f64) -> f64 {
    let n = x.len();
    let w = |i: usize| {
        let a = std::f64::consts::TAU * i as f64 / (n - 1) as f64;
        0.35875 - 0.48829 * a.cos() + 0.14128 * (2.0 * a).cos() - 0.01168 * (3.0 * a).cos()
    };
    let xs: Vec<f64> = x.iter().enumerate().map(|(i, v)| f64::from(*v) * w(i)).collect();
    let bin_hz = f64::from(SR) / n as f64;
    let (mut harm, mut other) = (0.0, 0.0);
    // Direct DFT on a coarse grid of bins (every bin up to 20 kHz).
    let kmax = (20_000.0 / bin_hz) as usize;
    for k in 1..kmax {
        let f = k as f64 * bin_hz;
        let (mut re, mut im) = (0.0, 0.0);
        let dw = std::f64::consts::TAU * k as f64 / n as f64;
        let (c, s) = (dw.cos(), dw.sin());
        let (mut cr, mut ci) = (1.0f64, 0.0f64);
        for v in &xs {
            re += v * cr;
            im -= v * ci;
            let t = cr * c - ci * s;
            ci = cr * s + ci * c;
            cr = t;
        }
        let p = re * re + im * im;
        let near = {
            let h = (f / f0).round();
            h >= 1.0 && (f - h * f0).abs() <= 4.0 * bin_hz
        };
        if near {
            harm += p;
        } else {
            other += p;
        }
    }
    10.0 * (other / (harm + other)).log10()
}

/// MIX 0 is the input, delayed: by the wet path's exact (fractional)
/// delay, which sits within one sample under the reported latency.
#[test]
fn mix_zero_is_the_dry_delayed_by_the_latency() {
    let x = sine(440.0, 0.3, 12_000);
    for q in [(0.0, 0.0, 1.0), (2.0, 1.0, 2.0), (4.0, 0.0, 0.0), (1.0, 1.0, 1.0)] {
        let (y, lat) = render(&[("mix", 0.0), ("oversampling", q.0), ("filter", q.1), ("adaa", q.2)], &x);
        // Least-squares fraction mu: y[i] ≈ (1 − mu)·x[i − lat] + mu·x[i − lat + 1].
        let (mut num, mut den) = (0.0f64, 0.0f64);
        for i in 4_000..12_000 {
            let a = f64::from(x[i - lat]);
            let d = f64::from(x[i - lat + 1]) - a;
            num += (f64::from(y[i]) - a) * d;
            den += d * d;
        }
        let mu = num / den;
        assert!((-0.01..1.0).contains(&mu), "quality {q:?}: fraction {mu}");
        let err = (4_000..12_000)
            .map(|i| {
                let a = f64::from(x[i - lat]);
                (f64::from(y[i]) - (a + mu * (f64::from(x[i - lat + 1]) - a))).abs()
            })
            .fold(0.0, f64::max);
        assert!(err < 1e-3, "quality {q:?}: not a pure delay (residual {err})");
    }
}

#[test]
fn latency_is_the_same_at_every_quality() {
    let lat = |os: f64, ph: f64, ad: f64| {
        let h = PluginHarness::<Strata>::builder().sample_rate(SR).set("oversampling", os).set("filter", ph).set("adaa", ad).build();
        h.latency()
    };
    let l0 = lat(0.0, 0.0, 0.0);
    for os in 0..5 {
        for ph in 0..2 {
            for ad in 0..3 {
                assert_eq!(lat(f64::from(os), f64::from(ph), f64::from(ad)), l0);
            }
        }
    }
}

/// The QUALITY panel does what it says: at 1×, each ADAA order cuts the
/// aliasing of a hard-driven high note; oversampling cuts it further.
#[test]
fn adaa_and_oversampling_cut_aliasing() {
    let f0 = 2_489.0; // D#7: its harmonics fold all over the band at 48 kHz
    let x = sine(f0, 0.3, 16_384 + 4_096);
    let measure = |ad: f64, os: f64| {
        let (y, _) = render(&[("state", 4.0), ("gain", 0.9), ("adaa", ad), ("oversampling", os), ("treble", 0.0)], &x);
        inharmonic_db(&y[4_096..4_096 + 16_384], f0)
    };
    let off = measure(0.0, 0.0);
    let first = measure(1.0, 0.0);
    let second = measure(2.0, 0.0);
    let first_4x = measure(1.0, 2.0);
    let second_16x = measure(2.0, 4.0);
    eprintln!("aliasing re total: off {off:.1}  1st {first:.1}  2nd {second:.1}  1st@4x {first_4x:.1}  2nd@16x {second_16x:.1} dB");
    assert!(first < off - 6.0, "1st order: {first} vs off {off}");
    assert!(second < first - 3.0, "2nd order: {second} vs 1st {first}");
    assert!(first_4x < first - 10.0, "4×: {first_4x} vs 1×: {first}");
    assert!(second_16x < -70.0, "the best setting: {second_16x}");
}

/// Below 9 V the supply starves the stages toward cutoff: quiet playing
/// gates out far more than loud playing does (sputter), and 18 V is the
/// most open.
#[test]
fn voltage_starves_quiet_notes_into_a_gate() {
    let quiet = sine(196.0, 0.004, 24_000);
    let loud = sine(196.0, 0.25, 24_000);
    let level = |v: f64, x: &[f32]| rms(&render(&[("state", 2.0), ("voltage", v), ("gain", 0.6)], x).0[8_000..]);
    let quiet_drop = db(level(3.0, &quiet)) - db(level(9.0, &quiet));
    let loud_drop = db(level(3.0, &loud)) - db(level(9.0, &loud));
    eprintln!("3 V vs 9 V: quiet {quiet_drop:.1} dB, loud {loud_drop:.1} dB");
    assert!(quiet_drop < loud_drop - 10.0, "quiet {quiet_drop} loud {loud_drop}");
}

/// Every state at its defaults lands within a few dB of the others on a
/// guitar-like signal, so stepping STATE compares sounds, not levels.
#[test]
fn states_are_level_matched() {
    let x = guitar(48_000 * 2);
    let levels: Vec<f64> = (0..5).map(|s| db(rms(&render(&[("state", f64::from(s))], &x).0[4_800..]))).collect();
    eprintln!("state levels (dBFS RMS): {levels:?}");
    let (lo, hi) = levels.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    assert!(hi - lo < 2.0, "{levels:?}");
    assert!((-20.0..-8.0).contains(&hi), "{levels:?}");
}

/// The states sound different: their long-term spectra (48 log-spaced
/// points, 60 Hz – 12 kHz, level-normalized) differ pairwise by more
/// than 2 dB RMS.
#[test]
fn states_differ() {
    let x = guitar(48_000 * 2);
    let spectra: Vec<Vec<f64>> = (0..5)
        .map(|s| {
            let (y, _) = render(&[("state", f64::from(s))], &x);
            let freqs: Vec<f64> = (0..48).map(|i| 60.0 * (200.0f64).powf(i as f64 / 47.0)).collect();
            let mut p = vec![0.0f64; freqs.len()];
            for seg in y[4_800..].as_chunks::<4_096>().0 {
                for (k, f) in freqs.iter().enumerate() {
                    let (mut re, mut im) = (0.0, 0.0);
                    for (n, v) in seg.iter().enumerate() {
                        let w = 0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / 4_095.0).cos();
                        let a = std::f64::consts::TAU * f * n as f64 / f64::from(SR);
                        re += w * f64::from(*v) * a.cos();
                        im += w * f64::from(*v) * a.sin();
                    }
                    p[k] += re * re + im * im;
                }
            }
            let total: f64 = p.iter().sum();
            p.iter().map(|v| 10.0 * (v / total).max(1e-12).log10()).collect()
        })
        .collect();
    for i in 0..5 {
        for j in i + 1..5 {
            let d = (spectra[i].iter().zip(&spectra[j]).map(|(a, b)| (a - b).powi(2)).sum::<f64>() / 48.0).sqrt();
            eprintln!("states {i}-{j}: {d:.1} dB apart");
            assert!(d > 2.0, "states {i} and {j} too alike: {d:.2} dB");
        }
    }
}

/// Second-order ADAA on exact antiderivatives adds no noise floor: a
/// quiet note decays to silence without crackle at every state.
#[test]
fn second_order_has_no_noise_floor() {
    for s in 0..5 {
        let mut x = sine(330.0, 0.01, 24_000);
        for (i, v) in x.iter_mut().enumerate() {
            *v *= (-(i as f32) / 6_000.0).exp();
        }
        let (y2, _) = render(&[("state", f64::from(s)), ("adaa", 2.0), ("oversampling", 0.0)], &x);
        let (y1, _) = render(&[("state", f64::from(s)), ("adaa", 1.0), ("oversampling", 0.0)], &x);
        // High-passed residual (first difference twice) compared between orders.
        let hf = |y: &[f32]| rms(&y.windows(3).map(|w| w[2] - 2.0 * w[1] + w[0]).collect::<Vec<_>>()[12_000..]);
        let (n2, n1) = (hf(&y2), hf(&y1));
        assert!(n2 <= n1 * 1.5 + 1e-7, "state {s}: 2nd-order HF {n2} vs 1st {n1}");
    }
}

#[test]
fn silence_in_silence_out() {
    for s in 0..5 {
        let (y, _) = render(&[("state", f64::from(s)), ("voltage", 3.0), ("gain", 1.0), ("adaa", 2.0)], &vec![0.0; 9_600]);
        let peak = y.iter().fold(0.0f32, |a, v| a.max(v.abs()));
        assert!(peak < 1e-6, "state {s}: {peak}");
    }
}

/// Frames after the input ends until Strata's output last rises above
/// −120 dBFS, and the tail it reports (latency included), with `set`.
fn ring_and_tail(set: &[(&str, f64)]) -> (usize, usize) {
    let mut b = PluginHarness::<Strata>::builder().sample_rate(SR).block_size(BLOCK);
    for (k, v) in set {
        b = b.set(k, *v);
    }
    let mut h = b.build();
    let stave::Tail::Samples(tail) = h.tail() else {
        panic!("Strata reports a finite tail");
    };
    let (sounding, total) = (SR as usize, 3 * SR as usize);
    let mut s = 1u32;
    let mut out = Vec::with_capacity(total);
    for b in 0..total / BLOCK {
        for ch in h.inputs_mut() {
            for (i, x) in ch.iter_mut().enumerate() {
                *x = if b * BLOCK + i < sounding {
                    s ^= s << 13;
                    s ^= s >> 17;
                    s ^= s << 5;
                    (s as f32 / u32::MAX as f32 - 0.5) * 0.5
                } else {
                    0.0
                };
            }
        }
        h.process(&[]);
        out.extend_from_slice(&h.outputs()[0]);
    }
    let last = out.iter().rposition(|y| y.abs() > 1e-6).unwrap_or(0);
    (last.saturating_sub(sounding), tail as usize)
}

#[test]
fn the_tail_covers_the_ring_out() {
    // A host may stop running a plugin once its input has been silent
    // for the tail it reports: whatever it still sounds then is cut.
    for state in 0..5 {
        for gain in [0.0, 0.5, 1.0] {
            let (ring, tail) = ring_and_tail(&[("state", f64::from(state)), ("gain", gain)]);
            assert!(ring <= tail, "state {state}, gain {gain}: rings {ring} frames past the input, the tail is {tail}");
        }
    }
}
