//! Bitdepth Strata — a five-state fuzz (Walrus Audio Eons-inspired):
//! two transistor stages and a diode pair per state, run oversampled
//! with exact-antiderivative ADAA on every nonlinearity, a VOLTAGE knob
//! that starves the supply into gated sputter, bias that drifts as the
//! coupling caps charge, and a supply that sags under load.
//! **Start here**: this file is the plugin's root.
//!
//! ```text
//! lib.rs      ← you are here: the crate's map and its export
//! params.rs   every knob, with its forever-stable id
//! presets.rs  factory presets
//! editor.rs   the face: amber on black, the live transfer
//! engine/     the ENGINE half (see engine/mod.rs for its map)
//! tests/      the shared checks + THE PROPERTIES (properties.rs)
//! ```

mod editor;
mod engine;
mod params;
mod presets;

pub use engine::{Strata, StrataTaps};
pub use params::StrataParams;

// The class ids are FOREVER (saved sessions key on them).
stave::export!(Strata, vst3_class_ids: {
    component: [0xEADC4E27, 0xBD88D9D6, 0x03D00AFA, 0x0D2A4804],
    controller: [0xE2F96287, 0x649D784A, 0x4CB3596D, 0x4DD931AB],
});
