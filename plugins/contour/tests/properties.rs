//! Contour's OWN properties, measured through the whole plugin (bands →
//! solo → resonance control → output). Everything arrives LATENCY late.
//! * Every band out and resonance control out: the input, bit for bit.
//! * Each band type measures as the RBJ cookbook's response (computed
//!   here independently) within 0.2 dB; cuts fall 12/24/36/48 dB an
//!   octave past the corner.
//! * M and S bands touch only the mid or only the side.
//! * A dynamic band ducks a loud tone in its band by about its range
//!   and leaves a quiet one alone.
//! * Resonance control pulls a sine out of pink noise and leaves the
//!   noise alone; FOCUS keeps it off what lies outside; DELTA is exactly
//!   what it removes.
//! * Switching things never clicks; silence stays silent; the latency
//!   never moves.

use std::f64::consts::{FRAC_1_SQRT_2, PI};

use stave_contour_vst3::{Contour, LATENCY};
use stave_test::PluginHarness;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;
const LAT: usize = LATENCY as usize;

/// Every band slot emptied and resonance control out.
fn nothing() -> Vec<(String, f64)> {
    let mut v: Vec<(String, f64)> = (1..=8).map(|k| (format!("b{k} used"), 0.0)).collect();
    v.push(("resonance".into(), 0.0));
    v
}

/// Just band 1, as given (`field`, value), resonance control out.
fn band1(fields: &[(&str, f64)]) -> Vec<(String, f64)> {
    let mut v = nothing();
    v.push(("b1 used".into(), 1.0));
    v.extend(fields.iter().map(|(f, x)| (format!("b1 {f}"), *x)));
    v
}

fn harness(set: &[(String, f64)]) -> PluginHarness<Contour> {
    set.iter().fold(PluginHarness::<Contour>::builder().sample_rate(FS).block_size(BLOCK), |b, (n, v)| b.set(n, *v)).build()
}

/// Run stereo input through; `between(block, harness)` may move params.
fn run_with(h: &mut PluginHarness<Contour>, l: &[f32], r: &[f32], mut between: impl FnMut(usize, &mut PluginHarness<Contour>)) -> (Vec<f32>, Vec<f32>) {
    let (mut ol, mut or) = (Vec::with_capacity(l.len()), Vec::with_capacity(l.len()));
    for (i, start) in (0..l.len()).step_by(BLOCK).enumerate() {
        between(i, h);
        let end = (start + BLOCK).min(l.len());
        let n = end - start;
        h.input_mut(0)[..n].copy_from_slice(&l[start..end]);
        h.input_mut(0)[n..].fill(0.0);
        h.input_mut(1)[..n].copy_from_slice(&r[start..end]);
        h.input_mut(1)[n..].fill(0.0);
        h.process(&[]);
        ol.extend_from_slice(&h.outputs()[0][..n]);
        or.extend_from_slice(&h.outputs()[1][..n]);
    }
    (ol, or)
}

fn render(set: &[(String, f64)], l: &[f32], r: &[f32]) -> (Vec<f32>, Vec<f32>) {
    run_with(&mut harness(set), l, r, |_, _| {})
}

fn secs(s: f32) -> usize {
    (s * FS) as usize
}

fn tone(n: usize, hz: f64, amp: f64) -> Vec<f32> {
    (0..n).map(|i| (amp * (2.0 * PI * hz * i as f64 / f64::from(FS)).sin()) as f32).collect()
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-15).log10()
}

/// Pink noise (Kellet's filter on a xorshift), about 0.1 RMS.
fn pink(n: usize, seed: u64) -> Vec<f32> {
    let mut s = seed | 1;
    let mut b = [0.0f64; 7];
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let w = (s >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0;
            b[0] = 0.99886 * b[0] + w * 0.0555179;
            b[1] = 0.99332 * b[1] + w * 0.0750759;
            b[2] = 0.969 * b[2] + w * 0.153852;
            b[3] = 0.8665 * b[3] + w * 0.3104856;
            b[4] = 0.55 * b[4] + w * 0.5329522;
            b[5] = -0.7616 * b[5] - w * 0.016898;
            let o = b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + w * 0.5362;
            b[6] = w * 0.115926;
            (o * 0.035) as f32
        })
        .collect()
}

