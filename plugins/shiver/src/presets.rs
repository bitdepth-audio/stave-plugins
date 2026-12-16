//! Factory presets — each states the FULL face (all but bypass). The
//! first, INIT, is the defaults: the face's "Start over" button lands on
//! it.

use stave::prelude::*;

use crate::params::{ShiverParams, AMPLITUDE, BIAS, CHOP, HARMONIC, PAN, SPIRAL, WARBLE};

#[derive(Clone, Copy)]
struct Face {
    mode: usize,
    rate: f64,
    sync: bool,
    /// Index into DIVISIONS (8 = 1/8).
    division: u32,
    depth: f64,
    shape: f64,
    lean: f64,
    stereo: f64,
    swing: f64,
    bias: f64,
    thump: f64,
    optical: bool,
    crossover: f64,
    down: bool,
    mix: f64,
    output: f64,
}

const INIT: Face = Face {
    mode: AMPLITUDE,
    rate: 4.0,
    sync: false,
    division: 8,
    depth: 0.6,
    shape: 0.0,
    lean: 0.0,
    stereo: 0.0,
    swing: 0.0,
    bias: 0.4,
    thump: 0.2,
    optical: false,
    crossover: 700.0,
    down: false,
    mix: 1.0,
    output: 0.0,
};

/// DIVISIONS indices the presets use.
const QUARTER: u32 = 5;
const EIGHTH: u32 = 8;
const EIGHTH_TRIPLET: u32 = 9;
const SIXTEENTH: u32 = 11;

fn face(name: &'static str, p: &ShiverParams, f: Face) -> Preset {
    let b = |on: bool| if on { 1.0 } else { 0.0 };
    Preset::from_pairs(
        name,
        &[
            (p.mode.id(), f.mode as f64),
            (p.rate.id(), f.rate),
            (p.sync.id(), b(f.sync)),
            (p.division.id(), f64::from(f.division)),
            (p.depth.id(), f.depth),
            (p.shape.id(), f.shape),
            (p.lean.id(), f.lean),
            (p.stereo.id(), f.stereo),
            (p.swing.id(), f.swing),
            (p.bias.id(), f.bias),
            (p.thump.id(), f.thump),
            (p.optical.id(), b(f.optical)),
            (p.crossover.id(), f.crossover),
            (p.direction.id(), b(f.down)),
            (p.mix.id(), f.mix),
            (p.output.id(), f.output),
        ],
    )
}

pub fn presets(p: &ShiverParams) -> Vec<Preset> {
    vec![
        // A plain, even throb.
        face("INIT", p, INIT),
        // The blackface pulse: a lamp and a photocell, quick down, slow back.
        face("GLASS PULSE", p, Face { optical: true, rate: 5.5, depth: 0.75, shape: 0.35, ..INIT }),
        // Hard eighths locked to the song: the helicopter.
        face("SQUARE EIGHTHS", p, Face { sync: true, division: EIGHTH, depth: 1.0, shape: 1.0, ..INIT }),
        // Power tubes breathing: the dip grows grit, loud notes push back.
        face("VALVE BREATH", p, Face { mode: BIAS, rate: 4.2, depth: 0.55, bias: 0.55, thump: 0.25, ..INIT }),
        // The pair pushed hot and dragged deep, with the thump let through.
        face("HOT TUBES", p, Face { mode: BIAS, rate: 6.5, depth: 0.85, bias: 0.9, thump: 0.5, lean: -0.4, ..INIT }),
        // The brownface: bass and treble taking turns, the level steady.
        face("BROWNFACE", p, Face { mode: HARMONIC, rate: 3.2, depth: 0.9, crossover: 650.0, ..INIT }),
        // A slow sway across the room.
        face("DRIFTING PAN", p, Face { mode: PAN, rate: 0.35, depth: 0.8, shape: 0.2, ..INIT }),
        // A throb that climbs forever.
        face("BARBER POLE", p, Face { mode: SPIRAL, rate: 0.6, depth: 0.85, crossover: 800.0, ..INIT }),
        // Falling quarter-note stairs, wide.
        face("FALLING STAIRS", p, Face { mode: SPIRAL, sync: true, division: QUARTER, depth: 0.9, shape: 0.7, down: true, stereo: 60.0, ..INIT }),
        // Sixteenth gates in a 16-step pattern, short and tight.
        face("STUTTER GATE", p, Face { mode: CHOP, sync: true, division: SIXTEENTH, depth: 1.0, shape: 0.9, lean: 0.4, ..INIT }),
        // Stepped random levels on the eighths, softly glided, swung.
        face("SAMPLE AND HOLD", p, Face { mode: CHOP, sync: true, division: EIGHTH_TRIPLET, depth: 0.7, shape: 0.3, swing: 0.4, ..INIT }),
        // An old cassette: slow sags in level and pitch.
        face("WORN TAPE", p, Face { mode: WARBLE, rate: 0.9, depth: 0.6, shape: 0.2, lean: 0.3, ..INIT }),
        // Quick wobbles, the two sides out of step.
        face("SEASICK", p, Face { mode: WARBLE, rate: 4.5, depth: 0.85, stereo: 90.0, ..INIT }),
    ]
}
