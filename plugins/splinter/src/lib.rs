//! Stave Splinter — a sampled drum instrument made only of the stick hits
//! that are not straight head hits: rimshots, cross-sticks, rim-only
//! clicks, shells, hoops, hardware, stick on stick, stick shots, buzzes,
//! cymbals struck with the stick's shoulder, a ride bell. **Start
//! here**: this file is the crate's map.
//!
//! ```text
//! lib.rs       ← you are here: the map and the export
//! kit.rs       the twenty-three articulations, their bodies, chokes, MIDI map
//! params.rs    every knob, with its forever-stable id
//! plugin.rs    `impl Plugin for Splinter`: notes → hits, params → voicing,
//!                the kit bus (tone, room, output)
//! library.rs   the bundled samples, decoded once and shared; load errors
//! editor.rs    the face, a pure function of params (+ the load status)
//! engine/      the sampled drum voice, shaped as docs/drums/design.md's
//!                hit model so it lifts into drumcore unchanged
//! samples/     manifest.csv (one row per one-shot: license, sha256,
//!                checked by build.rs), origins.csv (every source file at
//!                a pinned commit, with its sha256), CREDITS.md; the WAVs
//!                themselves are not in git: scripts/splinter-samples.sh
//!                rebuilds them, bit for bit
//! tools/       samples.py: fetch the sources, build the one-shots
//! ```

mod editor;
pub mod engine;
pub mod kit;
pub mod library;
mod params;
mod plugin;

pub use editor::STRIP_PAGES;
pub use params::{ArticulationParams, SplinterParams, STRIP_NAMES};
pub use plugin::{Splinter, SplinterTaps, VOICES};

// The class ids are FOREVER (saved sessions key on them); they are pinned
// in conformance/tests/identity.rs.
stave::export!(Splinter, vst3_class_ids: {
    component: [0xF66D951F, 0x57727156, 0x57B1F81A, 0x724A1F1B],
    controller: [0x5FBB4C65, 0xA37DCDD7, 0x75AB3DD7, 0xE17AA17E],
});
