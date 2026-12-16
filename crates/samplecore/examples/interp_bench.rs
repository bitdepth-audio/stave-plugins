//! The resampler choice (docs/sampler/design.md §5): every candidate
//! interpolator played over a grid of playback ratios and source rates,
//! measured against what an ideal band-limited resampler would output.
//! Prints one row per candidate: the worst alias or image product
//! (dB relative to the tone, 20 Hz–18 kHz), droop at 10/16/20 kHz, the
//! worst residual on a real-ish signal against a 512-tap f64 reference,
//! and ns per voice-sample.
//!
//! ```sh
//! cargo run --release -p samplecore --example interp_bench
//! ```
//!
//! The shipped interpolator is the cheapest row that meets: alias ≤ −90
//! dB, droop ≤ 0.2 dB at 16 kHz, residual ≤ −80 dBFS.

use std::f64::consts::PI;
use std::time::Instant;

const OUT_RATE: f64 = 48_000.0;
const FFT: usize = 1 << 15;
const RATIOS: [f64; 9] = [0.25, 0.5, 0.749, 1.0, 1.0595, 1.5, 2.0, 2.9, 4.0];
const SOURCE_RATES: [f64; 3] = [44_100.0, 48_000.0, 96_000.0];

// ---------------------------------------------------------------- candidates

trait Interp {
    fn name(&self) -> String;
    /// The value of `x` at fractional index `pos`, read at `step` source
    /// frames per output frame.
    fn at(&self, x: &[f32], pos: f64, step: f64) -> f32;
}

fn tap(x: &[f32], j: isize) -> f32 {
    if j < 0 || j as usize >= x.len() {
        0.0
    } else {
        x[j as usize]
    }
}

/// The shipped interpolator, through its public entry.
struct Shipped;
impl Interp for Shipped {
    fn name(&self) -> String {
        "samplecore::interp (shipped: 24-tap bank)".into()
    }
    fn at(&self, x: &[f32], pos: f64, step: f64) -> f32 {
        samplecore::interp::read_slice(x, pos, step)
    }
}

struct CatmullRom;
impl Interp for CatmullRom {
    fn name(&self) -> String {
        "Catmull-Rom (4-point cubic)".into()
    }
    fn at(&self, x: &[f32], pos: f64, _: f64) -> f32 {
        let i = pos.floor();
        let t = (pos - i) as f32;
        let i = i as isize;
        let (xm, x0, x1, x2) = (tap(x, i - 1), tap(x, i), tap(x, i + 1), tap(x, i + 2));
        let c1 = 0.5 * (x1 - xm);
        let c2 = xm - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
        let c3 = 0.5 * (x2 - xm) + 1.5 * (x0 - x1);
        ((c3 * t + c2) * t + c1) * t + x0
    }
}

/// Lagrange interpolation over `points` neighbours (points − 1 order).
struct Lagrange {
    points: isize,
}
impl Interp for Lagrange {
    fn name(&self) -> String {
        format!("{}-point Lagrange", self.points)
    }
    fn at(&self, x: &[f32], pos: f64, _: f64) -> f32 {
        let i = pos.floor();
        let t = pos - i;
        let i = i as isize;
        let first = -(self.points / 2 - 1);
        let mut acc = 0.0f64;
        for k in first..first + self.points {
            let mut w = 1.0f64;
            for m in first..first + self.points {
                if m != k {
                    w *= (t - m as f64) / (k - m) as f64;
                }
            }
            acc += w * f64::from(tap(x, i + k));
        }
        acc as f32
    }
}

fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    for k in 1..64 {
        term *= (x / (2.0 * k as f64)).powi(2);
        sum += term;
        if term < 1e-17 * sum {
            break;
        }
    }
    sum
}

/// A polyphase Kaiser-windowed sinc: `taps` taps, `PHASES` phases,
/// linear between phases; cutoff `0.5 · bw` of the source rate, scaled
/// down by the step when `scaled` (the kernel widens to keep the band).
struct Sinc {
    taps: usize,
    beta: f64,
    scaled: bool,
    /// (PHASES + 1) × taps, at the unscaled cutoff.
    table: Vec<f32>,
    /// The kernel over |x| in [0, taps/2], `DENSE` points per unit (the
    /// scaled path reads it at any stretch).
    dense: Vec<f32>,
}

const DENSE: usize = 512;

const PHASES: usize = 256;

impl Sinc {
    fn new(taps: usize, beta: f64, bw: f64, scaled: bool) -> Self {
        let mut table = vec![0.0f32; (PHASES + 1) * taps];
        let half = taps as f64 / 2.0;
        for p in 0..=PHASES {
            let frac = p as f64 / PHASES as f64;
            for k in 0..taps {
                let x = k as f64 - (half - 1.0) - frac;
                table[p * taps + k] = kernel(x, half, bw, beta) as f32;
            }
        }
        let dense = (0..=(half as usize) * DENSE + 1).map(|i| kernel(i as f64 / DENSE as f64, half, bw, beta) as f32).collect();
        Self { taps, beta, scaled, table, dense }
    }
}

