//! Lucid's OWN properties, measured through the whole plugin.
//! * RECOVER = TAME = BRIGHTEN = BOOST = 0: the input, bit for bit, at
//!   zero latency (whatever else is set). The latency is always 0.
//! * Pink noise (the balanced reference) moves little: broadband under
//!   1 dB, the curve inside ±2 dB.
//! * A quiet tone masked by loud noise bands either side is raised by
//!   RECOVER; a resonant region standing out of pink noise is lowered by
//!   TAME; BRIGHTEN tilts the highs up against the lows (and the reverse).
//! * The curve never leaves ±12 dB; what is absent (the empty highs over
//!   a lone note) is not lifted.
//! * Silence stays silent; a fade to a noise floor does not lift the floor.
//! * DELTA plus the processed sound is the input.
//! * Sweeping any control never clicks.
//! * LEVEL MATCH holds the K-weighted loudness within 1 dB of the input.

use std::f64::consts::PI;

use stave::dsp::primitives::spectral::{Complex, Fft};
use stave_lucid_vst3::bands::{centre, response, BANDS};
use stave_lucid_vst3::feed::{CURVE, GAINS, LEN};
use stave_lucid_vst3::Lucid;
use stave_test::PluginHarness;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;

fn harness(set: &[(&str, f64)]) -> PluginHarness<Lucid> {
    set.iter().fold(PluginHarness::<Lucid>::builder().sample_rate(FS).block_size(BLOCK), |b, (n, v)| b.set(n, *v)).build()
}

