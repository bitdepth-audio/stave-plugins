//! The fuzz core: what runs inside the oversampled region, one channel.
//! See `voicing.rs` for the circuit this walks.

use super::adaa::{Adaa, Order};
use super::table::AdaaTable;
use super::voicing::Voicing;

/// A state's curves, built once at construction (they are rate- and
/// control-independent).
pub struct Tables {
    pub q1: AdaaTable,
    pub q2: AdaaTable,
    pub clip: Option<AdaaTable>,
}

impl Tables {
    pub fn of(v: &Voicing) -> Self {
        Tables { q1: v.q1.table(), q2: v.q2.table(), clip: v.clip.map(|d| d.table(24.0)) }
    }

    /// Nonlinearities in series (each adds its ADAA kernel's delay).
    pub fn stages(&self) -> usize {
        2 + usize::from(self.clip.is_some())
    }
}

/// The per-sample controls, already smoothed at the outer rate.
#[derive(Clone, Copy, Debug)]
pub struct Controls {
    /// Q1 drive (linear).
    pub drive: f64,
    /// Rail swing (V): VOLTAGE / 2.
    pub rail: f64,
    /// 0 at ≥ 9 V … 1 at 3 V.
    pub starve: f64,
    /// BIAS trim, −1..1.
    pub bias: f64,
}

/// A one-pole in f64 (a matched pole; lowpass, or highpass as x − lp).
#[derive(Clone, Copy, Default)]
struct Pole {
    a: f64,
    z: f64,
}

impl Pole {
    fn set(&mut self, hz: f64, rate: f64) {
        self.a = 1.0 - (-core::f64::consts::TAU * (hz / rate).min(0.49)).exp();
    }
    #[inline(always)]
    fn lp(&mut self, x: f64) -> f64 {
        self.z += self.a * (x - self.z);
        self.z
    }
    #[inline(always)]
    fn hp(&mut self, x: f64) -> f64 {
        x - self.lp(x)
    }
}

/// Envelope with separate attack and release coefficients.
#[derive(Clone, Copy, Default)]
struct Follow {
    att: f64,
    rel: f64,
    z: f64,
}

impl Follow {
    fn set(&mut self, att_ms: f64, rel_ms: f64, rate: f64) {
        self.att = 1.0 - (-1.0 / (att_ms * 1e-3 * rate)).exp();
        self.rel = 1.0 - (-1.0 / (rel_ms * 1e-3 * rate)).exp();
    }
    #[inline(always)]
    fn tick(&mut self, x: f64) -> f64 {
        let c = if x > self.z { self.att } else { self.rel };
        self.z += c * (x - self.z);
        self.z
    }
}

pub struct Core {
    adaa: [Adaa; 3],
    /// False until the first sample seeds the kernels' history with the
    /// operating point (else they would slew up to it: a thump).
    primed: bool,
    miller: Pole,
    couple: Pole,
    clip_lp: Pole,
    block1: Follow,
    block2: Follow,
    sag: Follow,
    // Copied from the voicing at configure time.
    g2: f64,
    bias1: f64,
    bias2: f64,
    block_depth: f64,
    sag_depth: f64,
    clip_drive: f64,
    c1: f64,
    c2: f64,
    a1: f64,
    a2: f64,
}

/// What the face shows from a channel: blocking and sag, 0..1.
#[derive(Clone, Copy, Default)]
pub struct Probe {
    pub block: f64,
    pub sag: f64,
}

/// The quiescent operating point after the starve and the trim.
#[inline(always)]
fn operating(bias: f64, c: f64, k: &Controls) -> f64 {
    bias + 0.35 * k.bias * c - 2.2 * c * k.starve.powf(1.2)
}

impl Core {
    pub fn new() -> Self {
        Core {
            adaa: [Adaa::default(); 3],
            primed: false,
            miller: Pole::default(),
            couple: Pole::default(),
            clip_lp: Pole::default(),
            block1: Follow::default(),
            block2: Follow::default(),
            sag: Follow::default(),
            g2: 1.0,
            bias1: 0.0,
            bias2: 0.0,
            block_depth: 0.0,
            sag_depth: 0.0,
            clip_drive: 1.0,
            c1: 1.0,
            c2: 1.0,
            a1: 1.0,
            a2: 1.0,
        }
    }

