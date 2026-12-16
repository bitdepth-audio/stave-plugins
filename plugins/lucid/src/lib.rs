//! Lucid — an automatic, perception-driven mastering EQ. A model of the
//! ear listens to the mix (loudness through ISO 226, masking spread along
//! the Bark axis) and finds which bands are covered by the others and
//! which stand out; RECOVER raises the first, TAME lowers the second.
//! The curve is realized with zero latency by forty bells on the ERB
//! scale, designed by least squares so the response tracks it.
//! **Start here**: this file is the plugin's root.
//!
//! ```text
//! lib.rs        ← you are here: the crate's map and its export
//! params.rs     every control, with its forever-stable id
//! bands.rs      the band layout, the bell, ISO 226 — engine and face alike
//! feed.rs       what the engine publishes for the face, and where
//! presets.rs    factory presets
//! editor/       the face:
//!   mod.rs        theme, colours, the layout
//!   display.rs    the curve over the live spectrum, focus handles, words
//!   controls.rs   the big dials, value bars and buttons
//!   words.rs      the curve in plain words
//! engine/       the ENGINE half:
//!   mod.rs        the spine: `impl Plugin for Lucid`
//!   analysis.rs   Analysis — the mid's spectrum into band powers
//!   model.rs      Model — the ear, and the curve it asks for
//!   solver.rs     Solver — the curve to the bells' gains (least squares)
//!   cascade.rs    Cascade — the forty bells
//!   level.rs      LevelMatch — the loudness the curve adds, taken back
//! tests/        the shared checks + THE PROPERTIES (properties.rs)
//! ```

pub mod bands;
mod editor;
mod engine;
pub mod feed;
mod params;
mod presets;

pub use editor::words::describe;
pub use engine::Lucid;
pub use params::LucidParams;

// The class ids are FOREVER (saved sessions key on them); they are
// pinned in conformance/tests/identity.rs.
stave::export!(Lucid, vst3_class_ids: {
    component: [0xD631C9DE, 0xA3288A1E, 0x56E84634, 0x4EB500FF],
    controller: [0x18D83639, 0x215BF7C4, 0x9742CF1F, 0x9BA10995],
});
