//! `Analysis` — what the ear model hears: a short-time spectrum of the
//! mid signal, gathered into the forty bands' powers.
//!
//! Every hop (a quarter frame) the last frame is Hann-windowed and
//! transformed (a real FFT); each bin's power goes to the band whose
//! ERB interval holds it. The frame is ~85 ms at any rate (4096 points
//! at 44.1/48 kHz, 8192 at 88.2/96, 16384 above), so the lowest band
//! still has several bins. Band powers are followed with a one-pole
//! over SPEED (at least [`TAU_S`], and longer below 300 Hz, where a band
//! holds few bins and a short look is noisy): the ear judges the
//! spectrum of that stretch of music, so a kick's gaps do not read as
//! holes to fill. The same transform feeds the face's spectrum.

use stave::dsp::primitives::spectral::{Complex, Fft};

use crate::bands::{edge, BANDS};
use crate::feed::{point_hz, POINTS};

/// The band powers' shortest follow time (s), at and above 300 Hz.
const TAU_S: f64 = 0.04;
const MAX_N: usize = 16_384;
const FLOOR_DB: f32 = -140.0;

/// The frame length for a sample rate.
fn frame_len(sr: f32) -> usize {
    if sr <= 50_000.0 {
        4_096
    } else if sr <= 100_000.0 {
        8_192
    } else {
        16_384
    }
}

pub(super) struct Analysis {
    ffts: [Fft<f32>; 3],
    which: usize,
    n: usize,
    window: Vec<f32>,
    ring: Vec<f32>,
    frame: Vec<f32>,
    bins: Vec<Complex<f32>>,
    /// Each band's bin range (inclusive).
    range: [(usize, usize); BANDS],
    /// Each display point's bin range.
    shown: [(usize, usize); POINTS],
    follow: [f64; BANDS],
    /// The follow time the coefficients are set for (s).
    tau: f64,
    power: [f64; BANDS],
    /// This frame's band powers, unfollowed.
    instant: [f64; BANDS],
    spectrum: [f32; POINTS],
    head: usize,
    count: usize,
    primed: bool,
    sr: f32,
}

impl Analysis {
    pub(super) fn new() -> Analysis {
        Analysis {
            ffts: [Fft::new(4_096), Fft::new(8_192), Fft::new(16_384)],
            which: 0,
            n: 4_096,
            window: vec![0.0; MAX_N],
            ring: vec![0.0; MAX_N],
            frame: vec![0.0; MAX_N],
            bins: vec![Complex::default(); MAX_N / 2 + 1],
            range: [(1, 1); BANDS],
            shown: [(1, 1); POINTS],
            follow: [0.0; BANDS],
            tau: TAU_S,
            power: [0.0; BANDS],
            instant: [0.0; BANDS],
            spectrum: [FLOOR_DB; POINTS],
            head: 0,
            count: 0,
            primed: false,
            sr: 48_000.0,
        }
    }

