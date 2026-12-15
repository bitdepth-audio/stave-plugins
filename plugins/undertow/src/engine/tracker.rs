//! `Tracker` — what note is playing. The input is low-passed (a 4-pole
//! Butterworth at 900 Hz) and decimated to about 6 kHz; every 16
//! decimated samples (~2.7 ms) YIN (de Cheveigné & Kawahara 2002) reads
//! the NEWEST samples: the difference function, its cumulative-mean
//! normalisation, the first dip under the threshold (which is what
//! keeps it off the octave above), refined between lags by a parabola
//! on the raw difference.
//!
//! Each lag τ is judged over the last two of its own periods (`2τ`
//! samples, as a mean), not one fixed window sized for the lowest note:
//! a new note is named about three of its periods after it starts —
//! ~14 ms at 220 Hz, ~55 ms at 55 Hz — which is as soon as a period can
//! be heard at all.
//!
//! The answer is a TARGET. A NEW NOTE — the target more than
//! [`NEW_NOTE`] away, and the next analysis agreeing within
//! [`AGREE`] — is taken at once; anything smaller (a bend, vibrato,
//! the detector's own jitter) is glided to in log frequency over GLIDE.
//! A note after silence is taken at once too.
//! With no clear note (silence, noise, a chord) the tuning HOLDS where
//! it was, and PRESENCE — 1 while a note is heard, eased in over 3 ms and
//! out over 40 ms — falls, so the sub never plays a pitch nobody played.

/// The range the tracker listens over.
pub(super) const LOW_HZ: f32 = 28.0;
pub(super) const HIGH_HZ: f32 = 900.0;
/// The analysis rate it decimates towards.
const ANALYSIS_HZ: f32 = 6_000.0;
/// Decimated samples between analyses.
const HOP: usize = 16;
/// YIN's threshold on the normalised difference, and the most a frame
/// may hold (aperiodic) and still be called a note.
const THRESHOLD: f32 = 0.15;
const UNVOICED: f32 = 0.35;
/// Quieter than this (RMS over the window) is silence.
const GATE: f32 = 0.002;
/// A jump this big (octaves) is a new note, once a second analysis
/// agrees with it to within `AGREE`.
const NEW_NOTE: f32 = 0.6 / 12.0;
const AGREE: f32 = 0.3 / 12.0;
/// Voiceless for this long, and a new note is taken without a glide.
const SNAP_S: f32 = 0.06;
/// PRESENCE's attack and release.
const PRESENCE_IN_S: f32 = 0.003;
const PRESENCE_OUT_S: f32 = 0.04;
/// Where the tuning sits before anything is heard (A1).
const START_HZ: f32 = 55.0;
const AA_HZ: f32 = 900.0;
/// The two sections of a 4-pole Butterworth.
const BUTTERWORTH_4: [f32; 2] = [0.541_196_1, 1.306_563];
/// The newest stretch the silence gate listens to.
const GATE_S: f32 = 0.01;

use stave::prelude::*;

pub(super) struct Tracker {
    aa: [Svf; 2],
    decim: usize,
    phase: usize,
    rate: f32,
    ring: Vec<f32>,
    mask: usize,
    head: usize,
    until: usize,
    gate: usize,
    min_lag: usize,
    max_lag: usize,
    scratch: Vec<f32>,
    d: Vec<f32>,
    raw: Vec<f32>,
    /// The tuning, in log2 Hz, and where it is gliding to.
    now: f32,
    target: f32,
    glide: f32,
    voiced: bool,
    confidence: f32,
    /// A jump heard once, awaiting a second analysis (log2 Hz).
    pending: Option<f32>,
    /// 0..1: a note is heard (eased).
    presence: f32,
    presence_in: f32,
    presence_out: f32,
    /// Host samples since the last note.
    silent: u32,
    snap: u32,
}

impl Tracker {
    pub(super) fn new() -> Self {
        Self {
            aa: [Svf::new(hz(AA_HZ), BUTTERWORTH_4[0]), Svf::new(hz(AA_HZ), BUTTERWORTH_4[1])],
            decim: 8,
            phase: 0,
            rate: ANALYSIS_HZ,
            ring: vec![0.0; 16],
            mask: 15,
            head: 0,
            until: HOP,
            gate: 1,
            min_lag: 2,
            max_lag: 3,
            scratch: Vec::new(),
            d: Vec::new(),
            raw: Vec::new(),
            now: START_HZ.log2(),
            target: START_HZ.log2(),
            glide: 1.0,
            voiced: false,
            confidence: 0.0,
            pending: None,
            presence: 0.0,
            presence_in: 1.0,
            presence_out: 1.0,
            silent: u32::MAX,
            snap: 0,
        }
    }

    pub(super) fn prepare(&mut self, sample_rate: f32) {
        for (f, q) in self.aa.iter_mut().zip(BUTTERWORTH_4) {
            f.prepare(sample_rate);
            f.set(hz(AA_HZ), q);
        }
        self.decim = ((sample_rate / ANALYSIS_HZ).round() as usize).max(1);
        self.rate = sample_rate / self.decim as f32;
        self.min_lag = ((self.rate / HIGH_HZ).floor() as usize).max(2);
        self.max_lag = (self.rate / LOW_HZ).ceil() as usize + 1;
        self.gate = ((GATE_S * self.rate) as usize).max(4);
        let seg = 2 * self.max_lag + self.max_lag + 2;
        self.ring = vec![0.0; seg.next_power_of_two()];
        self.mask = self.ring.len() - 1;
        self.scratch = vec![0.0; seg];
        self.d = vec![0.0; self.max_lag + 2];
        self.raw = vec![0.0; self.max_lag + 2];
        self.snap = (SNAP_S * sample_rate) as u32;
        self.presence_in = 1.0 - (-1.0 / (PRESENCE_IN_S * sample_rate)).exp();
        self.presence_out = 1.0 - (-1.0 / (PRESENCE_OUT_S * sample_rate)).exp();
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        for f in &mut self.aa {
            f.reset();
        }
        self.ring.fill(0.0);
        self.phase = 0;
        self.head = 0;
        self.until = HOP;
        self.now = START_HZ.log2();
        self.target = self.now;
        self.voiced = false;
        self.confidence = 0.0;
        self.pending = None;
        self.presence = 0.0;
        self.silent = u32::MAX;
    }

