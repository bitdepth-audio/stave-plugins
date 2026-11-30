//! Ballast's factory presets, shown in the face's preset menu.

use stave::prelude::*;

use crate::params::BallastParameters;

pub fn presets(p: &BallastParameters) -> Vec<Preset> {
    // (freq Hz, intensity, character (odd), original dB, output dB).
    // OUTPUT trims each back to the dry's peak: harmonics add crest
    // (measured on the audition bench, tests/listen.rs).
    let preset = |name, v: [f64; 5]| {
        Preset::from_pairs(
            name,
            &[
                (p.frequency.id(), v[0]),
                (p.intensity.id(), v[1]),
                (p.character.id(), v[2]),
                (p.original.id(), v[3]),
                (p.output.id(), v[4]),
                (p.solo.id(), 0.0),
            ],
        )
    };
    vec![
        // The small-speaker trick: the low band pulled down for headroom,
        // the harmonics loud enough to carry the pitch on their own.
        preset("Laptop Speakers", [110.0, 0.8, 0.4, -6.0, -4.5]),
        // A long sub note: a low split so the boom itself stays clean,
        // warm (even) harmonics so it reads as weight, not buzz.
        preset("808 Weight", [70.0, 0.6, 0.25, 0.0, -3.0]),
        // The fundamental zone of a bass (E1–E2 at 41–82 Hz) and a little
        // growl on top.
        preset("Bass Guitar", [100.0, 0.45, 0.4, 0.0, -1.5]),
        // Odd harmonics on the kick's body: tight, the click left alone.
        preset("Kick Punch", [80.0, 0.55, 0.65, 0.0, -3.0]),
        // Barely there: the bass stays where it was, a mix just hears it.
        preset("Subtle Glue", [90.0, 0.25, 0.35, 0.0, 0.0]),
    ]
}