fn kernel(x: f64, half: f64, bw: f64, beta: f64) -> f64 {
    if x.abs() >= half {
        return 0.0;
    }
    let s = if x == 0.0 { bw } else { (PI * bw * x).sin() / (PI * x) };
    s * bessel_i0(beta * (1.0 - (x / half).powi(2)).sqrt()) / bessel_i0(beta)
}

impl Interp for Sinc {
    fn name(&self) -> String {
        format!("Kaiser sinc {} taps (β {}){}", self.taps, self.beta, if self.scaled { ", cutoff scaled by step" } else { "" })
    }
    fn at(&self, x: &[f32], pos: f64, step: f64) -> f32 {
        let i = pos.floor();
        let frac = pos - i;
        let i = i as isize;
        let half = self.taps as isize / 2;
        if self.scaled && step > 1.0 {
            // Wider and lower: taps × step taps, read from the dense kernel.
            let scale = (1.0 / step) as f32;
            let span = (self.taps as f64 / 2.0 * step).ceil() as isize;
            let limit = (self.dense.len() - 2) as f32;
            let mut acc = 0.0f32;
            for j in -span + 1..=span {
                let d = ((j as f64 - frac) as f32 * scale).abs() * DENSE as f32;
                if d >= limit {
                    continue;
                }
                let k = d as usize;
                let w = d - k as f32;
                let c = self.dense[k] + w * (self.dense[k + 1] - self.dense[k]);
                acc += c * tap(x, i + j);
            }
            return acc * scale;
        }
        let ph = frac * PHASES as f64;
        let p = ph.floor() as usize;
        let w = (ph - p as f64) as f32;
        let (a, b) = (&self.table[p * self.taps..(p + 1) * self.taps], &self.table[(p + 1) * self.taps..(p + 2) * self.taps]);
        let mut acc = 0.0f32;
        for k in 0..self.taps {
            let c = a[k] + w * (b[k] - a[k]);
            acc += c * tap(x, i - half + 1 + k as isize);
        }
        acc
    }
}

/// A bank of polyphase Kaiser sincs, one per cutoff: 1 at unity and
/// below, then `SCALES` geometric steps up to the ratio cap of 4, each
/// widened to keep its band (taps × scale). A ratio picks the first
/// table whose scale is at least the ratio, so nothing aliases.
struct SincBank {
    taps: usize,
    beta: f64,
    /// Steps up to `reach × scale` read a table of that scale: its band,
    /// moved by the step, still folds nothing below 18 kHz (1 = strict).
    reach: f64,
    tables: Vec<(f64, usize, Vec<f32>)>,
}

const SCALES: usize = 24;

impl SincBank {
    fn new(taps: usize, beta: f64, bw: f64, reach: f64) -> Self {
        let tables = (0..=SCALES)
            .map(|i| {
                let scale = 4f64.powf(i as f64 / SCALES as f64);
                let n = ((taps as f64 * scale / 2.0).ceil() as usize) * 2;
                let half = n as f64 / 2.0;
                let mut t = vec![0.0f32; (PHASES + 1) * n];
                for p in 0..=PHASES {
                    let frac = p as f64 / PHASES as f64;
                    for k in 0..n {
                        let x = k as f64 - (half - 1.0) - frac;
                        t[p * n + k] = (kernel(x / scale, taps as f64 / 2.0, bw, beta) / scale) as f32;
                    }
                }
                (scale, n, t)
            })
            .collect();
        Self { taps, beta, reach, tables }
    }
}

impl Interp for SincBank {
    fn name(&self) -> String {
        format!("Kaiser sinc {} taps (β {}), bank of {} cutoffs, reach {}", self.taps, self.beta, SCALES + 1, self.reach)
    }
    fn at(&self, x: &[f32], pos: f64, step: f64) -> f32 {
        let need = step / self.reach;
        let idx = if need <= 1.0 { 0 } else { ((need.ln() / 4f64.ln()) * SCALES as f64).ceil().min(SCALES as f64) as usize };
        let (_, n, ref t) = self.tables[idx];
        let i = pos.floor();
        let frac = pos - i;
        let i = i as isize;
        let half = n as isize / 2;
        let ph = frac * PHASES as f64;
        let p = ph.floor() as usize;
        let w = (ph - p as f64) as f32;
        let (a, b) = (&t[p * n..(p + 1) * n], &t[(p + 1) * n..(p + 2) * n]);
        let mut acc = 0.0f32;
        for k in 0..n {
            acc += (a[k] + w * (b[k] - a[k])) * tap(x, i - half + 1 + k as isize);
        }
        acc
    }
}

