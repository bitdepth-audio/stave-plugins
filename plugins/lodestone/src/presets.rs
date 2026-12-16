//! Factory presets — each states the FULL face, and each is trimmed to
//! the dry's level (the audition bench prints the match).

use stave::prelude::*;

use crate::params::LodestoneParams;

struct Face {
    magnet: f64,
    grid: f64,
    follow: f64,
    pull: f64,
    wobble: f64,
    drift: f64,
    mix: f64,
    /// The trim that level-matches the preset to the dry (dB, measured
    /// by the audition bench), so A/B is fair.
    trim: f64,
}

fn face(name: &'static str, p: &LodestoneParams, f: Face) -> Preset {
    Preset::from_pairs(
        name,
        &[
            (p.magnet.id(), f.magnet), (p.grid.id(), f.grid), (p.follow.id(), f.follow), (p.pull.id(), f.pull),
            (p.wobble.id(), f.wobble), (p.drift.id(), f.drift), (p.mix.id(), f.mix), (p.output.id(), f.trim),
        ],
    )
}

pub fn presets(p: &LodestoneParams) -> Vec<Preset> {
    vec![
        // The defaults: a fine field, the ball a little sticky.
        face("IRON FILINGS", p, Face {
            magnet: 0.6, grid: -24.0, follow: 0.5, pull: 6_000.0, wobble: 1.0, drift: 0.15, mix: 1.0, trim: 0.0,
        }),
        // Few big wells that follow the playing: every note a staircase.
        face("STAIRCASE", p, Face {
            magnet: 1.0, grid: -13.0, follow: 1.0, pull: 14_000.0, wobble: 0.6, drift: 0.0, mix: 1.0, trim: 0.0,
        }),
        // Stuck hard and damped: a fuzz that grabs and lets go.
        face("STICKY FUZZ", p, Face {
            magnet: 0.95, grid: -20.0, follow: 0.8, pull: 4_500.0, wobble: 0.7, drift: 0.1, mix: 1.0, trim: 1.0,
        }),
        // Light damping: every slip rings, a chirp on each step.
        face("RINGING SLIPS", p, Face {
            magnet: 0.85, grid: -22.0, follow: 0.7, pull: 2_600.0, wobble: 5.0, drift: 0.2, mix: 1.0, trim: -2.5,
        }),
        // A fixed field: quiet tails stick at zero, loud hits tear free.
        face("COMPASS GATE", p, Face {
            magnet: 1.0, grid: -34.0, follow: 0.0, pull: 9_000.0, wobble: 0.8, drift: 0.0, mix: 1.0, trim: 0.0,
        }),
        // Dull and corroded, the wells breathing.
        face("RUST", p, Face {
            magnet: 0.75, grid: -26.0, follow: 0.6, pull: 1_500.0, wobble: 2.0, drift: 0.7, mix: 1.0, trim: 0.0,
        }),
        // The wells swell and shrink, the channels out of step.
        face("POLE SHIFT", p, Face {
            magnet: 0.9, grid: -18.0, follow: 0.9, pull: 8_000.0, wobble: 1.5, drift: 1.0, mix: 1.0, trim: 0.0,
        }),
        // Grit tucked under the dry.
        face("UNDERCOAT", p, Face {
            magnet: 0.8, grid: -20.0, follow: 0.8, pull: 10_000.0, wobble: 1.0, drift: 0.2, mix: 0.4, trim: 0.0,
        }),
    ]
}
