//! Factory presets — each states the FULL face, and each is trimmed to
//! the dry's level (the audition bench prints the match).

use stave::prelude::*;

use crate::params::UndertowParams;

struct Face {
    sub: f64,
    /// INTERVAL's step: 0 −2 OCT, 1 −OCT−5TH, 2 −1 OCT, 3 −5TH, 4 ROOT,
    /// 5 +5TH, 6 +1 OCT.
    interval: f64,
    focus: f64,
    drive: f64,
    root: f64,
    width: f64,
    growl: f64,
    glide: f64,
    floor: f64,
    mix: f64,
    /// The trim that level-matches the preset to the dry (dB, measured
    /// by the audition bench), so A/B is fair.
    trim: f64,
}

fn face(name: &'static str, p: &UndertowParams, f: Face) -> Preset {
    Preset::from_pairs(
        name,
        &[
            (p.sub.id(), f.sub), (p.interval.id(), f.interval), (p.focus.id(), f.focus), (p.drive.id(), f.drive),
            (p.root.id(), f.root), (p.width.id(), f.width), (p.growl.id(), f.growl), (p.glide.id(), f.glide),
            (p.floor.id(), f.floor), (p.mix.id(), f.mix), (p.output.id(), f.trim),
        ],
    )
}

pub fn presets(p: &UndertowParams) -> Vec<Preset> {
    vec![
        // The defaults: a clean octave under the note, a touch of tube.
        face("OCTAVE UNDER", p, Face {
            sub: 0.8, interval: 2.0, focus: 0.4, drive: 0.15, root: 0.0, width: 1.4, growl: 0.0, glide: 12.0, floor: 22.0, mix: 1.0, trim: -1.0,
        }),
        // Two octaves down, clean and wide-open: the floor moves.
        face("SUBTERRANEAN", p, Face {
            sub: 1.0, interval: 0.0, focus: 0.6, drive: 0.0, root: 0.0, width: 1.4, growl: 0.0, glide: 20.0, floor: 16.0, mix: 1.0, trim: -1.5,
        }),
        // The note itself, pushed: a bassline that sings each note.
        face("FUNDAMENTAL", p, Face {
            sub: 0.35, interval: 2.0, focus: 0.4, drive: 0.1, root: 7.0, width: 1.0, growl: 0.0, glide: 8.0, floor: 28.0, mix: 1.0, trim: -5.0,
        }),
        // A driven octave down that a phone speaker still hears.
        face("SMALL SPEAKERS", p, Face {
            sub: 0.9, interval: 2.0, focus: 0.5, drive: 0.6, root: 3.0, width: 1.4, growl: 0.15, glide: 12.0, floor: 35.0, mix: 1.0, trim: -2.5,
        }),
        // Metal: tight focus, the growl on, the fundamental under the
        // guitars' fifths.
        face("DROP FLOOR", p, Face {
            sub: 0.6, interval: 2.0, focus: 0.75, drive: 0.4, root: 2.0, width: 2.0, growl: 0.45, glide: 5.0, floor: 32.0, mix: 1.0, trim: -2.0,
        }),
        // A fifth under the note: the power chord's missing root.
        face("POWER UNDER", p, Face {
            sub: 0.7, interval: 3.0, focus: 0.6, drive: 0.3, root: 0.0, width: 1.4, growl: 0.2, glide: 10.0, floor: 25.0, mix: 1.0, trim: -1.0,
        }),
        // A soft octave behind a voice.
        face("SHADOW VOCAL", p, Face {
            sub: 0.4, interval: 2.0, focus: 0.3, drive: 0.05, root: -2.0, width: 0.8, growl: 0.0, glide: 30.0, floor: 40.0, mix: 1.0, trim: 1.0,
        }),
        // The note an octave UP, from the same phase, through the tube.
        face("OCTAVE GHOST", p, Face {
            sub: 0.6, interval: 6.0, focus: 0.55, drive: 0.5, root: 0.0, width: 1.4, growl: 0.0, glide: 12.0, floor: 22.0, mix: 1.0, trim: -0.5,
        }),
    ]
}
