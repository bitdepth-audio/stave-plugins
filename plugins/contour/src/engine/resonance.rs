//! `Resonance` — resonance control: an STFT suppressor after the EQ,
//! and the plugin's whole latency.
//!
//! Frames of [`N`] samples every [`HOP`], sqrt-Hann in and out (their
//! product, a Hann, overlap-adds flat at a quarter hop), both channels
//! packed into one complex FFT (left real, right imaginary). Each bin:
//!
//! 1. its power (both channels), smoothed over ~[`DETECT_S`] and across
//!    neighbouring bins so noise does not read as peaks;
//! 2. its level against a BASELINE: the mean level (dB) over a window a
//!    fixed fraction of an octave wide around it (SHARPNESS narrows the
//!    window, so only narrower peaks stand out), computed twice — the
//!    second time with the first pass's peaks clipped out, so a big
//!    resonance does not raise its own baseline;
//! 3. the excess over the baseline beyond SELECTIVITY (0–12 dB), times a
//!    slope and capped by DEPTH, faded out softly beyond FOCUS;
//! 4. the reduction smoothed across bins, then per bin with ATTACK and
//!    RELEASE; MIX and DELTA make the bin's gain.
//!
//! The dry path is the input ring itself read [`LATENCY`] back, so the
//! latency is the same in or out, and out (after a fade) the output is
//! the input delayed, bit for bit. The suppressor runs only while it is
//! in or fading; it warms for a frame before it fades in.

use stave::dsp::primitives::spectral::{Complex, Fft};

use super::analyzer::log_bins;
use crate::feed::POINTS;

/// Frame length and hop.
pub const N: usize = 2048;
pub const HOP: usize = 512;
const HALF: usize = N / 2;
const MASK: usize = N - 1;
/// The suppressor's (and the plugin's) latency.
pub const LATENCY: u32 = (N - 1) as u32;
/// The detector's smoothing.
const DETECT_S: f32 = 0.03;
/// Bins quieter than this (dBFS of a sine) are left alone.
const FLOOR_DB: f32 = -90.0;
/// FOCUS fades out over a third of an octave past each edge.
const EDGE_PER_OCTAVE: f32 = 3.0;
/// The baseline window's least half-width (bins): wider than a sine's
/// main lobe through the sine window, so a low peak cannot be its own
/// neighbourhood.
const MIN_HALF: usize = 4;
/// Fades in and out.
const FADE_S: f32 = 0.012;

/// What the knobs say this block.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) struct Settings {
    pub on: bool,
    pub depth: f32,
    pub sharpness: f32,
    pub selectivity: f32,
    pub mix: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub low: f32,
    pub high: f32,
    pub delta: bool,
}

pub(super) struct Resonance {
    fft: Fft<f32>,
    window: Vec<f32>,
    ring: [Vec<f32>; 2],
    acc: [Vec<f32>; 2],
    frame: Vec<Complex<f32>>,
    /// Per bin: smoothed power, level (dB), its prefix sums, the raw and
    /// the smoothed reduction (dB).
    power: Vec<f32>,
    level: Vec<f32>,
    sums: Vec<f64>,
    raw: Vec<f32>,
    reduction: Vec<f32>,
    /// The reduction drawn: the deepest bin in each display point.
    shown: [f32; POINTS],
    bins: [(u16, u16); POINTS],
    write: usize,
    read: usize,
    hop: usize,
    settings: Settings,
    /// Computing frames, samples since it started, and how far in.
    running: bool,
    warm: usize,
    amount: f32,
    fade: f32,
    detect: f32,
    sr: f32,
}

