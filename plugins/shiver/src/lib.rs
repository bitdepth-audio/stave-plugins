//! Shiver — a tremolo with seven ways to move the sound: a clean VCA
//! (with an optional photocell's lag), a tube power amp's bias, the
//! brownface harmonic split, an equal-power auto-pan, and three
//! stranger ones: a rising multiband spiral, a stepped 16-step chop, and
//! a tape warble that bends the pitch with the level. Free or locked to
//! the host's tempo and bar. At DEPTH 0 (any mode but BIAS, which
//! colours by design) the input passes bit-exact.
//! **Start here**: this file is the plugin's root.
//!
//! ```text
//! lib.rs      ← you are here: the crate's map and its export
//! params.rs   every control, with its forever-stable id
//! presets.rs  factory presets (INIT first: the face's "Start over")
//! editor/     the face:
//!   mod.rs        theme, colours, the layout
//!   stage.rs      the main view: readout, live wave, mode buttons, RATE, DEPTH
//!   strip.rs      the fine-tuning strip
//! engine/     the ENGINE half:
//!   mod.rs        the spine: `impl Plugin for Shiver`
//!   clock.rs      Clock — the host's beat, or free
//!   wave.rs       the wave's shapes, LEAN, SWING, CHOP's pattern
//!   modes.rs      Modes — the seven modes, one frame at a time
//!   photocell.rs  Photocell — OPTICAL's lamp and cell
//!   tube.rs       Tube — BIAS's EL84 push-pull pair
//!   bands.rs      Harmonic, Spiral — the band splits
//!   warble.rs     Warble — WARBLE's tape
//!   feed.rs       ShiverTaps, Feed — the rate, the level, the traces
//! tests/      the shared checks + THE PROPERTIES (properties.rs)
//! ```

mod editor;
mod engine;
mod params;
mod presets;

pub use editor::say;
pub use engine::wave::{PATTERN, EDGE_S};
pub use engine::{Shiver, ShiverTaps, CENTS, POINTS, TRACES};
pub use params::{Direction, Division, Mode, ShiverParams, DIVISIONS, DIVISION_BEATS, MODES};

// The class ids are FOREVER (saved sessions key on them); they are
// pinned in conformance/tests/identity.rs.
stave::export!(Shiver, vst3_class_ids: {
    component: [0xD3C0C8FE, 0xB30F6E45, 0x87ABFC55, 0x0C42E3BC],
    controller: [0x6AA3AC9A, 0xD7D1BFFB, 0x1AAC85BC, 0x88EE8D99],
});
