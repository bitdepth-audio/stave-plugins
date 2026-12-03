//! The interpolator every voice reads samples through, chosen by
//! measurement (examples/interp_bench.rs, docs/sampler/design.md §5): a
//! 24-tap Kaiser-windowed sinc (β 9, band 0.92 of Nyquist), polyphase
//! (256 phases, linear between them), from a bank of 25 cutoffs. Played
//! faster than recorded (a step above 1) the kernel widens and its band
//! falls with the step, so nothing folds back: a step reads the first
//! table whose scale is at least the step.
//!
//! Measured on the mini (the bench's grid: ratios 0.25–4 and source rates
//! 44.1/48/96 kHz into 48 kHz, up to the cap of 4 overall): every alias
//! or image product at or below −91.9 dB re its tone in 20 Hz–18 kHz;
//! −0.09 dB at 16 kHz a semitone up; 22 ns a channel-sample at steps up
//! to 1, 46 at a semitone up, 98 at 3.7.

use std::sync::OnceLock;

/// Taps at unity.
pub const TAPS: usize = 24;
const BETA: f64 = 9.0;
const BAND: f64 = 0.92;
const PHASES: usize = 256;
/// Cutoffs in the bank: scale `4^(i / SCALES)`.
const SCALES: usize = 24;
/// The widest kernel's half width (scale 4), frames: how far a read
/// reaches on either side of its position.
pub const HALF: usize = 48;

struct Table {
    taps: usize,
    /// (PHASES + 1) × taps.
    k: Box<[f32]>,
}

fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..64 {
        term *= (x / (2.0 * k as f64)).powi(2);
        sum += term;
        if term < 1e-17 * sum {
            break;
        }
    }
    sum
}

fn kernel(x: f64) -> f64 {
    let half = TAPS as f64 / 2.0;
    if x.abs() >= half {
        return 0.0;
    }
    let s = if x == 0.0 { BAND } else { (core::f64::consts::PI * BAND * x).sin() / (core::f64::consts::PI * x) };
    s * bessel_i0(BETA * (1.0 - (x / half).powi(2)).sqrt()) / bessel_i0(BETA)
}

fn bank() -> &'static [Table] {
    static BANK: OnceLock<Vec<Table>> = OnceLock::new();
    BANK.get_or_init(|| {
        (0..=SCALES)
            .map(|i| {
                let scale = 4f64.powf(i as f64 / SCALES as f64);
                let taps = ((TAPS as f64 * scale / 2.0).ceil() as usize) * 2;
                let half = taps as f64 / 2.0;
                let mut k = vec![0.0f32; (PHASES + 1) * taps];
                for p in 0..=PHASES {
                    let frac = p as f64 / PHASES as f64;
                    for j in 0..taps {
                        let x = j as f64 - (half - 1.0) - frac;
                        k[p * taps + j] = (kernel(x / scale) / scale) as f32;
                    }
                }
                Table { taps, k: k.into_boxed_slice() }
            })
            .collect()
    })
}

/// Build the bank now (it is otherwise built on first read: call this
/// off the audio thread, e.g. when an instrument loads).
pub fn warm() {
    let _ = bank();
}

/// The table index for `step` source frames per output frame.
#[inline]
fn table_for(step: f64) -> usize {
    let need = step.abs();
    if need <= 1.0 {
        0
    } else {
        ((need.ln() / 4f64.ln()) * SCALES as f64).ceil().min(SCALES as f64) as usize
    }
}

/// The value at fractional frame `pos` of the signal `fetch` reads, read
/// at `step` source frames per output frame.
#[inline]
pub fn read(mut fetch: impl FnMut(isize) -> f32, pos: f64, step: f64) -> f32 {
    let t = &bank()[table_for(step)];
    let i = pos.floor();
    let ph = (pos - i) * PHASES as f64;
    let p = (ph as usize).min(PHASES - 1);
    let w = (ph - p as f64) as f32;
    let i = i as isize - t.taps as isize / 2 + 1;
    let (a, b) = (&t.k[p * t.taps..(p + 1) * t.taps], &t.k[(p + 1) * t.taps..(p + 2) * t.taps]);
    let mut acc = 0.0f32;
    for j in 0..t.taps {
        acc += (a[j] + w * (b[j] - a[j])) * fetch(i + j as isize);
    }
    acc
}

/// The frames a read at `pos` and `step` touches: the first, and how many.
#[inline]
pub fn span(pos: f64, step: f64) -> (isize, usize) {
    let t = &bank()[table_for(step)];
    (pos.floor() as isize - t.taps as isize / 2 + 1, t.taps)
}

/// [`read`] over channel `c` of interleaved `x` (`stride` channels),
/// when every tap lies inside it: one contiguous dot product, no bounds
/// checks per tap. `None` when the window reaches past either end.
#[inline]
pub fn read_strided(x: &[f32], stride: usize, c: usize, pos: f64, step: f64) -> Option<f32> {
    read_from(x, 0, stride, c, pos, step)
}

/// As [`read_strided`], with `x` holding frames from `base` on.
#[inline]
pub fn read_from(x: &[f32], base: isize, stride: usize, c: usize, pos: f64, step: f64) -> Option<f32> {
    let t = &bank()[table_for(step)];
    let i = pos.floor();
    let first = i as isize - t.taps as isize / 2 + 1 - base;
    if first < 0 {
        return None;
    }
    let first = first as usize;
    let window = x.get(first * stride..(first + t.taps) * stride)?;
    let ph = (pos - i) * PHASES as f64;
    let p = (ph as usize).min(PHASES - 1);
    let w = (ph - p as f64) as f32;
    let (a, b) = (&t.k[p * t.taps..(p + 1) * t.taps], &t.k[(p + 1) * t.taps..(p + 2) * t.taps]);
    let mut acc = 0.0f32;
    if stride == 1 {
        for ((&ka, &kb), &v) in a.iter().zip(b).zip(window) {
            acc += (ka + w * (kb - ka)) * v;
        }
    } else {
        for ((&ka, &kb), v) in a.iter().zip(b).zip(window.chunks_exact(stride)) {
            acc += (ka + w * (kb - ka)) * v[c];
        }
    }
    Some(acc)
}

/// [`read`] over a slice (silence outside it), for the bench and tests.
#[inline]
pub fn read_slice(x: &[f32], pos: f64, step: f64) -> f32 {
    read(|j| if j < 0 || j as usize >= x.len() { 0.0 } else { x[j as usize] }, pos, step)
}
