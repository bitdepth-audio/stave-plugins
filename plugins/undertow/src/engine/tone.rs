//! `Root`, `Growl`, `Floor` — the rest of the low end, each following
//! the tracked note.
//! * `Root`: a bell on the note's fundamental (Simper's SVF bell:
//!   `x + k·(A² − 1)·band` with `k = 1/(Q·A)`), so ROOT dB is the gain
//!   at the note exactly, a cut is the mirror of the boost (as wide),
//!   and 0 dB is the input untouched.
//! * `Growl`: a resonant low-pass (Q 6) on the note, normalised to unity
//!   at its peak — the note's fundamental at the input's level, the lows
//!   under it 16 dB down — through a soft clipper driven harder as GROWL
//!   rises, added in parallel at GROWL's level: it colours, never
//!   replaces, the dry.
//! * `Floor`: a 4-pole Butterworth high-pass under everything.

use stave::prelude::*;

const GROWL_Q: f32 = 6.0;
/// GROWL 1: drive into the clipper (the small-signal level is unity).
const GROWL_DRIVE: f32 = 5.0;
/// The two sections of a 4-pole Butterworth.
const BUTTERWORTH_4: [f32; 2] = [0.541_196_1, 1.306_563];

#[inline]
fn soft(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

pub(super) struct Root {
    bells: [Svf; 2],
    /// `k·(A² − 1)`: what the band adds.
    m: f32,
}

impl Root {
    pub(super) fn new() -> Self {
        Self { bells: [Svf::new(hz(55.0), 1.0); 2], m: 0.0 }
    }

    pub(super) fn prepare(&mut self, sample_rate: f32) {
        for b in &mut self.bells {
            b.prepare(sample_rate);
        }
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        for b in &mut self.bells {
            b.reset();
        }
    }

    /// The bell on `note` Hz, `db` at its centre, quality `q`.
    #[inline]
    pub(super) fn tune(&mut self, note: f32, db: f32, q: f32) {
        let a = 10f32.powf(db / 40.0);
        let k = 1.0 / (q * a);
        self.m = k * (a * a - 1.0);
        for b in &mut self.bells {
            b.set(hz(note), q * a);
        }
    }

    #[inline]
    pub(super) fn tick(&mut self, x: [f32; 2]) -> [f32; 2] {
        let mut y = x;
        for ch in 0..2 {
            let band = self.bells[ch].taps(x[ch]).bp;
            y[ch] = x[ch] + self.m * band;
        }
        y
    }
}

pub(super) struct Growl {
    res: Svf,
}

impl Growl {
    pub(super) fn new() -> Self {
        Self { res: Svf::new(hz(55.0), GROWL_Q) }
    }

    pub(super) fn prepare(&mut self, sample_rate: f32) {
        self.res.prepare(sample_rate);
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        self.res.reset();
    }

    #[inline]
    pub(super) fn tune(&mut self, note: f32) {
        self.res.set(hz(note), GROWL_Q);
    }

    /// The resonator's voice for mono `x` at GROWL `amount`.
    #[inline]
    pub(super) fn tick(&mut self, x: f32, amount: f32) -> f32 {
        let peak = self.res.taps(x).lp / GROWL_Q;
        if amount <= 0.0 {
            return 0.0;
        }
        let drive = 1.0 + GROWL_DRIVE * amount;
        amount * soft(peak * drive) / drive
    }
}

pub(super) struct Floor {
    stages: [[Svf; 2]; 2],
}

impl Floor {
    pub(super) fn new() -> Self {
        Self { stages: BUTTERWORTH_4.map(|q| [Svf::new(hz(22.0), q); 2]) }
    }

    pub(super) fn prepare(&mut self, sample_rate: f32) {
        for f in self.stages.iter_mut().flatten() {
            f.prepare(sample_rate);
        }
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        for f in self.stages.iter_mut().flatten() {
            f.reset();
        }
    }

    pub(super) fn set(&mut self, corner: f32) {
        for (stage, q) in self.stages.iter_mut().zip(BUTTERWORTH_4) {
            for f in stage {
                f.set(hz(corner), q);
            }
        }
    }

    #[inline]
    pub(super) fn tick(&mut self, x: [f32; 2]) -> [f32; 2] {
        let mut y = x;
        for ch in 0..2 {
            let first = self.stages[0][ch].taps(x[ch]).hp;
            y[ch] = self.stages[1][ch].taps(first).hp;
        }
        y
    }
}
