//! Stave Contour — a dynamic EQ with resonance control. Eight band
//! slots (bells, shelves, cuts to 48 dB/oct, notches), each on the whole
//! image, one side, the mid or the side, each able to move its gain when
//! its own region gets loud; then a spectral suppressor that finds the
//! peaks standing out of their neighbourhood and pulls them down, only
//! as far and as long as they ring.
//! **Start here**: this file is the plugin's root.
//!
//! ```text
//! lib.rs        ← you are here: the crate's map and its export
//! params.rs     every knob, with its forever-stable id
//! response.rs   Shape: a band's filter, for the engine and the face alike
//! feed.rs       what the engine publishes for the face, and where
//! presets.rs    factory presets
//! editor.rs     the face: the spectrum, the band bar, the controls
//! view/         the face's parts:
//!   spectrum.rs   the spectrum: curves, nodes, analyzer, resonance
//!   bar.rs        the band bar: select, add, delete, display scale
//!   flat.rs       flat controls: a value bar, a segmented choice, a button
//! engine/       the ENGINE half:
//!   mod.rs        the spine: `impl Plugin for Contour`
//!   band.rs       Band — one slot's stages, dynamics and fades
//!   listen.rs     Listen — a band's solo
//!   resonance.rs  Resonance — the STFT suppressor, and the latency
//!   analyzer.rs   Analyzer — the face's spectra and feed
//! tests/        the shared checks + THE PROPERTIES (properties.rs)
//! ```

mod editor;
mod engine;
pub mod feed;
mod params;
mod presets;
pub mod response;
mod view;

pub use engine::{Contour, LATENCY};
pub use params::{ContourParams, BANDS};

// The class ids are FOREVER (saved sessions key on them): add them to
// conformance/tests/identity.rs.
stave::export!(Contour, vst3_class_ids: {
    component: [0x0B81CDA5, 0xE8ECD7E3, 0x2689B49F, 0x85AA59AC],
    controller: [0x4034A37D, 0x1456454E, 0x002D7124, 0x7E2A603D],
});
