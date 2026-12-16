//! The five states — one circuit skeleton, five sets of parts.
//!
//! ```text
//!  in ─ coupling HP ─ pre-shape ─┬─ 2·…·16× ──────────────────────────────────────────┐
//!                                │ Q1 (drive=GAIN) ─ Miller LP ─ coupling HP ─ Q2 ─   │
//!                                │   ─ clip LP ─ diode pair (or none)                 │
//!                                └────────────────────────────────────────────────────┘
//!        ─ post LP ─ post shape ─ BASS / TREBLE (active shelves) ─ VOLUME ─ MIX
//! ```
//!
//! VOLTAGE sets the rails (V/2 of swing), and below 9 V starves the
//! operating points toward cutoff (gate, sputter). Both stages' bias
//! drifts with how hard they are driven (the coupling caps charging
//! through the base junction: "blocking"), and the supply sags with
//! the current drawn. Everything that moves is applied to the stages'
//! INPUTS or OUTPUTS, never to their curves, so ADAA's frozen-curve
//! contract holds at every sample.
//!
//! The voicings are Eons-inspired, not traced: I a rounded, compressed
//! silicon fuzz; II a bass-heavy, crunchy one; III a dynamic germanium
//! one that cleans up as you play softer; IV LED clipping behind a high
//! cut; V hard silicon into LED + silicon diodes, loud and angry.

use super::devices::{Diodes, Junction, Transistor, LED, SILICON};
use stave::prelude::*;

pub struct Voicing {
    /// Input coupling corner (Hz) — how much low end reaches the fuzz.
    pub in_hp: f32,
    /// Pre-clip shaping at the base rate.
    pub pre: Option<FilterSpec>,
    /// Q1's drive over GAIN 0..1 (dB).
    pub gain_db: (f64, f64),
    pub q1: Transistor,
    pub q2: Transistor,
    /// Q2's drive from Q1's (normalized) swing.
    pub g2: f64,
    /// Quiescent operating points (rails units; + toward saturation).
    pub bias1: f64,
    pub bias2: f64,
    /// Between the stages: Miller bandwidth and coupling corner (Hz).
    pub inter_lp: f64,
    pub inter_hp: f64,
    /// The clipper, its input lowpass (Hz) and drive into it.
    pub clip: Option<Diodes>,
    pub clip_lp: f64,
    pub clip_drive: f64,
    /// After the core, at the base rate.
    pub post_lp: f32,
    pub post_q: f32,
    pub post: Option<FilterSpec>,
    /// Bias drift: depth (rails) and release (ms) of the blocking.
    pub block: f64,
    pub block_release_ms: f64,
    /// Supply sag depth at 9 V.
    pub sag: f64,
    /// Level match (dB): every state at GAIN 50 %, 9 V lands together.
    pub trim_db: f64,
}

const SI_SOFT: Transistor = Transistor { a: 1.0, c: 0.9, k: 3.2 };
const SI_HARD: Transistor = Transistor { a: 1.0, c: 0.85, k: 6.0 };
const SI_GENTLE: Transistor = Transistor { a: 1.0, c: 1.0, k: 2.4 };
const GE_Q1: Transistor = Transistor { a: 1.0, c: 0.55, k: 1.8 };
const GE_Q2: Transistor = Transistor { a: 1.0, c: 0.62, k: 1.9 };

const fn asym(pos: Junction, neg: Junction) -> Diodes {
    Diodes { pos, neg }
}

