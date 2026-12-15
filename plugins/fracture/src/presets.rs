//! Factory presets — each states the FULL face, so loading one never
//! inherits a stray setting.

use stave::prelude::*;

use crate::params::FractureParams;

struct Face {
    vowel: f64,
    focus: f64,
    stutter: f64,
    rate: f64,
    edge: f64,
    shimmer: f64,
    drive: f64,
    scatter: f64,
    attack: f64,
    release: f64,
    detune: f64,
    sub: f64,
}

const INIT: Face = Face {
    vowel: 0.25,
    focus: 0.5,
    stutter: 0.35,
    rate: 8.0,
    edge: 0.3,
    shimmer: 0.4,
    drive: 0.2,
    scatter: 0.35,
    attack: 8.0,
    release: 350.0,
    detune: 0.35,
    sub: 0.5,
};

fn face(name: &'static str, p: &FractureParams, f: Face) -> Preset {
    Preset::from_pairs(
        name,
        &[
            (p.vowel.id(), f.vowel),
            (p.focus.id(), f.focus),
            (p.stutter.id(), f.stutter),
            (p.rate.id(), f.rate),
            (p.edge.id(), f.edge),
            (p.shimmer.id(), f.shimmer),
            (p.drive.id(), f.drive),
            (p.scatter.id(), f.scatter),
            (p.attack.id(), f.attack),
            (p.release.id(), f.release),
            (p.detune.id(), f.detune),
            (p.sub.id(), f.sub),
            (p.output.id(), 0.0),
        ],
    )
}

pub fn presets(p: &FractureParams) -> Vec<Preset> {
    vec![
        face("INIT", p, INIT),
        // A slow, open choir: no chop, a long swell, echoes behind it.
        face("CATHEDRAL", p, Face { vowel: 0.05, focus: 0.65, stutter: 0.0, shimmer: 0.6, drive: 0.0, scatter: 0.55, attack: 600.0, release: 2200.0, detune: 0.55, sub: 0.35, ..INIT }),
        // Tight, hard sixteenth-ish chops on a bright E.
        face("GLITCH CHOIR", p, Face { vowel: 0.25, focus: 0.7, stutter: 0.9, rate: 12.0, edge: 0.85, shimmer: 0.3, scatter: 0.4, ..INIT }),
        // A sung bass: dark U, heavy sub, folded.
        face("OOH BASS", p, Face { vowel: 0.95, focus: 0.45, stutter: 0.0, shimmer: 0.0, drive: 0.55, scatter: 0.0, release: 120.0, detune: 0.15, sub: 0.9, ..INIT }),
        // A narrow, whistling I with a slow tremolo and wide echoes.
        face("GLASS VOWEL", p, Face { vowel: 0.5, focus: 0.95, stutter: 0.45, rate: 2.5, edge: 0.0, shimmer: 0.75, drive: 0.0, scatter: 0.6, attack: 40.0, release: 900.0, ..INIT }),
        // Everything up: folded, chopped hard and fast, thrown wide.
        face("SHATTER", p, Face { vowel: 0.7, focus: 0.6, stutter: 1.0, rate: 18.0, edge: 1.0, shimmer: 0.8, drive: 0.85, scatter: 0.7, detune: 0.6, ..INIT }),
        // Soft pad pulsing in half time under a mix.
        face("BREATH PULSE", p, Face { vowel: 0.75, focus: 0.3, stutter: 0.6, rate: 1.5, edge: 0.15, shimmer: 0.2, drive: 0.1, scatter: 0.3, attack: 250.0, release: 1400.0, detune: 0.45, ..INIT }),
        // A plucky formant lead: fast attack, short release, no chop.
        face("VOX LEAD", p, Face { vowel: 0.15, focus: 0.75, stutter: 0.0, shimmer: 0.5, drive: 0.35, scatter: 0.25, attack: 3.0, release: 180.0, detune: 0.25, sub: 0.3, ..INIT }),
    ]
}
