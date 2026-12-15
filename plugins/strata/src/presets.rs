//! Factory presets — each states the FULL face.

use stave::prelude::*;

use crate::params::StrataParams;

struct Face {
    state: f64,
    gain: f64,
    voltage: f64,
    bass: f64,
    treble: f64,
    volume: f64,
    mix: f64,
    bias: f64,
}

const INIT: Face = Face { state: 0.0, gain: 0.6, voltage: 9.0, bass: 0.0, treble: 0.0, volume: 0.0, mix: 1.0, bias: 0.0 };

fn face(name: &'static str, p: &StrataParams, f: Face) -> Preset {
    Preset::from_pairs(
        name,
        &[
            (p.state.id(), f.state),
            (p.gain.id(), f.gain),
            (p.voltage.id(), f.voltage),
            (p.bass.id(), f.bass),
            (p.treble.id(), f.treble),
            (p.volume.id(), f.volume),
            (p.mix.id(), f.mix),
            (p.bias.id(), f.bias),
            (p.output.id(), 0.0),
            // Quality is the user's machine choice; presets leave it at
            // the defaults so loading one never changes CPU load silently.
            (p.adaa.id(), 1.0),
            (p.oversampling.id(), 2.0),
            (p.filter.id(), 0.0),
        ],
    )
}

pub fn presets(p: &StrataParams) -> Vec<Preset> {
    vec![
        face("INIT", p, INIT),
        // Classic rock lead: state I a little past noon, treble trimmed.
        face("ROUND LEAD", p, Face { gain: 0.7, treble: -2.0, bass: 1.5, ..INIT }),
        // Stoner rhythm: state II with the floor lifted and the top tamed.
        face("LOW AND SLOW", p, Face { state: 1.0, gain: 0.8, bass: 3.0, treble: -3.0, ..INIT }),
        // Germanium that cleans up with your picking hand.
        face("GERMANIUM BLOOM", p, Face { state: 2.0, gain: 0.45, voltage: 9.0, ..INIT }),
        // A dying battery: III starved to sputter.
        face("DEAD BATTERY", p, Face { state: 2.0, gain: 0.7, voltage: 4.2, bass: 2.0, ..INIT }),
        // LED clipping, dark and open: synths and keys.
        face("LED VELVET", p, Face { state: 3.0, gain: 0.55, voltage: 12.0, treble: 2.0, ..INIT }),
        // Everything up, wide-open supply.
        face("RIOT 18V", p, Face { state: 4.0, gain: 0.85, voltage: 18.0, bass: 2.0, treble: 1.0, ..INIT }),
        // Parallel drum smash: V blended under the kit.
        face("DRUM GRIT", p, Face { state: 4.0, gain: 0.6, mix: 0.35, bass: -3.0, treble: 3.0, ..INIT }),
        // Bass fuzz kept tight underneath by MIX.
        face("BASS FUZZ", p, Face { state: 1.0, gain: 0.65, mix: 0.55, treble: 2.0, ..INIT }),
        // Velcro gate: V at the bottom of the supply.
        face("VELCRO", p, Face { state: 4.0, gain: 0.9, voltage: 3.4, bias: -0.2, ..INIT }),
    ]
}
