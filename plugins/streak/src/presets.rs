//! Factory presets — each states the FULL face. The first three are
//! the demo recipes (drum bus, guitar, pad).

use stave::prelude::*;

use crate::params::StreakParams;

struct Face {
    low: f64,
    high: f64,
    sort: f64,
    direction: f64,
    grain: f64,
    mode: f64,
    window: f64,
    live: f64,
    mix: f64,
    angle: f64,
    streak: f64,
    mask: f64,
    glue: f64,
}

const INIT: Face = Face {
    low: 0.3,
    high: 0.9,
    sort: 0.0,
    direction: 0.0,
    grain: 40.0,
    mode: 0.0,
    window: 2.0,
    live: 120.0,
    mix: 1.0,
    angle: 0.0,
    streak: 1.0,
    mask: 0.0,
    glue: 0.0,
};

fn face(name: &'static str, p: &StreakParams, f: Face) -> Preset {
    Preset::from_pairs(
        name,
        &[
            (p.low.id(), f.low), (p.high.id(), f.high), (p.sort.id(), f.sort), (p.direction.id(), f.direction),
            (p.grain.id(), f.grain), (p.mode.id(), f.mode), (p.window.id(), f.window), (p.live.id(), f.live),
            (p.mix.id(), f.mix), (p.angle.id(), f.angle), (p.streak.id(), f.streak), (p.mask.id(), f.mask),
            (p.glue.id(), f.glue), (p.seed.id(), 0.0), (p.freeze.id(), 0.0), (p.free.id(), 500.0),
            (p.output.id(), 0.0),
        ],
    )
}

pub fn presets(p: &StreakParams) -> Vec<Preset> {
    vec![
        face("INIT", p, INIT),
        // Drum bus: half-bar windows of short grains; the hits' bodies
        // (mid-loud) sort brightest-last, so each half bar ends in a
        // hat-and-snare sweep while the transients' peaks stay put.
        face("DRUM SWEEP", p, Face {
            low: 0.45, high: 0.92, sort: 1.0, grain: 12.0, window: 3.0, streak: 0.5, angle: 0.25, ..INIT
        }),
        // Guitar: a beat of 60 ms grains, the decays (quieter half)
        // sorted by pitch into a rising run, glued into one glide.
        face("PLUCK STAIRS", p, Face {
            low: 0.25, high: 0.8, sort: 2.0, grain: 60.0, window: 2.0, streak: 0.6, glue: 1.0, mix: 0.8, ..INIT
        }),
        // Pad: a bar of long grains swelling to the middle and back,
        // the right channel shifted for a slow diagonal.
        face("PAD TIDE", p, Face {
            low: 0.2, high: 1.0, sort: 0.0, direction: 2.0, grain: 160.0, window: 4.0, angle: 0.6, ..INIT
        }),
        // Live: a short window around the playing, loudness rising.
        face("LIVE SWELL", p, Face { mode: 1.0, live: 200.0, grain: 20.0, low: 0.2, high: 0.95, ..INIT }),
        // Noise to tone: grains masked by brightness, sorted cleanest-last.
        face("NOISE TO TONE", p, Face { sort: 3.0, direction: 1.0, mask: 1.0, low: 0.2, high: 0.8, grain: 30.0, ..INIT }),
        // Scatter: random order inside the spans, a beat at a time.
        face("SCATTER", p, Face { direction: 3.0, grain: 25.0, streak: 0.3, ..INIT }),
    ]
}
