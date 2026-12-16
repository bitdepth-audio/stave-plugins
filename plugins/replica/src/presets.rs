//! Replica's factory presets: ways to sit a capture in a mix. They set
//! the drive, the response mix and the master, never the files.

use stave::prelude::*;

use crate::params::ReplicaParameters;

pub fn presets(p: &ReplicaParameters) -> Vec<Preset> {
    // (input dB, ir mix, mix, output dB).
    let preset = |name, v: [f64; 4]| {
        Preset::from_pairs(
            name,
            &[
                (p.input.id(), v[0]),
                (p.ir_mix.id(), v[1]),
                (p.mix.id(), v[2]),
                (p.output.id(), v[3]),
                (p.model_on.id(), 1.0),
                (p.ir_on.id(), 1.0),
            ],
        )
    };
    vec![
        // The capture as it was made: the send level in, the return out.
        preset("As Captured", [0.0, 1.0, 1.0, 0.0]),
        // Hit it harder than the capture did (a hot pickup, a boost).
        preset("Pushed", [9.0, 1.0, 1.0, -6.0]),
        // Back the drive off (single coils, a cleaner edge).
        preset("Gentle", [-9.0, 1.0, 1.0, 4.0]),
        // Parallel: the device under the dry signal (a preamp or a
        // compressor on a bus).
        preset("Parallel", [0.0, 1.0, 0.5, 0.0]),
        // Half the room: the response blended under the model.
        preset("Room Blend", [0.0, 0.35, 1.0, 0.0]),
    ]
}
