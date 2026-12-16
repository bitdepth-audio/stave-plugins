//! Stave Lodestone — magnetic distortion. The wave is a ball on a
//! spring chasing the input over a floor of magnets: it sits in a well
//! while the input wanders less than the magnet can hold, then tears
//! free and slips to the next one, ringing as it lands. Slow waves come
//! out as staircases, quiet tails stick at zero, loud notes rip through
//! with grit; FOLLOW makes the wells scale with the playing so the
//! texture holds at any level. Not a waveshaper: what comes out depends
//! on where the ball has been.
//! **Start here**: this file is the plugin's root.
//!
//! ```text
//! lib.rs      ← you are here: the crate's map and its export
//! params.rs   every knob, with its forever-stable id
//! presets.rs  factory presets
//! editor.rs   the face: the field window and the controls
//! engine/     the ENGINE half:
//!   mod.rs        the spine: `impl Plugin for Lodestone`
//!   magnet.rs     Magnet — the ball, its spring and the wells
//!   scope.rs      LodestoneTaps, Scope — the wells, the stuck share, the capture
//! tests/      the shared checks + THE PROPERTIES (properties.rs)
//! ```

mod editor;
mod engine;
mod params;
mod presets;

pub use engine::{Lodestone, LodestoneTaps, LATENCY, SCOPE_RATE};
pub use params::LodestoneParams;

// The class ids are FOREVER (saved sessions key on them); they are
// pinned in conformance/tests/identity.rs.
stave::export!(Lodestone, vst3_class_ids: {
    component: [0x800B2556, 0x4D52146A, 0xC702FD2B, 0x6732C350],
    controller: [0xE36212FE, 0xFE38838B, 0xB8F955CA, 0xEA2A5F25],
});
