//! Bitdepth Timber — Bloom's full multi-paradigm drum engine (`drumcore`),
//! uniting white-box physical bodies (membranes, cymbal plates, snare wires,
//! Hertzian stick/beater contacts) and analogue drum circuits (bridged-T,
//! six-oscillator CMOS metal, multi-pulse RC clap) with gray-box
//! Wiener–Hammerstein saturation/bleed and black-box MLE neural transients.
//! **Start here**: this file is the plugin's root.
//!
//! ```text
//! lib.rs        ← you are here: the crate's map and its export
//! params.rs     every knob (MODEL, MICS, KIT, ROOM, GROOVE, TRACK, 10 piece strips)
//! presets.rs    eight factory kits (acoustic, booth, 808, 909, rock, jazz, hybrid)
//! plugin.rs     `impl Plugin for Timber`: notes, pressure, groove, tracker, stems
//! editor/       the face: amber on obsidian, kit screen + decks + strip pages
//! tests/        shared stave checks, face checks, expression, and properties
//! ```

mod editor;
mod params;
mod plugin;
mod presets;

pub use drumcore as engine;
pub use editor::STRIP_PAGES;
pub use params::{PieceParams, TimberParams, GROOVE_MODES, ROOM_SPACES, STRIP_NAMES};
pub use plugin::{Timber, TimberTaps, MULTI_OUT, STEMS, TRIGGER_IN};

// The class ids are FOREVER (saved sessions key on them); pinned in
// conformance/tests/identity.rs.
stave::export!(Timber, vst3_class_ids: {
    component: [0x714B3E20, 0x8D414C92, 0xA6F05E19, 0x3B82D401],
    controller: [0x714B3E20, 0x8D414C92, 0xA6F05E19, 0x3B82D402],
});