/// The amplitude at `hz` in `x` (Hann-windowed DFT).
fn amplitude(x: &[f32], hz: f64) -> f64 {
    let n = x.len();
    let (mut re, mut im) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let w = 0.5 - 0.5 * (2.0 * PI * i as f64 / n as f64).cos();
        let ph = 2.0 * PI * hz * i as f64 / f64::from(FS);
        re += f64::from(*v) * w * ph.cos();
        im += f64::from(*v) * w * ph.sin();
    }
    (re * re + im * im).sqrt() * 4.0 / n as f64
}

// ------------------------------------------------- the reference: RBJ

/// An RBJ cookbook biquad `[b0, b1, b2, a1, a2]` (normalized).
type Biquad = [f64; 5];

fn rbj(kind: &str, f0: f64, gain: f64, q: f64) -> Biquad {
    let w0 = 2.0 * PI * f0 / f64::from(FS);
    let (cs, sn) = (w0.cos(), w0.sin());
    let a = 10f64.powf(gain / 40.0);
    let al = sn / (2.0 * q);
    let sa = 2.0 * a.sqrt() * al;
    let (b0, b1, b2, a0, a1, a2) = match kind {
        "bell" => (1.0 + al * a, -2.0 * cs, 1.0 - al * a, 1.0 + al / a, -2.0 * cs, 1.0 - al / a),
        "lshelf" => (
            a * ((a + 1.0) - (a - 1.0) * cs + sa),
            2.0 * a * ((a - 1.0) - (a + 1.0) * cs),
            a * ((a + 1.0) - (a - 1.0) * cs - sa),
            (a + 1.0) + (a - 1.0) * cs + sa,
            -2.0 * ((a - 1.0) + (a + 1.0) * cs),
            (a + 1.0) + (a - 1.0) * cs - sa,
        ),
        "hshelf" => (
            a * ((a + 1.0) + (a - 1.0) * cs + sa),
            -2.0 * a * ((a - 1.0) + (a + 1.0) * cs),
            a * ((a + 1.0) + (a - 1.0) * cs - sa),
            (a + 1.0) - (a - 1.0) * cs + sa,
            2.0 * ((a - 1.0) - (a + 1.0) * cs),
            (a + 1.0) - (a - 1.0) * cs - sa,
        ),
        "notch" => (1.0, -2.0 * cs, 1.0, 1.0 + al, -2.0 * cs, 1.0 - al),
        "lcut" => ((1.0 + cs) / 2.0, -(1.0 + cs), (1.0 + cs) / 2.0, 1.0 + al, -2.0 * cs, 1.0 - al),
        "hcut" => ((1.0 - cs) / 2.0, 1.0 - cs, (1.0 - cs) / 2.0, 1.0 + al, -2.0 * cs, 1.0 - al),
        _ => unreachable!(),
    };
    [b0 / a0, b1 / a0, b2 / a0, a1 / a0, a2 / a0]
}

fn biquad_db(c: &Biquad, hz: f64) -> f64 {
    let w = 2.0 * PI * hz / f64::from(FS);
    let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
    let (nr, ni) = (c[0] + c[1] * c1 + c[2] * c2, -(c[1] * s1 + c[2] * s2));
    let (dr, di) = (1.0 + c[3] * c1 + c[4] * c2, -(c[3] * s1 + c[4] * s2));
    10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di)).log10()
}

/// A Butterworth cut of `order` (2, 4, 6, 8) as RBJ sections.
fn butterworth(kind: &str, f0: f64, order: usize) -> Vec<Biquad> {
    let qs: &[f64] = match order {
        2 => &[FRAC_1_SQRT_2],
        4 => &[0.541_196_100, 1.306_562_965],
        6 => &[0.517_638_090, FRAC_1_SQRT_2, 1.931_851_653],
        _ => &[0.509_795_579, 0.601_344_887, 0.899_976_223, 2.562_915_448],
    };
    qs.iter().map(|q| rbj(kind, f0, 0.0, *q)).collect()
}

/// The plugin's gain (dB) at each of `freqs` for band 1 set as given,
/// measured with one multi-tone.
fn measured(fields: &[(&str, f64)], freqs: &[f64]) -> Vec<f64> {
    let n = secs(1.5);
    let mut x = vec![0.0f32; n];
    for &f in freqs {
        for (v, t) in x.iter_mut().zip(tone(n, f, 0.08)) {
            *v += t;
        }
    }
    let (out, _) = render(&band1(fields), &x, &x);
    let (a, w) = (secs(0.3), 32_768);
    freqs.iter().map(|&f| db(amplitude(&out[a + LAT..a + LAT + w], f) / amplitude(&x[a..a + w], f))).collect()
}

// ------------------------------------------------- the properties

