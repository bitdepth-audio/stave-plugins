//! `Analyzer` — the face's live spectra. The mono input and output are
//! kept in two rings; every [`EVERY`] samples both are Hann-windowed and
//! transformed together in one complex FFT (input real, output
//! imaginary), read at the display's points (the loudest bin in each),
//! smoothed, and published with the resonance reduction and the bands'
//! dynamic offsets as one capture (see `feed.rs`).

use stave::dsp::primitives::spectral::{Complex, Fft};
use stave::prelude::*;

use crate::feed::{point_hz, DYNAMICS, LEN, POINTS, POST, PRE, RATE, REDUCTION};
use crate::params::BANDS;

const N: usize = 2048;
const MASK: usize = N - 1;
/// Samples between analyses (~47 a second at 48 kHz).
const EVERY: usize = 1024;
/// The spectra's smoothing per analysis (dB domain).
const SMOOTH: f32 = 0.45;
const FLOOR: f32 = -140.0;

/// For each display point, the FFT bins (of an `n`-point transform at
/// `sr`) it covers: at least one.
pub(super) fn log_bins(n: usize, sr: f32) -> [(u16, u16); POINTS] {
    let half = n / 2;
    let bin = f64::from(sr) / n as f64;
    let step = (crate::feed::HIGH_HZ / crate::feed::LOW_HZ).powf(0.5 / (POINTS - 1) as f64);
    core::array::from_fn(|p| {
        let f = point_hz(p);
        let lo = ((f / step / bin).floor() as usize).clamp(1, half - 1);
        let hi = ((f * step / bin).ceil() as usize).clamp(lo, half - 1);
        (lo as u16, hi as u16)
    })
}

pub(super) struct Analyzer {
    telemetry: Arc<Telemetry>,
    fft: Fft<f32>,
    window: Vec<f32>,
    rings: [Vec<f32>; 2],
    frame: Vec<Complex<f32>>,
    spectra: [[f32; POINTS]; 2],
    bins: [(u16, u16); POINTS],
    feed: Vec<f32>,
    head: usize,
    count: usize,
    sr: f32,
}

impl Analyzer {
    pub(super) fn new(telemetry: &Telemetry) -> Analyzer {
        telemetry.claim_capture();
        Analyzer {
            telemetry: telemetry.shared(),
            fft: Fft::new(N),
            window: (0..N).map(|i| 0.5 - 0.5 * (core::f32::consts::TAU * i as f32 / N as f32).cos()).collect(),
            rings: [vec![0.0; N], vec![0.0; N]],
            frame: vec![Complex::default(); N],
            spectra: [[FLOOR; POINTS]; 2],
            bins: [(1, 1); POINTS],
            feed: vec![0.0; LEN],
            head: 0,
            count: 0,
            sr: 48_000.0,
        }
    }

    pub(super) fn prepare(&mut self, sr: f32) {
        self.sr = sr;
        self.bins = log_bins(N, sr);
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        self.rings[0].fill(0.0);
        self.rings[1].fill(0.0);
        self.spectra = [[FLOOR; POINTS]; 2];
        self.head = 0;
        self.count = 0;
    }

    /// One frame: the mono input and output.
    #[inline]
    pub(super) fn push(&mut self, input: f32, output: f32) {
        self.rings[0][self.head] = input;
        self.rings[1][self.head] = output;
        self.head = (self.head + 1) & MASK;
        self.count += 1;
    }

    /// An analysis is due.
    pub(super) fn due(&self) -> bool {
        self.count >= EVERY
    }

    /// Analyse and publish, with the reduction and the bands' offsets.
    pub(super) fn publish(&mut self, reduction: &[f32; POINTS], dynamics: &[f32; BANDS]) {
        self.count = 0;
        for i in 0..N {
            let j = (self.head + i) & MASK;
            let w = self.window[i];
            self.frame[i] = Complex::new(self.rings[0][j] * w, self.rings[1][j] * w);
        }
        self.fft.forward(&mut self.frame);
        // A sine of amplitude a peaks its bin at a·N/4 through a Hann.
        let norm = 4.0 / N as f32;
        for (p, &(lo, hi)) in self.bins.iter().enumerate() {
            let (mut pre, mut post) = (0.0f32, 0.0f32);
            for k in lo as usize..=hi as usize {
                let (a, b) = (self.frame[k], self.frame[N - k].conj());
                let x = Complex::new(a.re + b.re, a.im + b.im).norm_sqr();
                let y = Complex::new(a.re - b.re, a.im - b.im).norm_sqr();
                pre = pre.max(x);
                post = post.max(y);
            }
            for (ch, v) in [pre, post].into_iter().enumerate() {
                let db = (10.0 * (0.25 * v * norm * norm).max(1e-14).log10()).max(FLOOR);
                let s = &mut self.spectra[ch][p];
                *s += (db - *s) * if db > *s { 0.8 } else { SMOOTH };
            }
        }
        self.feed[PRE..PRE + POINTS].copy_from_slice(&self.spectra[0]);
        self.feed[POST..POST + POINTS].copy_from_slice(&self.spectra[1]);
        self.feed[REDUCTION..REDUCTION + POINTS].copy_from_slice(reduction);
        self.feed[DYNAMICS..DYNAMICS + BANDS].copy_from_slice(dynamics);
        self.feed[RATE] = self.sr;
        self.telemetry.write_capture(&[&self.feed], self.telemetry.block());
    }
}
