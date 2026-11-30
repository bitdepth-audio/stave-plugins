//! Factory presets — each states the FULL face. They are the classic
//! shapes: what a line of speeds and jumps is for.

use stave::prelude::*;

use crate::params::WorldlineParams;
use crate::shape::STEPS;

struct Face {
    /// CYCLE's step (0 = 1/4 … 3 = 2 BARS).
    cycle: f64,
    speeds: [f64; STEPS],
    jumps: [f64; STEPS],
    glide: f64,
    snap: bool,
    size: f64,
    pitch: f64,
    doppler: f64,
    spray: f64,
    fold: f64,
    mix: f64,
}

const BAR: f64 = 2.0;
const NO_JUMPS: [f64; STEPS] = [0.0; STEPS];
/// Back to NOW on every beat after the first (a jump down past it).
const EACH_BEAT: [f64; STEPS] = [0.0, 0.0, 0.0, 0.0, -8.0, 0.0, 0.0, 0.0, -8.0, 0.0, 0.0, 0.0, -8.0, 0.0, 0.0, 0.0];

fn face(name: &'static str, p: &WorldlineParams, f: Face) -> Preset {
    let mut pairs = vec![
        (p.cycle.id(), f.cycle), (p.tempo.id(), 120.0), (p.glide.id(), f.glide), (p.snap.id(), f64::from(u8::from(f.snap))),
        (p.size.id(), f.size), (p.pitch.id(), f.pitch), (p.doppler.id(), f.doppler), (p.spray.id(), f.spray),
        (p.fold.id(), f.fold), (p.mix.id(), f.mix), (p.output.id(), 0.0),
    ];
    for (k, step) in p.steps.iter().enumerate() {
        pairs.push((step.speed.id(), f.speeds[k]));
        pairs.push((step.jump.id(), f.jumps[k]));
    }
    Preset::from_pairs(name, &pairs)
}

pub fn presets(p: &WorldlineParams) -> Vec<Preset> {
    vec![
        // The defaults: the whole bar at half speed, as tape.
        face("HALF-TIME", p, Face {
            cycle: BAR, speeds: [0.5; STEPS], jumps: NO_JUMPS, glide: 0.25, snap: true,
            size: 45.0, pitch: 0.0, doppler: 1.0, spray: 0.0, fold: 0.0, mix: 1.0,
        }),
        // The same line with DOPPLER off: half the speed, the same pitch.
        face("STRETCH", p, Face {
            cycle: BAR, speeds: [0.5; STEPS], jumps: NO_JUMPS, glide: 0.25, snap: true,
            size: 90.0, pitch: 0.0, doppler: 0.0, spray: 0.12, fold: 0.0, mix: 1.0,
        }),
        // Three beats live, then the motor is cut.
        face("TAPE STOP", p, Face {
            cycle: BAR,
            speeds: [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.75, 0.5, 0.25, 0.0],
            jumps: NO_JUMPS, glide: 1.0, snap: true,
            size: 40.0, pitch: 0.0, doppler: 1.0, spray: 0.0, fold: 0.0, mix: 1.0,
        }),
        // A repeat before beat three, and the last sixteenth three times.
        face("STUTTER", p, Face {
            cycle: BAR, speeds: [1.0; STEPS],
            jumps: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, -8.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            glide: 0.0, snap: true,
            size: 12.0, pitch: 0.0, doppler: 1.0, spray: 0.0, fold: 0.0, mix: 1.0,
        }),
        // Every beat played backwards, from where it ended.
        face("REVERSE", p, Face {
            cycle: BAR, speeds: [-1.0; STEPS], jumps: EACH_BEAT, glide: 0.0, snap: true,
            size: 35.0, pitch: 0.0, doppler: 1.0, spray: 0.0, fold: 0.0, mix: 1.0,
        }),
        // A hand on the record through beat two and the turnaround.
        face("SCRATCH", p, Face {
            cycle: BAR,
            speeds: [1.0, 1.0, 1.0, 1.0, -1.5, 2.0, -1.5, 2.0, 1.0, 1.0, 1.0, 1.0, -1.0, -1.0, 2.0, 2.0],
            jumps: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -8.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            glide: 0.6, snap: true,
            size: 25.0, pitch: 0.0, doppler: 1.0, spray: 0.0, fold: 0.0, mix: 1.0,
        }),
        // The front of every beat held still and sounding: time stops,
        // the grains keep reading.
        face("FREEZE FRAME", p, Face {
            cycle: BAR,
            speeds: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
            jumps: EACH_BEAT, glide: 0.0, snap: true,
            size: 120.0, pitch: 0.0, doppler: 0.0, spray: 0.3, fold: 0.0, mix: 1.0,
        }),
        // A dotted-eighth behind for the whole bar, folded back on
        // itself: an echo whose time is the line's depth.
        face("FOLDED ECHO", p, Face {
            cycle: BAR, speeds: [1.0; STEPS],
            jumps: [3.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            glide: 0.0, snap: true,
            size: 60.0, pitch: 0.0, doppler: 1.0, spray: 0.1, fold: 0.55, mix: 0.4,
        }),
        // The bar slows through a stop and out the other side, a fifth
        // up, half tape and half stretch.
        face("EVENT HORIZON", p, Face {
            cycle: BAR,
            speeds: [1.0, 1.0, 0.75, 0.75, 0.5, 0.5, 0.25, 0.25, 0.0, 0.0, -0.25, -0.5, -0.75, -1.0, -1.5, -2.0],
            jumps: NO_JUMPS, glide: 1.0, snap: true,
            size: 70.0, pitch: 7.0, doppler: 0.5, spray: 0.2, fold: 0.3, mix: 0.8,
        }),
    ]
}