#[test]
fn everything_out_is_the_input_bit_exact_delayed_by_the_latency() {
    let (l, r) = (pink(secs(0.4), 3), tone(secs(0.4), 333.0, 0.4));
    let (ol, or) = render(&nothing(), &l, &r);
    for i in 0..l.len() {
        let (wl, wr) = if i < LAT { (0.0f32, 0.0f32) } else { (l[i - LAT], r[i - LAT]) };
        assert!(ol[i].to_bits() == wl.to_bits() && or[i].to_bits() == wr.to_bits(), "sample {i}");
    }
}

#[test]
fn the_latency_is_the_frame_whatever_is_switched() {
    let mut h = harness(&nothing());
    assert_eq!(h.latency(), LATENCY);
    h.set("resonance", 1.0);
    h.set("b1 used", 1.0);
    assert_eq!(h.latency(), LATENCY);
    assert_eq!(LATENCY, 2047);
}

#[test]
fn each_band_type_measures_as_the_cookbook() {
    let cases: [(&str, f64, f64, f64, u32, f64); 6] = [
        ("bell", 1_000.0, 6.0, 1.2, 0, 1.0),
        ("lshelf", 300.0, -8.0, 0.71, 1, 1.0),
        ("hshelf", 4_000.0, 5.0, 0.71, 2, 1.0),
        ("lcut", 500.0, 0.0, 0.9, 4, 0.0),
        ("hcut", 2_000.0, 0.0, 1.4, 5, 0.0),
        ("notch", 1_000.0, 0.0, 2.0, 3, 1.0),
    ];
    for (kind, f0, gain, q, index, _) in cases {
        let freqs: Vec<f64> = [0.25, 0.6, 0.85, 1.25, 1.9, 4.0].iter().map(|m| (f0 * m).round()).collect();
        let got = measured(&[("type", f64::from(index)), ("freq", f0), ("gain", gain), ("q", q), ("slope", 0.0)], &freqs);
        let reference = rbj(kind, f0, gain, q);
        for (f, g) in freqs.iter().zip(&got) {
            let want = biquad_db(&reference, *f);
            assert!((g - want).abs() < 0.2, "{kind} at {f} Hz: measured {g:+.3} dB, cookbook {want:+.3} dB");
        }
    }
}

#[test]
fn cuts_fall_by_their_slope_an_octave_past_the_corner() {
    for (slope, order) in [(0u32, 2usize), (1, 4), (2, 6), (3, 8)] {
        let got = measured(&[("type", 4.0), ("freq", 1_000.0), ("q", FRAC_1_SQRT_2), ("slope", f64::from(slope))], &[500.0, 4_000.0]);
        let want: f64 = butterworth("lcut", 1_000.0, order).iter().map(|c| biquad_db(c, 500.0)).sum();
        let nominal = -6.0 * order as f64;
        assert!((got[0] - want).abs() < 0.3, "{order}-pole low cut at 500 Hz: {:+.2} dB, Butterworth {want:+.2}", got[0]);
        assert!((got[0] - nominal).abs() < 1.0, "{order}-pole low cut an octave down: {:+.2} dB, not about {nominal} dB", got[0]);
        assert!(got[1].abs() < 0.1, "{order}-pole low cut leaves 4 kHz alone: {:+.2}", got[1]);
        let got = measured(&[("type", 5.0), ("freq", 1_000.0), ("q", FRAC_1_SQRT_2), ("slope", f64::from(slope))], &[2_000.0]);
        let want: f64 = butterworth("hcut", 1_000.0, order).iter().map(|c| biquad_db(c, 2_000.0)).sum();
        assert!((got[0] - want).abs() < 0.3, "{order}-pole high cut at 2 kHz: {:+.2} dB, Butterworth {want:+.2}", got[0]);
    }
}