    pub(super) fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.n = frame_len(sr);
        self.which = self.n.trailing_zeros() as usize - 12;
        let n = self.n;
        for i in 0..n {
            self.window[i] = 0.5 - 0.5 * (core::f32::consts::TAU * i as f32 / n as f32).cos();
        }
        let bin = f64::from(sr) / n as f64;
        let half = n / 2;
        for k in 0..BANDS {
            let lo = ((edge(k) / bin).round() as usize).clamp(1, half - 1);
            let hi = ((edge(k + 1) / bin).round() as usize).saturating_sub(1).clamp(lo, half - 1);
            self.range[k] = (lo, hi);
        }
        let step = (crate::feed::HIGH_HZ / crate::feed::LOW_HZ).powf(0.5 / (POINTS - 1) as f64);
        for p in 0..POINTS {
            let f = point_hz(p);
            let lo = ((f / step / bin).floor() as usize).clamp(1, half - 1);
            let hi = ((f * step / bin).ceil() as usize).clamp(lo, half - 1);
            self.shown[p] = (lo, hi);
        }
        self.tau = f64::NAN;
        self.follow(TAU_S);
        self.reset();
    }

    /// Follow the band powers over `tau` seconds (at least [`TAU_S`];
    /// longer below 300 Hz, where a band holds few bins).
    pub(super) fn follow(&mut self, tau: f64) {
        let tau = tau.max(TAU_S);
        if tau == self.tau {
            return;
        }
        self.tau = tau;
        let hop = self.hop() as f64 / f64::from(self.sr);
        for k in 0..BANDS {
            let fc = crate::bands::centre(k);
            let t = tau.max(TAU_S * (300.0 / fc).max(1.0).sqrt());
            self.follow[k] = 1.0 - (-hop / t).exp();
        }
    }

    pub(super) fn reset(&mut self) {
        self.ring.fill(0.0);
        self.power = [0.0; BANDS];
        self.instant = [0.0; BANDS];
        self.spectrum = [FLOOR_DB; POINTS];
        self.head = 0;
        self.count = 0;
        self.primed = false;
    }

    /// Samples between analyses.
    pub(super) fn hop(&self) -> usize {
        self.n / 4
    }

    /// One mono sample; true when an analysis is due.
    #[inline]
    pub(super) fn push(&mut self, x: f32) -> bool {
        self.ring[self.head] = x;
        self.head = (self.head + 1) & (self.n - 1);
        self.count += 1;
        self.count >= self.hop()
    }

    /// Analyse the last frame: the followed band powers (mean square)
    /// and the display spectrum.
    pub(super) fn run(&mut self) {
        self.count = 0;
        let n = self.n;
        let mask = n - 1;
        for i in 0..n {
            self.frame[i] = self.ring[(self.head + i) & mask] * self.window[i];
        }
        self.ffts[self.which].forward_real(&self.frame[..n], &mut self.bins[..n / 2 + 1]);
        // A sine of amplitude a gives Σ|X|² = 3a²N²/32 through a Hann:
        // this scales a band's bins to the sine's mean square.
        let norm = 16.0 / (3.0 * (n * n) as f64);
        for k in 0..BANDS {
            let (lo, hi) = self.range[k];
            let p: f64 = (lo..=hi).map(|b| f64::from(self.bins[b].norm_sqr())).sum::<f64>() * norm;
            self.instant[k] = p;
            self.power[k] = if self.primed { self.power[k] + (p - self.power[k]) * self.follow[k] } else { p };
        }
        self.primed = true;
        // The display: the loudest bin under each point, as a sine's dBFS.
        let peak = 16.0 / (n * n) as f32;
        for (p, &(lo, hi)) in self.shown.iter().enumerate() {
            let v = (lo..=hi).map(|b| self.bins[b].norm_sqr()).fold(0.0f32, f32::max);
            let db = (10.0 * (v * peak).max(1e-14).log10()).max(FLOOR_DB);
            let s = &mut self.spectrum[p];
            *s += (db - *s) * if db > *s { 0.6 } else { 0.25 };
        }
    }

    pub(super) fn powers(&self) -> &[f64; BANDS] {
        &self.power
    }

    /// The last frame's band powers, unfollowed (what is sounding now).
    pub(super) fn instant(&self) -> &[f64; BANDS] {
        &self.instant
    }

    pub(super) fn spectrum(&self) -> &[f32; POINTS] {
        &self.spectrum
    }

    /// The band powers pink noise gives (any scale): the ear model's
    /// reference for a balanced spectrum, through this frame's bins.
    pub(super) fn pink(&self) -> [f64; BANDS] {
        let bin = f64::from(self.sr) / self.n as f64;
        core::array::from_fn(|k| {
            let (lo, hi) = self.range[k];
            (lo..=hi).map(|b| 1.0 / (b as f64 * bin)).sum()
        })
    }
}