/// Run stereo input through; `between(block, harness)` may move params.
fn run_with(h: &mut PluginHarness<Lucid>, l: &[f32], r: &[f32], mut between: impl FnMut(usize, &mut PluginHarness<Lucid>)) -> (Vec<f32>, Vec<f32>) {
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

fn render(set: &[(&str, f64)], x: &[f32]) -> Vec<f32> {
    run_with(&mut harness(set), x, x, |_, _| {}).0
}

/// What the engine last published for the face.
fn feed(h: &PluginHarness<Lucid>) -> Vec<f32> {
    let mut v = vec![0.0f32; stave::telemetry::CAPTURE_LEN];
    h.telemetry().read_capture_channel(0, &mut v);
    v.truncate(LEN);
    v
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

fn add(a: &[f32], b: &[f32]) -> Vec<f32> {
    a.iter().zip(b).map(|(x, y)| x + y).collect()
}

struct Rng(u64);

impl Rng {
    fn white(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }
}

/// Pink noise (Kellet's filter on a xorshift), about 0.1 RMS.
fn pink(n: usize, seed: u64) -> Vec<f32> {
    let mut rng = Rng(seed | 1);
    let mut b = [0.0f64; 7];
    (0..n)
        .map(|_| {
            let w = rng.white();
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

fn white(n: usize, amp: f64, seed: u64) -> Vec<f32> {
    let mut rng = Rng(seed | 1);
    (0..n).map(|_| (amp * rng.white()) as f32).collect()
}

/// An RBJ biquad over `x`: "bell" (gain dB) or "band" (constant 0 dB peak).
fn biquad(x: &[f32], kind: &str, f0: f64, q: f64, gain: f64) -> Vec<f32> {
    let w0 = 2.0 * PI * f0 / f64::from(FS);
    let (cs, al) = (w0.cos(), w0.sin() / (2.0 * q));
    let a = 10f64.powf(gain / 40.0);
    let (b0, b1, b2, a0, a1, a2) = match kind {
        "bell" => (1.0 + al * a, -2.0 * cs, 1.0 - al * a, 1.0 + al / a, -2.0 * cs, 1.0 - al / a),
        _ => (al, 0.0, -al, 1.0 + al, -2.0 * cs, 1.0 - al),
    };
    filter(x, [b0 / a0, b1 / a0, b2 / a0], [a1 / a0, a2 / a0])
}

fn filter(x: &[f32], b: [f64; 3], a: [f64; 2]) -> Vec<f32> {
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    x.iter()
        .map(|v| {
            let v = f64::from(*v);
            let y = b[0] * v + b[1] * x1 + b[2] * x2 - a[0] * y1 - a[1] * y2;
            (x2, x1, y2, y1) = (x1, v, y1, y);
            y as f32
        })
        .collect()
}

/// BS.1770 K-weighting at 48 kHz.
fn k_weighted(x: &[f32]) -> Vec<f32> {
    let s = filter(x, [1.535_124_859_586_97, -2.691_696_189_406_38, 1.198_392_810_852_85], [-1.690_659_293_182_41, 0.732_480_774_215_85]);
    filter(&s, [1.0, -2.0, 1.0], [-1.990_047_454_833_98, 0.990_072_250_366_21])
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

/// The power spectrum of `x` (Welch, 8192-point Hann, half overlap).
fn spectrum(x: &[f32]) -> Vec<f64> {
    const N: usize = 8_192;
    let fft = Fft::<f32>::new(N);
    let mut acc = vec![0.0f64; N / 2 + 1];
    let mut bins = vec![Complex::default(); N / 2 + 1];
    let mut frame = vec![0.0f32; N];
    let mut start = 0;
    while start + N <= x.len() {
        for i in 0..N {
            frame[i] = x[start + i] * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos());
        }
        fft.forward_real(&frame, &mut bins);
        for (a, b) in acc.iter_mut().zip(&bins) {
            *a += f64::from(b.norm_sqr());
        }
        start += N / 2;
    }
    acc
}

/// The gain (dB) from `input` to `output` between `lo` and `hi` Hz.
fn band_gain(input: &[f32], output: &[f32], lo: f64, hi: f64) -> f64 {
    let (a, b) = (spectrum(input), spectrum(output));
    let bin = f64::from(FS) / 8_192.0;
    let range = (lo / bin).round() as usize..=(hi / bin).round() as usize;
    let (pi, po): (f64, f64) = range.map(|k| (a[k], b[k])).fold((0.0, 0.0), |s, v| (s.0 + v.0, s.1 + v.1));
    10.0 * (po / pi).log10()
}

/// The realized curve (dB) at each band centre, from the published gains.
fn realized(f: &[f32]) -> Vec<f64> {
    let gains: Vec<f32> = f[GAINS..GAINS + BANDS].to_vec();
    (0..BANDS).map(|k| response(&gains, centre(k), f64::from(FS))).collect()
}

// ------------------------------------------------- the properties

#[test]
fn nothing_asked_is_the_input_bit_exact_at_zero_latency() {
    let n = secs(1.5);
    let (l, r) = (add(&pink(n, 3), &tone(n, 1_234.0, 0.2)), tone(n, 333.0, 0.4));
    let set = [("recover", 0.0), ("tame", 0.0), ("bias", 0.7), ("speed", 30.0), ("low", 200.0), ("high", 5_000.0), ("mix", 0.6)];
    let mut h = harness(&set);
    assert_eq!(h.latency(), 0);
    let (ol, or) = run_with(&mut h, &l, &r, |_, _| {});
    for i in 0..n {
        assert!(ol[i].to_bits() == l[i].to_bits() && or[i].to_bits() == r[i].to_bits(), "sample {i}");
    }
}

#[test]
fn the_latency_is_zero_whatever_is_set() {
    let mut h = harness(&[]);
    assert_eq!(h.latency(), 0);
    for (name, v) in [("recover", 1.0), ("tame", 1.0), ("speed", 20.0), ("delta", 1.0), ("level match", 0.0)] {
        h.set(name, v);
        assert_eq!(h.latency(), 0, "{name}");
    }
}

#[test]
fn pink_noise_moves_little_at_the_defaults() {
    let n = secs(5.0);
    let x = pink(n, 7);
    let mut h = harness(&[]);
    let (out, _) = run_with(&mut h, &x, &x, |_, _| {});
    let a = secs(2.0);
    let broadband = db(rms(&out[a..]) / rms(&x[a..]));
    assert!(broadband.abs() < 1.0, "pink noise changed {broadband:+.2} dB broadband");
    let f = feed(&h);
    let worst = f[CURVE..CURVE + BANDS].iter().fold(0.0f32, |m, g| m.max(g.abs()));
    assert!(worst < 2.0, "the curve on pink noise reached {worst:.2} dB: {:?}", &f[CURVE..CURVE + BANDS]);
    let worst = realized(&f).iter().take(BANDS - 2).fold(0.0f64, |m, g| m.max(g.abs()));
    assert!(worst < 2.0, "the realized response on pink noise reached {worst:.2} dB");
    for (lo, hi) in [(60.0, 120.0), (400.0, 800.0), (2_000.0, 4_000.0), (8_000.0, 14_000.0)] {
        let g = band_gain(&x[a..], &out[a..], lo, hi);
        assert!(g.abs() < 2.0, "pink noise {lo}–{hi} Hz moved {g:+.2} dB");
    }
}

/// A mix (pink noise) with two loud noise bands standing out of it
/// (1 kHz and 2.2 kHz, ~20 dB over it) and a quiet tone just above the
/// lower one, under its upward masking.
fn masked_tone(n: usize) -> (Vec<f32>, f64) {
    let lo = biquad(&white(n, 1.0, 21), "band", 1_000.0, 5.0, 0.0);
    let hi = biquad(&white(n, 1.0, 22), "band", 2_200.0, 5.0, 0.0);
    let bed = pink(n, 23);
    let noise: Vec<f32> = lo.iter().zip(&hi).zip(&bed).map(|((a, b), c)| 3.0 * (a + b) + c).collect();
    let hz = 1_330.0;
    (add(&noise, &tone(n, hz, 0.03)), hz)
}

#[test]
fn recover_raises_a_tone_masked_by_loud_noise_around_it() {
    let n = secs(4.0);
    let (x, hz) = masked_tone(n);
    let a = secs(2.0);
    let gain = |set: &[(&str, f64)]| {
        let out = render(set, &x);
        db(amplitude(&out[a..], hz) / amplitude(&x[a..], hz))
    };
    let off = gain(&[("recover", 0.0), ("tame", 0.0), ("level match", 0.0)]);
    let on = gain(&[("recover", 1.0), ("tame", 0.0), ("level match", 0.0)]);
    assert!(off.abs() < 0.01, "with nothing asked the tone moved {off:+.2} dB");
    assert!(on > 3.0, "RECOVER raised the masked tone only {on:+.2} dB");
}

#[test]
fn tame_lowers_a_resonant_region_standing_out_of_pink_noise() {
    let n = secs(4.0);
    let x = biquad(&pink(n, 31), "bell", 2_500.0, 4.0, 12.0);
    let a = secs(2.0);
    let region = |set: &[(&str, f64)]| {
        let out = render(set, &x);
        (band_gain(&x[a..], &out[a..], 2_250.0, 2_780.0), band_gain(&x[a..], &out[a..], 300.0, 600.0))
    };
    let (peak, elsewhere) = region(&[("recover", 0.0), ("tame", 1.0), ("level match", 0.0)]);
    assert!(peak < -3.0, "TAME took only {peak:+.2} dB off a +12 dB resonance");
    assert!(peak < elsewhere - 3.0, "TAME lowered the resonance {peak:+.2} dB and 300–600 Hz {elsewhere:+.2} dB");
    let (defaults, _) = region(&[]);
    assert!(defaults < -1.5, "at the defaults the resonance moved {defaults:+.2} dB");
}

#[test]
fn brighten_tilts_the_highs_against_the_lows() {
    let n = secs(4.0);
    let x = pink(n, 41);
    let a = secs(2.0);
    for (brighten, sign) in [(1.0, 1.0), (-1.0, -1.0)] {
        let out = render(&[("brighten", brighten)], &x);
        let tilt = band_gain(&x[a..], &out[a..], 6_000.0, 12_000.0) - band_gain(&x[a..], &out[a..], 50.0, 150.0);
        assert!(sign * tilt > 3.0, "BRIGHTEN {brighten:+}: highs against lows {tilt:+.2} dB");
    }
    let out = render(&[("brighten", 0.4), ("recover", 0.0), ("tame", 0.0), ("level match", 0.0)], &x);
    let tilt = band_gain(&x[a..], &out[a..], 6_000.0, 12_000.0) - band_gain(&x[a..], &out[a..], 50.0, 150.0);
    assert!(tilt > 1.0, "BRIGHTEN alone (RECOVER and TAME at 0) tilted only {tilt:+.2} dB");
}

#[test]
fn the_curve_stays_within_the_limit() {
    let n = secs(4.0);
    // Sparse loud tones, deep holes, a noise bed: everything asks for a lot.
    let mut x = white(n, 0.0005, 51);
    for (hz, amp) in [(60.0, 0.4), (440.0, 0.3), (3_000.0, 0.25), (9_000.0, 0.1)] {
        x = add(&x, &tone(n, hz, amp));
    }
    let mut h = harness(&[("recover", 1.0), ("tame", 1.0), ("brighten", 1.0), ("speed", 20.0)]);
    let mut worst = (0.0f32, 0.0f64);
    let _ = run_with(&mut h, &x, &x, |b, h| {
        if b % 8 == 7 {
            let f = feed(h);
            let c = f[CURVE..CURVE + BANDS].iter().fold(0.0f32, |m, g| m.max(g.abs()));
            let r = realized(&f).iter().take(BANDS - 2).fold(0.0f64, |m, g| m.max(g.abs()));
            worst = (worst.0.max(c), worst.1.max(r));
        }
    });
    assert!(worst.0 <= 12.0, "the curve reached {:.2} dB", worst.0);
    assert!(worst.1 <= 12.75, "the realized response reached {:.2} dB", worst.1);
    assert!(worst.0 > 6.0, "the curve never moved far ({:.2} dB): the test proves nothing", worst.0);
}

#[test]
fn silence_is_silent() {
    let z = vec![0.0f32; secs(1.0)];
    for set in [vec![], vec![("recover", 1.0), ("tame", 1.0), ("brighten", 1.0), ("boost", 6.0)]] {
        let mut h = harness(&set);
        let (l, r) = run_with(&mut h, &z, &z, |_, _| {});
        assert!(l.iter().chain(&r).all(|v| *v == 0.0), "something came out of silence with {set:?}");
    }
}

#[test]
fn a_fade_to_silence_does_not_lift_the_noise_floor() {
    let n = secs(9.0);
    let floor = white(n, 1.7e-4, 61); // ~ −80 dBFS RMS
    let music = add(&pink(n, 62), &tone(n, 220.0, 0.1));
    let (fade_at, fade_len) = (secs(3.0), secs(2.0));
    let x: Vec<f32> = (0..n)
        .map(|i| {
            let g = if i < fade_at { 1.0 } else { (1.0 - (i - fade_at) as f32 / fade_len as f32).max(0.0) };
            g * g * music[i] + floor[i]
        })
        .collect();
    let tail = secs(6.5);
    for set in [vec![], vec![("recover", 1.0), ("tame", 0.0)]] {
        let out = render(&set, &x);
        let lift = db(rms(&out[tail..]) / rms(&x[tail..]));
        assert!(lift < 1.5, "with {set:?} the floor after the fade came out {lift:+.2} dB");
    }
}

#[test]
fn delta_plus_the_processed_sound_is_the_input() {
    let n = secs(3.0);
    let (x, _) = masked_tone(n);
    let y = pink(n, 71);
    let set = [("recover", 0.9), ("tame", 0.7), ("brighten", 0.3)];
    let (pl, pr) = run_with(&mut harness(&set), &x, &y, |_, _| {});
    let mut with_delta = set.to_vec();
    with_delta.push(("delta", 1.0));
    let (dl, dr) = run_with(&mut harness(&with_delta), &x, &y, |_, _| {});
    for (p, d, input, ch) in [(&pl, &dl, &x, "L"), (&pr, &dr, &y, "R")] {
        let err: Vec<f32> = (0..n).map(|i| p[i] + d[i] - input[i]).collect();
        let e = db(rms(&err) / rms(input));
        assert!(e < -100.0, "{ch}: delta + processed misses the input by {e:.1} dB");
        let a = secs(1.5);
        let changed = db(rms(&d[a..]) / rms(&input[a..]));
        assert!(changed > -40.0, "{ch}: delta is all but silent ({changed:.1} dB): the test proves nothing");
    }
}

/// The largest second difference in `x[from..to]`: a click is a spike.
fn roughness(x: &[f32], from: usize, to: usize) -> f32 {
    (from.max(2)..to).map(|i| (x[i] - 2.0 * x[i - 1] + x[i - 2]).abs()).fold(0.0, f32::max)
}

#[test]
fn sweeping_any_control_does_not_click() {
    let n = secs(4.0);
    let x = add(&tone(n, 330.0, 0.4), &pink(n, 81).iter().map(|v| v * 0.05).collect::<Vec<_>>());
    let sweeps: [(&str, f64, f64); 12] = [
        ("recover", 0.0, 1.0),
        ("tame", 0.0, 1.0),
        ("bias", -1.0, 1.0),
        ("brighten", -1.0, 1.0),
        ("boost", -12.0, 12.0),
        ("speed", 1_000.0, 20.0),
        ("low", 20.0, 2_000.0),
        ("high", 20_000.0, 500.0),
        ("mix", 1.0, 0.0),
        ("output", 0.0, -24.0),
        ("delta", 0.0, 1.0),
        ("level match", 1.0, 0.0),
    ];
    let (from, to) = (secs(2.0) / BLOCK, secs(3.0) / BLOCK);
    for (name, a, b) in sweeps {
        let mut h = harness(&[("recover", 0.6), ("tame", 0.6), ("speed", 60.0), (name, a)]);
        let (out, _) = run_with(&mut h, &x, &x, |blk, h| {
            if (from..=to).contains(&blk) {
                let t = (blk - from) as f64 / (to - from) as f64;
                h.set(name, a + (b - a) * t);
            }
        });
        // The level may rightly change; the waveform's bend relative to
        // its own level must not spike.
        let steady = roughness(&out, secs(1.5), secs(2.0)).max(roughness(&out, secs(3.2), secs(3.8)));
        let during = roughness(&out, secs(2.0), secs(3.1));
        assert!(during < 3.0 * steady.max(1e-4), "{name} {a} → {b}: a spike of {during:.4} against a steady {steady:.4}");
    }
}

#[test]
fn level_match_holds_the_loudness_of_the_input() {
    let n = secs(10.0);
    // A mix with a loud, wide upper-mid hump the EQ will take down.
    let x: Vec<f32> = biquad(&pink(n, 91), "bell", 3_000.0, 1.2, 12.0).iter().map(|v| v * 0.5).collect();
    let a = secs(5.0);
    let loudness = |y: &[f32]| db(rms(&k_weighted(y)[a..]));
    let set = [("recover", 0.0), ("tame", 1.0)];
    let matched = loudness(&render(&set, &x)) - loudness(&x);
    let mut off = set.to_vec();
    off.push(("level match", 0.0));
    let unmatched = loudness(&render(&off, &x)) - loudness(&x);
    assert!(matched.abs() < 1.0, "LEVEL MATCH left the loudness {matched:+.2} dB off (without it {unmatched:+.2} dB)");
    assert!(unmatched.abs() > matched.abs() + 0.5, "without LEVEL MATCH the loudness moved only {unmatched:+.2} dB: the test proves nothing");
}

#[test]
fn bias_leans_toward_taming_or_toward_recovering() {
    let n = secs(4.0);
    let (x, _) = masked_tone(n);
    let mean = |bias: f64| {
        let mut h = harness(&[("bias", bias), ("level match", 0.0)]);
        let _ = run_with(&mut h, &x, &x, |_, _| {});
        let f = feed(&h);
        f[CURVE..CURVE + BANDS].iter().map(|g| f64::from(*g)).sum::<f64>() / BANDS as f64
    };
    let (calm, lift) = (mean(1.0), mean(-1.0));
    assert!(calm < lift - 1.0, "BIAS +100 averaged {calm:+.2} dB, −100 {lift:+.2} dB");
}

#[test]
fn what_is_absent_is_not_lifted() {
    // A lone low note over a faint noise floor: the empty highs are not
    // "masked", they are not there; lifting them would lift hiss.
    let n = secs(4.0);
    let x = add(&tone(n, 220.0, 0.3), &white(n, 3e-5, 101));
    let mut h = harness(&[("recover", 1.0)]);
    let _ = run_with(&mut h, &x, &x, |_, _| {});
    let f = feed(&h);
    let top = (0..BANDS).filter(|&k| centre(k) > 2_000.0).map(|k| f[CURVE + k]).fold(f32::MIN, f32::max);
    assert!(top < 3.0, "RECOVER lifted the empty highs over a lone note by {top:+.2} dB");
}