#[test]
fn mid_and_side_bands_touch_only_their_half() {
    let n = secs(0.6);
    let x = tone(n, 1_000.0, 0.3);
    let neg: Vec<f32> = x.iter().map(|v| -v).collect();
    let (a, w) = (secs(0.3), 8_192);
    for (stereo, name) in [(3.0, "M"), (4.0, "S")] {
        let set = band1(&[("type", 0.0), ("freq", 1_000.0), ("gain", 9.0), ("q", 1.0), ("stereo", stereo)]);
        // Mid only (L = R) and side only (L = −R).
        let (ml, mr) = render(&set, &x, &x);
        let (sl, sr) = render(&set, &x, &neg);
        let mid_gain = db(amplitude(&ml[a + LAT..a + LAT + w], 1_000.0) / amplitude(&x[a..a + w], 1_000.0));
        let side_gain = db(amplitude(&sl[a + LAT..a + LAT + w], 1_000.0) / amplitude(&x[a..a + w], 1_000.0));
        let (boosted, untouched, ul, ur) = if name == "M" { (mid_gain, side_gain, &sl, &sr) } else { (side_gain, mid_gain, &ml, &mr) };
        assert!((boosted - 9.0).abs() < 0.2, "{name} band: its half came out {boosted:+.2} dB");
        assert!(untouched.abs() < 0.01, "{name} band moved the other half {untouched:+.3} dB");
        // The untouched half is the input, delayed, to rounding.
        let other = if name == "M" { &neg } else { &x };
        for i in LAT..n {
            assert!((ul[i] - x[i - LAT]).abs() < 1e-6 && (ur[i] - other[i - LAT]).abs() < 1e-6, "{name}: sample {i} of the other half moved");
        }
        assert!((ml[a + LAT] - mr[a + LAT]).abs() < 1e-6 || name == "S", "a mid band kept L = R");
    }
}

#[test]
fn a_dynamic_band_ducks_a_loud_tone_by_its_range_and_leaves_a_quiet_one() {
    let set = band1(&[("type", 0.0), ("freq", 1_000.0), ("gain", 0.0), ("q", 1.0), ("range", -12.0), ("threshold", -30.0)]);
    let level = |amp: f64| {
        let x = tone(secs(1.0), 1_000.0, amp);
        let (out, _) = render(&set, &x, &x);
        let (a, w) = (secs(0.5), 16_384);
        db(amplitude(&out[a + LAT..a + LAT + w], 1_000.0) / amplitude(&x[a..a + w], 1_000.0))
    };
    let (loud, quiet) = (level(0.5), level(0.003));
    assert!((loud + 12.0).abs() < 1.0, "a loud tone (−6 dBFS) came out {loud:+.2} dB, not about −12");
    assert!(quiet.abs() < 0.2, "a quiet tone (−50 dBFS) came out {quiet:+.2} dB");
    // A tone outside the band passes a loud dynamic band untouched.
    let x = tone(secs(1.0), 8_000.0, 0.5);
    let (out, _) = render(&set, &x, &x);
    let (a, w) = (secs(0.5), 16_384);
    let off_band = db(amplitude(&out[a + LAT..a + LAT + w], 8_000.0) / amplitude(&x[a..a + w], 8_000.0));
    assert!(off_band.abs() < 0.5, "8 kHz through a 1 kHz dynamic band: {off_band:+.2} dB");
}

fn resonance(extra: &[(&str, f64)]) -> Vec<(String, f64)> {
    let mut v = nothing();
    v.push(("resonance".into(), 1.0));
    v.extend(extra.iter().map(|(n, x)| (n.to_string(), *x)));
    v
}

/// The change (dB) at `hz`, and broadband, of `set` on `x` (both channels).
fn through(set: &[(String, f64)], x: &[f32], hz: f64) -> (f64, f64) {
    let (out, _) = render(set, x, x);
    let (a, w) = (secs(0.6), 32_768);
    let (o, i) = (&out[a + LAT..a + LAT + w], &x[a..a + w]);
    (db(amplitude(o, hz) / amplitude(i, hz)), db(rms(o) / rms(i)))
}

#[test]
fn resonance_control_pulls_a_peak_out_of_pink_noise_and_leaves_the_noise() {
    let n = secs(1.5);
    let noise = pink(n, 7);
    let (_, broadband) = through(&resonance(&[]), &noise, 1_000.0);
    assert!(broadband.abs() < 1.0, "pink noise alone changed {broadband:+.2} dB broadband");
    let x: Vec<f32> = noise.iter().zip(tone(n, 3_000.0, 0.1)).map(|(a, b)| a + b).collect();
    let (peak, _) = through(&resonance(&[]), &x, 3_000.0);
    assert!(peak < -6.0, "a 3 kHz whistle over pink noise only moved {peak:+.2} dB");
    let (deeper, _) = through(&resonance(&[("depth", 1.0)]), &x, 3_000.0);
    assert!(deeper < peak - 3.0, "DEPTH 100% ({deeper:+.2} dB) is not deeper than 50% ({peak:+.2} dB)");
}