/// The reference kernel (512 taps, bandwidth 0.97, β 12), tabulated at
/// 8192 points per unit and read linearly (error below 1e-9).
fn reference_kernel(d: f64) -> f64 {
    const RES: f64 = 8_192.0;
    static TABLE: std::sync::OnceLock<Vec<f64>> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| (0..=256 * 8_192 + 1).map(|i| kernel(i as f64 / RES, 256.0, 0.97, 12.0)).collect());
    let a = d.abs() * RES;
    let k = a as usize;
    if k + 1 >= t.len() {
        return 0.0;
    }
    t[k] + (a - k as f64) * (t[k + 1] - t[k])
}

/// The reference: a 512-tap Kaiser sinc in f64, cutoff scaled by step.
fn reference(x: &[f32], pos: f64, step: f64) -> f64 {
    let scale = 1.0 / step.max(1.0);
    let half = 256.0;
    let span = (half * step.max(1.0)).ceil() as isize;
    let i = pos.floor() as isize;
    let frac = pos - pos.floor();
    let mut acc = 0.0;
    for j in -span + 1..=span {
        let d = (j as f64 - frac) * scale;
        acc += f64::from(tap(x, i + j)) * reference_kernel(d) * scale;
    }
    acc
}

// ---------------------------------------------------------------- measuring

fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * PI / len as f64;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (ang * k as f64).sin_cos();
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}

/// Power spectrum (Blackman-Harris 4-term), dB re a full-scale sine.
fn spectrum(x: &[f64]) -> Vec<f64> {
    let n = x.len();
    let w: Vec<f64> = (0..n)
        .map(|i| {
            let t = 2.0 * PI * i as f64 / n as f64;
            0.35875 - 0.48829 * t.cos() + 0.14128 * (2.0 * t).cos() - 0.01168 * (3.0 * t).cos()
        })
        .collect();
    let gain: f64 = w.iter().sum::<f64>() / 2.0;
    let mut re: Vec<f64> = x.iter().zip(&w).map(|(a, b)| a * b).collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    (0..n / 2).map(|k| 20.0 * ((re[k].hypot(im[k]) / gain).max(1e-12)).log10()).collect()
}

/// One source tone at `f_src` Hz (source rate `src_rate`), played at
/// `ratio` into 48 kHz. Returns (worst product in 20 Hz–18 kHz, dB re the
/// tone, or re the source level when the transposed tone lies past the
/// output's Nyquist and should vanish entirely; the tone's level, dB re
/// ideal, when it should sound).
fn tone(interp: &dyn Interp, src_rate: f64, ratio: f64, f_src: f64) -> (f64, Option<f64>) {
    let step = ratio * src_rate / OUT_RATE;
    // Centre the output tone on an FFT bin (no scalloping in the level).
    let bin_hz = OUT_RATE / FFT as f64;
    let f_out = ((f_src * ratio) / bin_hz).round() * bin_hz;
    let f_src = f_out / ratio;
    let len = (FFT as f64 * step) as usize + 64;
    let x: Vec<f32> = (0..len).map(|n| (2.0 * PI * f_src * n as f64 / src_rate).sin() as f32 * 0.5).collect();
    let y: Vec<f64> = (0..FFT).map(|n| f64::from(interp.at(&x, 32.0 + n as f64 * step, step))).collect();
    let s = spectrum(&y);
    let bin = |hz: f64| (hz / bin_hz).round() as usize;
    let (lo, hi) = (bin(20.0), bin(18_000.0));
    let sounds = f_out < 0.5 * OUT_RATE;
    let tone_bin = bin(f_out);
    let tone_db = if sounds { s[tone_bin] } else { f64::NAN };
    let worst = (lo..=hi).filter(|&k| !sounds || k.abs_diff(tone_bin) > 8).map(|k| s[k]).fold(-300.0, f64::max);
    let source_db = 20.0 * 0.5f64.log10();
    if sounds {
        (worst - tone_db, Some(tone_db - source_db))
    } else {
        (worst - source_db, None)
    }
}

