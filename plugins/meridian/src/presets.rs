//! Factory presets — each states the FULL face (all but bypass). The
//! first, INIT, is the defaults: the face's "Start over" button lands on
//! it.

use stave::prelude::*;

use crate::params::MeridianParams;

struct Face {
    pan: f64,
    width: f64,
    /// 0 = 0 dB, 1 = −3, 2 = −4.5, 3 = −6.
    law: u32,
    balance: bool,
    time_pan: f64,
    mono_below: f64,
    swap: bool,
    flip_l: bool,
    flip_r: bool,
    output: f64,
    mono_check: bool,
}

const INIT: Face = Face {
    pan: 0.0,
    width: 1.0,
    law: 1,
    balance: false,
    time_pan: 0.0,
    mono_below: 0.0,
    swap: false,
    flip_l: false,
    flip_r: false,
    output: 0.0,
    mono_check: false,
};

fn face(name: &'static str, p: &MeridianParams, f: Face) -> Preset {
    let b = |on: bool| if on { 1.0 } else { 0.0 };
    Preset::from_pairs(
        name,
        &[
            (p.pan.id(), f.pan),
            (p.width.id(), f.width),
            (p.law.id(), f64::from(f.law)),
            (p.mode.id(), b(f.balance)),
            (p.time_pan.id(), f.time_pan),
            (p.mono_below.id(), f.mono_below),
            (p.swap.id(), b(f.swap)),
            (p.flip_l.id(), b(f.flip_l)),
            (p.flip_r.id(), b(f.flip_r)),
            (p.output.id(), f.output),
            (p.mono_check.id(), b(f.mono_check)),
        ],
    )
}

pub fn presets(p: &MeridianParams) -> Vec<Preset> {
    vec![
        // Untouched: in the middle, normal size.
        face("INIT", p, INIT),
        // A pad pushed past the speakers, its lows kept mono.
        face("WIDE PAD", p, Face { width: 1.6, mono_below: 120.0, ..INIT }),
        // The low end in the middle where a club system wants it.
        face("MONO BASS", p, Face { mono_below: 150.0, ..INIT }),
        // A stereo keys bed squeezed to the middle half.
        face("NARROW KEYS", p, Face { width: 0.5, ..INIT }),
        // A double-tracked part tucked left, a little early on the left.
        face("TUCKED LEFT", p, Face { pan: -0.6, width: 0.35, time_pan: 0.6, ..INIT }),
        // A mono source put to the right by time as much as by level.
        face("HAAS RIGHT", p, Face { pan: 0.4, width: 0.0, law: 3, time_pan: 1.2, ..INIT }),
        // A stereo mix nudged right, its image kept whole.
        face("BALANCE RIGHT", p, Face { pan: 0.25, balance: true, ..INIT }),
        // A mic that was wired backwards on the left.
        face("FIX LEFT POLARITY", p, Face { flip_l: true, ..INIT }),
        // Listen in mono: what a phone speaker hears.
        face("MONO CHECK", p, Face { mono_check: true, ..INIT }),
    ]
}