pub fn voicing(mode: usize) -> Voicing {
    match mode {
        // I — rounded, compressed silicon: two soft silicon stages and a
        // gentle silicon pair behind a lowpass; smooth top.
        0 => Voicing {
            in_hp: 80.0,
            pre: None,
            gain_db: (14.0, 48.0),
            q1: SI_SOFT,
            q2: SI_SOFT,
            g2: 6.0,
            bias1: 0.0,
            bias2: 0.12,
            inter_lp: 7_500.0,
            inter_hp: 60.0,
            clip: Some(Diodes::pair(SILICON)),
            clip_lp: 5_200.0,
            clip_drive: 0.45,
            post_lp: 6_200.0,
            post_q: 0.6,
            post: None,
            block: 0.5,
            block_release_ms: 140.0,
            sag: 0.12,
            trim_db: 4.1,
        },
        // II — bass-heavy crunch: wide-open coupling, no diodes, the low
        // end lifted after the core and the low mids scooped.
        1 => Voicing {
            in_hp: 22.0,
            pre: Some(FilterSpec::LowShelfRbj { frequency: hz(140.0), gain: db(3.0) }),
            gain_db: (10.0, 44.0),
            q1: SI_SOFT,
            q2: Transistor { a: 1.0, c: 0.8, k: 3.0 },
            g2: 5.0,
            bias1: 0.0,
            bias2: 0.18,
            inter_lp: 6_000.0,
            inter_hp: 22.0,
            clip: None,
            clip_lp: 20_000.0,
            clip_drive: 1.0,
            post_lp: 6_500.0,
            post_q: 0.65,
            post: Some(FilterSpec::Peak { frequency: hz(520.0), gain: db(-4.0), q: 0.7 }),
            block: 0.35,
            block_release_ms: 100.0,
            sag: 0.15,
            trim_db: -9.9,
        },
        // III — germanium: soft leaky knees and lopsided rails, low
        // gain, deep blocking and sag: it breathes with your picking.
        2 => Voicing {
            in_hp: 70.0,
            pre: None,
            gain_db: (6.0, 38.0),
            q1: GE_Q1,
            q2: GE_Q2,
            g2: 4.0,
            bias1: 0.08,
            bias2: 0.22,
            inter_lp: 5_500.0,
            inter_hp: 50.0,
            clip: None,
            clip_lp: 20_000.0,
            clip_drive: 1.0,
            post_lp: 4_800.0,
            post_q: 0.6,
            post: Some(FilterSpec::Peak { frequency: hz(220.0), gain: db(1.5), q: 0.8 }),
            block: 0.9,
            block_release_ms: 260.0,
            sag: 0.25,
            trim_db: -6.8,
        },
        // IV — LED: a cleaner gain stage into a high-knee LED pair, then
        // a high cut. Open, dynamic, dark.
        3 => Voicing {
            in_hp: 90.0,
            pre: None,
            gain_db: (8.0, 42.0),
            q1: SI_GENTLE,
            q2: SI_GENTLE,
            g2: 1.6,
            bias1: 0.0,
            bias2: 0.0,
            inter_lp: 7_000.0,
            inter_hp: 70.0,
            clip: Some(Diodes::pair(LED)),
            clip_lp: 4_500.0,
            clip_drive: 1.1,
            post_lp: 2_200.0,
            post_q: 0.7,
            post: None,
            block: 0.2,
            block_release_ms: 90.0,
            sag: 0.06,
            trim_db: -2.3,
        },
        // V — hard silicon into an LED/silicon pair, a mid push before the
        // fuzz and presence after: compressed, loud and angry.
        _ => Voicing {
            in_hp: 100.0,
            pre: Some(FilterSpec::Peak { frequency: hz(900.0), gain: db(4.0), q: 0.8 }),
            gain_db: (18.0, 54.0),
            q1: SI_HARD,
            q2: SI_HARD,
            g2: 10.0,
            bias1: 0.0,
            bias2: 0.1,
            inter_lp: 9_500.0,
            inter_hp: 90.0,
            clip: Some(asym(LED, SILICON)),
            clip_lp: 6_500.0,
            clip_drive: 1.0,
            post_lp: 7_000.0,
            post_q: 0.7,
            post: Some(FilterSpec::Peak { frequency: hz(2_400.0), gain: db(2.5), q: 1.0 }),
            block: 0.45,
            block_release_ms: 120.0,
            sag: 0.10,
            trim_db: -2.0,
        },
    }
}