/// Residual vs the 512-tap reference over a decaying noise burst (a
/// drum, a pluck), band-limited at the source to 0.8 of its Nyquist, so
/// that where each candidate's band ends (a design choice) does not count
/// and what remains is the candidate's own error: aliasing, imaging,
/// interpolation.
fn residual(interp: &dyn Interp, step: f64) -> f64 {
    let len = 8_192 + 2_048;
    let mut seed = 0x1234_5678u32;
    let raw: Vec<f32> = (0..len)
        .map(|n| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * (-(n as f32) / 3_000.0).exp()
        })
        .collect();
    // Band-limit: the reference at step 1/0.9 then back (a 0.9-Nyquist lowpass).
    let x: Vec<f32> = (0..len).map(|n| reference_bw(&raw, n as f64, 0.8) as f32).collect();
    // The error's power in 20 Hz–18 kHz of the output (what is heard);
    // past 18 kHz the candidates and the reference differ by design
    // (where each band ends), not by artefact.
    let n = 4_096;
    let e: Vec<f64> = (0..n)
        .map(|k| {
            let pos = 600.0 + k as f64 * step.min(((len - 1_200) as f64) / n as f64);
            f64::from(interp.at(&x, pos, step)) - reference(&x, pos, step)
        })
        .collect();
    let s = spectrum(&e);
    let bin = |hz: f64| (hz / OUT_RATE * n as f64).round() as usize;
    let power: f64 = s[bin(20.0)..=bin(18_000.0)].iter().map(|db| 10f64.powf(db / 10.0)).sum();
    10.0 * power.max(1e-30).log10()
}

/// `x` lowpassed at `bw` of Nyquist (the reference kernel, stretched).
fn reference_bw(x: &[f32], pos: f64, bw: f64) -> f64 {
    let scale = bw / 0.97;
    let span = (256.0 / scale).ceil() as isize;
    let i = pos as isize;
    let mut acc = 0.0;
    for j in -span..=span {
        acc += f64::from(tap(x, i + j)) * reference_kernel(j as f64 * scale) * scale;
    }
    acc
}

fn cost(interp: &dyn Interp, step: f64) -> f64 {
    let x: Vec<f32> = (0..200_000).map(|n| ((n as f32) * 0.01).sin()).collect();
    let frames = (150_000.0 / step) as usize;
    let mut best = f64::MAX;
    for _ in 0..5 {
        let t = Instant::now();
        let mut sink = 0.0f32;
        for n in 0..frames {
            sink += interp.at(&x, 64.0 + n as f64 * step, step);
        }
        std::hint::black_box(sink);
        best = best.min(t.elapsed().as_nanos() as f64 / frames as f64);
    }
    best
}

fn main() {
    let candidates: Vec<Box<dyn Interp>> = vec![
        Box::new(CatmullRom),
        Box::new(Lagrange { points: 4 }),
        Box::new(Lagrange { points: 6 }),
        Box::new(Sinc::new(16, 8.0, 0.90, false)),
        Box::new(Sinc::new(24, 9.0, 0.92, false)),
        Box::new(Sinc::new(32, 10.0, 0.94, false)),
        Box::new(Sinc::new(16, 8.0, 0.90, true)),
        Box::new(Sinc::new(24, 9.0, 0.92, true)),
        Box::new(Sinc::new(32, 10.0, 0.94, true)),
        Box::new(SincBank::new(24, 9.0, 0.92, 1.0)),
        Box::new(SincBank::new(32, 10.0, 0.94, 1.0)),
        Box::new(SincBank::new(24, 9.0, 0.92, 1.25)),
        Box::new(Shipped),
    ];
    let tones = [100.0, 1_000.0, 5_000.0, 10_000.0, 15_000.0, 20_000.0];
    println!("| interpolator | worst alias/image, dB | droop @10k | @16k | @20k (source, a semitone up) | in-band residual vs 512-tap ref, dB | ns/sample at 1.06 | at 3.7 |");
    println!("|---|---|---|---|---|---|---|---|");
    for c in &candidates {
        let mut worst = f64::MIN;
        for &sr in &SOURCE_RATES {
            for &r in &RATIOS {
                // Past the design's cap (a ratio of 4 overall) is not played.
                if r * sr / OUT_RATE > 4.0 {
                    continue;
                }
                for &f in tones.iter().filter(|&&f| f < 0.45 * sr) {
                    worst = worst.max(tone(c.as_ref(), sr, r, f).0);
                }
            }
        }
        let mut droop = [0.0f64; 3];
        for (d, at) in droop.iter_mut().zip([10_000.0, 16_000.0, 20_000.0]) {
            // A source tone at `at`, a semitone up (the commonest stretch).
            if let (_, Some(level)) = tone(c.as_ref(), 48_000.0, 1.0595, at) {
                *d = d.min(level);
            }
        }
        let res = RATIOS.iter().map(|&r| residual(c.as_ref(), r)).fold(f64::MIN, f64::max);
        println!(
            "| {} | {:.1} | {:.2} | {:.2} | {:.2} | {:.1} | {:.1} | {:.1} |",
            c.name(),
            worst,
            droop[0],
            droop[1],
            droop[2],
            res,
            cost(c.as_ref(), 1.0595),
            cost(c.as_ref(), 3.7)
        );
    }
}