impl Resonance {
    pub(super) fn new(settings: Settings) -> Resonance {
        let window = (0..N).map(|i| (0.5 - 0.5 * (core::f32::consts::TAU * i as f32 / N as f32).cos()).sqrt()).collect();
        Resonance {
            fft: Fft::new(N),
            window,
            ring: [vec![0.0; N], vec![0.0; N]],
            acc: [vec![0.0; N], vec![0.0; N]],
            frame: vec![Complex::default(); N],
            power: vec![0.0; HALF + 1],
            level: vec![0.0; HALF + 1],
            sums: vec![0.0; HALF + 2],
            raw: vec![0.0; HALF + 1],
            reduction: vec![0.0; HALF + 1],
            shown: [0.0; POINTS],
            bins: [(1, 1); POINTS],
            write: 0,
            read: 0,
            hop: 0,
            settings,
            running: false,
            warm: 0,
            amount: 0.0,
            fade: 1.0 / (FADE_S * 48_000.0),
            detect: 0.3,
            sr: 48_000.0,
        }
    }

    pub(super) fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.fade = 1.0 / (FADE_S * sr);
        self.detect = 1.0 - (-(HOP as f32) / (DETECT_S * sr)).exp();
        self.bins = log_bins(N, sr);
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        for ch in 0..2 {
            self.ring[ch].fill(0.0);
            self.acc[ch].fill(0.0);
        }
        self.power.fill(0.0);
        self.reduction.fill(0.0);
        self.shown = [0.0; POINTS];
        self.write = 0;
        self.read = 0;
        self.hop = 0;
        self.running = false;
        self.warm = 0;
        self.amount = 0.0;
    }

    pub(super) fn set(&mut self, s: Settings) {
        self.settings = s;
    }

    /// The reduction drawn, per display point (dB, positive = cut).
    pub(super) fn shown(&self) -> &[f32; POINTS] {
        &self.shown
    }

    /// One frame: the EQ'd signal in, the plugin's output (LATENCY late) out.
    #[inline]
    pub(super) fn tick(&mut self, l: f32, r: f32) -> (f32, f32) {
        self.ring[0][self.write] = l;
        self.ring[1][self.write] = r;
        let oldest = (self.write + 1) & MASK;
        let dry = (self.ring[0][oldest], self.ring[1][oldest]);
        let on = self.settings.on;
        if on && !self.running {
            self.running = true;
            self.warm = 0;
            self.power.fill(0.0);
            self.reduction.fill(0.0);
        }
        self.hop += 1;
        if self.hop == HOP {
            self.hop = 0;
            if self.running {
                self.frame();
            }
        }
        let wet = (self.acc[0][self.read], self.acc[1][self.read]);
        self.acc[0][self.read] = 0.0;
        self.acc[1][self.read] = 0.0;
        self.read = (self.read + 1) & MASK;
        self.write = (self.write + 1) & MASK;
        if self.running {
            self.warm = (self.warm + 1).min(N);
            let ready = on && self.warm >= N;
            self.amount = if ready { (self.amount + self.fade).min(1.0) } else { (self.amount - self.fade).max(0.0) };
            if self.amount == 0.0 && !on {
                self.running = false;
                self.shown = [0.0; POINTS];
            }
        }
        if self.amount == 0.0 {
            dry
        } else if self.amount == 1.0 {
            wet
        } else {
            (dry.0 + self.amount * (wet.0 - dry.0), dry.1 + self.amount * (wet.1 - dry.1))
        }
    }

    /// One STFT frame over the last N samples.
    fn frame(&mut self) {
        let start = (self.write + 1) & MASK;
        for i in 0..N {
            let j = (start + i) & MASK;
            let w = self.window[i];
            self.frame[i] = Complex::new(self.ring[0][j] * w, self.ring[1][j] * w);
        }
        self.fft.forward(&mut self.frame);
        self.gains();
        self.fft.inverse(&mut self.frame);
        // sqrt-Hann² (a Hann) sums to 2 at a quarter hop; the inverse is ×N.
        let scale = 0.5 / N as f32;
        for i in 0..N {
            let j = (self.read + i) & MASK;
            let w = self.window[i] * scale;
            self.acc[0][j] += self.frame[i].re * w;
            self.acc[1][j] += self.frame[i].im * w;
        }
    }

    /// Measure the frame's bins and apply their gains.
    fn gains(&mut self) {
        let s = self.settings;
        // A sine of amplitude a peaks its bin at a·N/π through a sine window.
        let norm = (core::f32::consts::PI / N as f32).powi(2);
        for k in 1..HALF {
            let (a, b) = (self.frame[k], self.frame[N - k]);
            let p = 0.25 * (a.norm_sqr() + b.norm_sqr()) * norm;
            self.power[k] += (p - self.power[k]) * self.detect;
        }
        self.power[0] = self.power[1];
        self.power[HALF] = self.power[HALF - 1];
        for k in 1..HALF {
            let p = 0.25 * self.power[k - 1] + 0.5 * self.power[k] + 0.25 * self.power[k + 1];
            self.level[k] = 10.0 * p.max(1e-20).log10();
        }
        self.level[0] = self.level[1];
        self.level[HALF] = self.level[HALF - 1];

        let octaves = 1.6 - 1.45 * s.sharpness;
        let spread = (octaves / 2.0).exp2() - 1.0;
        let threshold = 12.0 * s.selectivity;
        let slope = 0.4 + 1.6 * s.depth;
        let cap = 30.0 * s.depth;
        let (lo, hi) = (s.low.log2(), s.high.log2());
        let bin_hz = self.sr / N as f32;
        // Two passes: the baseline, then again with its peaks clipped.
        for pass in 0..2 {
            self.sums[0] = 0.0;
            for k in 0..=HALF {
                let v = if pass == 0 { self.level[k] } else { self.level[k].min(self.raw[k] + threshold) };
                self.sums[k + 1] = self.sums[k] + f64::from(v);
            }
            for k in 1..HALF {
                let half = ((k as f32 * spread).round() as usize).max(MIN_HALF);
                let (a, b) = (k.saturating_sub(half), (k + half).min(HALF));
                let base = ((self.sums[b + 1] - self.sums[a]) / (b - a + 1) as f64) as f32;
                // Pass 0 leaves the baseline in `raw` for pass 1's clip.
                self.raw[k] = base;
            }
        }
        for k in 1..HALF {
            let excess = self.level[k] - self.raw[k] - threshold;
            let mut r = if excess > 0.0 && self.level[k] > FLOOR_DB { (excess * slope).min(cap) } else { 0.0 };
            if r > 0.0 {
                let f = (k as f32 * bin_hz).log2();
                r *= (1.0 + (f - lo) * EDGE_PER_OCTAVE).clamp(0.0, 1.0) * (1.0 - (f - hi) * EDGE_PER_OCTAVE).clamp(0.0, 1.0);
            }
            self.raw[k] = r;
        }
        self.raw[0] = 0.0;
        self.raw[HALF] = 0.0;
        let per_hop = |ms: f32| 1.0 - (-(HOP as f32) / (ms.max(0.1) * 0.001 * self.sr)).exp();
        let (attack, release) = (per_hop(s.attack_ms), per_hop(s.release_ms));
        let mut prev = 0.0;
        for k in 1..HALF {
            let target = 0.25 * prev + 0.5 * self.raw[k] + 0.25 * self.raw[k + 1];
            prev = self.raw[k];
            let r = &mut self.reduction[k];
            *r += (target - *r) * if target > *r { attack } else { release };
            let g = 1.0 - s.mix * (1.0 - db_to_gain(-*r));
            let g = if s.delta { 1.0 - g } else { g };
            self.frame[k] = self.frame[k].scale(g);
            self.frame[N - k] = self.frame[N - k].scale(g);
        }
        if s.delta {
            self.frame[0] = Complex::default();
            self.frame[HALF] = Complex::default();
        }
        for (p, &(a, b)) in self.bins.iter().enumerate() {
            self.shown[p] = self.reduction[a as usize..=b as usize].iter().fold(0.0f32, |m, v| m.max(*v));
        }
    }
}

#[inline]
fn db_to_gain(db: f32) -> f32 {
    (db * (core::f32::consts::LN_10 / 20.0)).exp()
}
