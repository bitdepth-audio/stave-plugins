//! Stave Ballast — a psychoacoustic bass enhancer. The low band below
//! FREQ is split off with a phase-coherent crossover; its 2nd–5th
//! harmonics are generated (as powers of its analytic signal, so their
//! balance never depends on level) and filtered to sit between FREQ and
//! 5 × FREQ; the ear hears the missing fundamental from them, so the
//! bass reads on speakers that cannot play it and in mixes where it is
//! masked. ORIGINAL turns the low band itself down for headroom.
//! **Start here**: this file is the plugin's root.
//!
//! ```text
//! lib.rs      ← you are here: the crate's map and its export
//! params.rs   every knob, with its forever-stable id
//! presets.rs  factory presets
//! editor.rs   the face: the harmonic ladder and the controls
//! engine/     the ENGINE half:
//!   mod.rs              the spine: `impl Plugin for Ballast`
//!   crossover.rs        Split — the LR8 crossover at FREQ
//!   harmonics.rs        Generator — the harmonics, and why this curve
//!   harmonic_filter.rs  HarmonicFilter — above FREQ, under 5 × FREQ
//!   telemetry.rs        BallastTaps, Ladder — the meters
//! tests/      the shared checks + THE PROPERTIES (properties.rs), the
//!             generator measured against its alternatives
//!             (generator_choice.rs), the audition bench (listen.rs)
//! ```

mod editor;
mod engine;
mod params;
mod presets;

pub use engine::{intensity_gain, Ballast, BallastTaps};
/// For the generator's measured comparison against its alternatives
/// (tests/generator_choice.rs).
#[doc(hidden)]
pub use engine::{weights, Generator};
pub use params::{BallastParameters, ORIGINAL_FLOOR_DB};

// The class ids are FOREVER (saved sessions key on them); they are
// pinned in conformance/tests/identity.rs.
stave::export!(Ballast, vst3_class_ids: {
    component: [0xE4AA46FE, 0xCA6C6C9E, 0xFC25F858, 0x2D1FE085],
    controller: [0xA1D15FAD, 0x6FDC83B1, 0x77CB7E61, 0x395D5E61],
});