    /// Bind a state at an inner rate; clears all memory.
    pub fn configure(&mut self, v: &Voicing, inner_rate: f64) {
        self.miller.set(v.inter_lp, inner_rate);
        self.couple.set(v.inter_hp, inner_rate);
        self.clip_lp.set(v.clip_lp, inner_rate);
        self.block1.set(3.0, v.block_release_ms, inner_rate);
        self.block2.set(3.0, v.block_release_ms * 0.7, inner_rate);
        self.sag.set(6.0, 90.0, inner_rate);
        self.g2 = v.g2;
        self.bias1 = v.bias1;
        self.bias2 = v.bias2;
        self.block_depth = v.block;
        self.sag_depth = v.sag;
        self.clip_drive = v.clip_drive;
        self.c1 = v.q1.c;
        self.c2 = v.q2.c;
        self.a1 = v.q1.a;
        self.a2 = v.q2.a;
        self.reset();
    }

    pub fn reset(&mut self) {
        self.primed = false;
        self.miller.z = 0.0;
        self.couple.z = 0.0;
        self.clip_lp.z = 0.0;
        self.block1.z = 0.0;
        self.block2.z = 0.0;
        self.sag.z = 0.0;
    }

    /// One inner sample: input in volts (1.0 = 0 dBFS), output in volts.
    #[inline]
    pub fn tick(&mut self, t: &Tables, order: Order, k: &Controls, x: f64) -> f64 {
        // Supply: the rail sags with the current the stages draw, more so
        // when starved.
        let sag = self.sag_depth * (1.0 + 2.0 * k.starve) * self.sag.z;
        let rail = k.rail * (1.0 - sag).max(0.4);
        let inv_rail = 1.0 / rail;
        // Blocking pushes each operating point toward cutoff.
        let deep = 1.0 + 1.5 * k.starve;
        let b1 = operating(self.bias1, self.c1, k) - self.block_depth * deep * self.block1.z * self.c1;
        let b2 = operating(self.bias2, self.c2, k) - self.block_depth * deep * self.block2.z * self.c2;

        // Q1.
        let u1 = x * k.drive * inv_rail + b1;
        if !self.primed {
            self.adaa[0].reset(u1);
            self.adaa[1].reset(b2);
            self.adaa[2].reset(0.0);
            self.primed = true;
        }
        // Output relative to the operating point's own (slowly moving)
        // level: the quiescent DC never reaches the next stage or the jack.
        let y1 = self.adaa[0].tick(&t.q1, order, u1) - t.q1.f(b1);
        let over1 = (u1 - self.a1).max(0.0);
        self.block1.tick(over1 / (1.0 + over1));

        // Interstage: Miller bandwidth, then the coupling cap (which also
        // removes Q1's operating-point DC).
        let s = self.couple.hp(self.miller.lp(y1));

        // Q2.
        let u2 = s * self.g2 + b2;
        let y2 = self.adaa[1].tick(&t.q2, order, u2) - t.q2.f(b2);
        let over2 = (u2 - self.a2).max(0.0);
        self.block2.tick(over2 / (1.0 + over2));
        self.sag.tick(y2.abs().min(1.0));

        // To volts on the (sagging) rail, then the clipper.
        let v2 = y2 * rail;
        match &t.clip {
            Some(clip) => {
                let z = self.clip_lp.lp(v2) * self.clip_drive;
                self.adaa[2].tick(clip, order, z)
            }
            None => v2,
        }
    }

    pub fn probe(&self) -> Probe {
        Probe { block: self.block1.z.max(self.block2.z), sag: self.sag.z * self.sag_depth }
    }

    /// The static transfer at these controls and the current blocking
    /// (filters ignored), for the face's curve.
    pub fn transfer(&self, t: &Tables, k: &Controls, x: f64) -> f64 {
        let rail = k.rail;
        let deep = 1.0 + 1.5 * k.starve;
        let b1 = operating(self.bias1, self.c1, k) - self.block_depth * deep * self.block1.z * self.c1;
        let b2 = operating(self.bias2, self.c2, k) - self.block_depth * deep * self.block2.z * self.c2;
        let y1 = t.q1.f(x * k.drive / rail + b1) - t.q1.f(b1);
        let y2 = t.q2.f(y1 * self.g2 + b2) - t.q2.f(b2);
        let v2 = y2 * rail;
        match &t.clip {
            Some(clip) => clip.f(v2 * self.clip_drive),
            None => v2,
        }
    }
}