#[test]
fn focus_keeps_resonance_control_off_what_lies_outside() {
    let n = secs(1.5);
    let x: Vec<f32> = pink(n, 11).iter().zip(tone(n, 250.0, 0.1)).map(|(a, b)| a + b).collect();
    let (outside, _) = through(&resonance(&[("focus low", 400.0), ("focus high", 12_000.0)]), &x, 250.0);
    assert!(outside.abs() < 1.0, "a 250 Hz peak below a 400 Hz focus moved {outside:+.2} dB");
    let (inside, _) = through(&resonance(&[("focus low", 100.0), ("focus high", 12_000.0)]), &x, 250.0);
    assert!(inside < -6.0, "the same peak inside the focus only moved {inside:+.2} dB");
}

#[test]
fn delta_plus_processed_is_the_input() {
    let n = secs(1.0);
    let x: Vec<f32> = pink(n, 5).iter().zip(tone(n, 2_200.0, 0.1)).map(|(a, b)| a + b).collect();
    let y: Vec<f32> = pink(n, 9);
    let (pl, pr) = render(&resonance(&[("depth", 0.8)]), &x, &y);
    let (dl, dr) = render(&resonance(&[("depth", 0.8), ("delta", 1.0)]), &x, &y);
    let a = secs(0.2);
    for (p, d, input, ch) in [(&pl, &dl, &x, "L"), (&pr, &dr, &y, "R")] {
        let err: Vec<f32> = (a..n).map(|i| p[i] + d[i] - input[i - LAT]).collect();
        let e = db(rms(&err) / rms(&input[a - LAT..n - LAT]));
        assert!(e < -70.0, "{ch}: delta + processed misses the input by {e:.1} dB");
        let removed = db(rms(&d[a..]) / rms(&input[a - LAT..n - LAT]));
        assert!(removed > -40.0, "{ch}: delta is all but silent ({removed:.1} dB): the test proves nothing");
    }
}

/// The largest second difference in `x[from..to]`: a click is a spike.
fn roughness(x: &[f32], from: usize, to: usize) -> f32 {
    (from.max(2)..to).map(|i| (x[i] - 2.0 * x[i - 1] + x[i - 2]).abs()).fold(0.0, f32::max)
}

#[test]
fn switching_things_does_not_click() {
    let n = secs(1.2);
    let x = tone(n, 440.0, 0.5);
    let toggles: [(&str, f64, f64); 9] = [
        ("b2 on", 1.0, 0.0),
        ("b2 used", 1.0, 0.0),
        ("b3 used", 0.0, 1.0),
        ("b2 type", 0.0, 3.0),
        ("b2 stereo", 0.0, 3.0),
        ("b2 solo", 0.0, 1.0),
        ("resonance", 0.0, 1.0),
        ("delta", 0.0, 1.0),
        ("b1 slope", 1.0, 3.0),
    ];
    for (name, from, to) in toggles {
        let mut set = band1(&[("type", 4.0), ("freq", 60.0)]);
        set.extend([
            ("b2 used".to_string(), 1.0),
            ("b2 type".to_string(), 0.0),
            ("b2 freq".to_string(), 450.0),
            ("b2 gain".to_string(), 9.0),
            ("b2 q".to_string(), 0.7),
            ("b3 freq".to_string(), 500.0),
            ("b3 gain".to_string(), -9.0),
            ("resonance".to_string(), if name == "delta" { 1.0 } else { 0.0 }),
            (name.to_string(), from),
        ]);
        let at = 160; // blocks: well after the resonance warm-up
        let mut h = harness(&set);
        let (out, _) = run_with(&mut h, &x, &x, |b, h| {
            if b == at {
                h.set(name, to);
            }
        });
        let switch = at * BLOCK + LAT;
        // Steady before and after (a switch may rightly change the level).
        let steady = roughness(&out, switch - secs(0.2), switch - 10).max(roughness(&out, switch + secs(0.1), switch + secs(0.3)));
        let around = roughness(&out, switch - 10, switch + secs(0.1));
        assert!(around < 3.0 * steady.max(1e-4), "{name} {from} → {to}: a spike of {around:.4} against a steady {steady:.4}");
    }
}

#[test]
fn silence_is_silent() {
    // The opening curve (dynamic band, shelf on the side, resonance in).
    let mut h = PluginHarness::<Contour>::builder().sample_rate(FS).block_size(BLOCK).build();
    let z = vec![0.0f32; secs(1.0)];
    let (l, r) = run_with(&mut h, &z, &z, |_, _| {});
    assert!(l.iter().chain(&r).all(|v| *v == 0.0), "something came out of silence");
}
