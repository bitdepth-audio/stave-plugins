//! Stave Worldline — a time warp you draw. The plugin records the
//! recent past; the WORLDLINE says where in that past the playhead sits
//! at each of sixteen steps of a cycle. Hold a depth and the past plays
//! back late; let the depth grow and the playhead slows, stops, runs
//! backwards; jump and it stutters. Grains do the reading, and one knob
//! decides what a moving playhead means: DOPPLER at 0 is a time
//! stretch (pitch stays, a frozen playhead still sounds), at 100% it is
//! tape (speed is pitch, a stopped playhead is silent). FOLD writes the
//! output back into the past, so the line reads its own warps.
//! **Start here**: this file is the plugin's root; everything below is
//! one click away.
//!
//! ```text
//! lib.rs      ← you are here: the crate's map and its export
//! params.rs   every knob and step, with its forever-stable id
//! shape.rs    Shape, Trace — the steps and the line they make
//! presets.rs  factory presets: the classic shapes
//! editor.rs   the face: the worldline window and its controls
//! engine/     the ENGINE half:
//!   mod.rs        the spine: `impl Plugin for Worldline`
//!   clock.rs      Clock — where the cycle is
//!   grains.rs     History, Grains — the past, and the grains reading it
//!   telemetry.rs  WorldlineTaps — the running cursor
//! tests/      the shared checks + THE PROPERTIES (properties.rs)
//! ```

mod editor;
mod engine;
mod params;
mod presets;
pub mod shape;

pub use engine::{Worldline, WorldlineTaps};
pub use params::WorldlineParams;

// The class ids are FOREVER (saved sessions key on them); they are
// pinned in conformance/tests/identity.rs.
stave::export!(Worldline, vst3_class_ids: {
    component: [0x79A62045, 0xC16CB124, 0x75039BF2, 0x0F8D933A],
    controller: [0x3E75CE5A, 0x5F258723, 0x33CABB77, 0x181FC80F],
});