    /// GLIDE: the tuning's time constant.
    pub(super) fn set_glide(&mut self, ms: f32, sample_rate: f32) {
        let samples = ms * 0.001 * sample_rate;
        self.glide = if samples <= 1.0 { 1.0 } else { 1.0 - (-1.0 / samples).exp() };
    }

    /// One host sample in; the tuning, in Hz.
    #[inline]
    pub(super) fn tick(&mut self, x: f32) -> f32 {
        let first = self.aa[0].taps(x).lp;
        let y = self.aa[1].taps(first).lp;
        self.phase += 1;
        if self.phase >= self.decim {
            self.phase = 0;
            self.head = (self.head + 1) & self.mask;
            self.ring[self.head] = y;
            self.until -= 1;
            if self.until == 0 {
                self.until = HOP;
                self.analyse();
            }
        }
        if self.voiced {
            if self.silent >= self.snap {
                self.now = self.target;
            }
            self.silent = 0;
            self.presence += (1.0 - self.presence) * self.presence_in;
        } else {
            self.silent = self.silent.saturating_add(1);
            self.presence -= self.presence * self.presence_out;
        }
        self.now += (self.target - self.now) * self.glide;
        self.now.exp2()
    }

    /// The last analysis heard a note.
    pub(super) fn voiced(&self) -> bool {
        self.voiced
    }

    /// 0..1: a note is being heard, eased in and out.
    pub(super) fn presence(&self) -> f32 {
        self.presence
    }

    /// How periodic the last note was (1 − YIN's aperiodicity).
    pub(super) fn confidence(&self) -> f32 {
        self.confidence
    }

    fn analyse(&mut self) {
        // Oldest first; the newest sample is `x[seg - 1]`.
        let seg = self.scratch.len();
        let start = self.head.wrapping_sub(seg - 1);
        for (i, s) in self.scratch.iter_mut().enumerate() {
            *s = self.ring[start.wrapping_add(i) & self.mask];
        }
        let x = &self.scratch;
        let end = seg - 1;
        let energy: f32 = x[seg - self.gate..].iter().map(|v| v * v).sum();
        if energy < GATE * GATE * self.gate as f32 {
            self.voiced = false;
            self.confidence = 0.0;
            return;
        }
        // The difference function over each lag's own two periods (as a
        // mean), and its cumulative-mean normalisation.
        let mut running = 0.0f32;
        self.d[0] = 1.0;
        self.raw[0] = 0.0;
        for tau in 1..=self.max_lag {
            let w = 2 * tau.max(self.min_lag);
            let mut acc = 0.0f32;
            for j in 0..w {
                let e = x[end - j] - x[end - j - tau];
                acc += e * e;
            }
            let mean = acc / w as f32;
            self.raw[tau] = mean;
            running += mean;
            self.d[tau] = if running > 0.0 { mean * tau as f32 / running } else { 1.0 };
        }
        let d = &self.d;
        let (lo, hi) = (self.min_lag, self.max_lag - 1);
        let mut pick = (lo..=hi).find(|&t| d[t] < THRESHOLD);
        if let Some(t) = pick.as_mut() {
            while *t < hi && d[*t + 1] < d[*t] {
                *t += 1;
            }
        }
        let clear = pick.is_some();
        let tau = pick.unwrap_or_else(|| (lo..=hi).min_by(|a, b| d[*a].total_cmp(&d[*b])).unwrap_or(lo));
        // A dip on the edge of the range is the edge, not a period (a
        // note's release, half silence, lands there).
        if d[tau] > UNVOICED || tau <= lo || tau >= hi {
            self.voiced = false;
            self.confidence = 0.0;
            self.pending = None;
            return;
        }
        // The dip refined on the raw difference (YIN step 5): the
        // normalised one leans towards longer lags.
        let r = &self.raw;
        let (a, b, c) = (r[tau - 1], r[tau], r[tau + 1]);
        let bend = a - 2.0 * b + c;
        let shift = if bend > 0.0 { (0.5 * (a - c) / bend).clamp(-0.5, 0.5) } else { 0.0 };
        let heard = (self.rate / (tau as f32 + shift)).clamp(LOW_HZ, HIGH_HZ).log2();
        if self.silent >= self.snap {
            // The first note after silence: nothing to confuse it with
            // (murky or not: a quiet, breathy first note still counts).
            self.pending = None;
            self.target = heard;
        } else if (heard - self.target).abs() <= NEW_NOTE {
            self.pending = None;
            self.target = heard;
        } else if !clear {
            // A murky frame may refine the note, never move it.
            self.pending = None;
        } else if self.pending.is_some_and(|p| (heard - p).abs() <= AGREE) {
            // A new note, heard twice: go there now.
            self.pending = None;
            self.target = heard;
            self.now = heard;
        } else {
            self.pending = Some(heard);
        }
        self.voiced = true;
        self.confidence = 1.0 - d[tau];
    }
}
