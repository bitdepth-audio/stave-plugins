//! Stave Undertow — a pitch-tracking sub that is the input itself, not
//! a synth under it. A YIN tracker finds the fundamental and steers a
//! band onto it; the band, read as a rotating phasor, gives the
//! fundamental's own envelope and phase at every sample, and the sub is
//! that phase DIVIDED: an octave down is the same rotation at half the
//! rate. It follows bends, vibrato, slides and the pick's attack with
//! no latency, and stops the instant the note does. Intervals are exact
//! ratios of the input's phase (1/4, 1/3, 1/2, 2/3, 1, 3/2, 2), so they
//! never beat. A 12AX7 lends the sub harmonics a small speaker can
//! play; ROOT is an EQ bell that follows the note; GROWL a tuned,
//! driven resonator in parallel.
//! **Start here**: this file is the plugin's root.
//!
//! ```text
//! lib.rs      ← you are here: the crate's map and its export
//! params.rs   every knob, with its forever-stable id
//! presets.rs  factory presets
//! editor.rs   the face: the sonar window and the controls
//! engine/     the ENGINE half:
//!   mod.rs        the spine: `impl Plugin for Undertow`
//!   tracker.rs    Tracker — YIN on a decimated copy: what note is it
//!   sub.rs        Sub — the comb and band on the note, its phase divided, the tube
//!   tone.rs       Root, Growl, Floor — the note-following EQ, resonator, high-pass
//!   telemetry.rs  UndertowTaps, Sonar — the note, and the scope's capture
//! tests/      the shared checks + THE PROPERTIES (properties.rs)
//! ```

mod editor;
mod engine;
mod params;
mod presets;

pub use engine::{Undertow, UndertowTaps, SCOPE_RATE};
pub use params::{UndertowParams, INTERVAL_RATIOS};

// The class ids are FOREVER (saved sessions key on them); they are
// pinned in conformance/tests/identity.rs.
stave::export!(Undertow, vst3_class_ids: {
    component: [0x3CFFB5E1, 0x1AFB15B5, 0x28451D5F, 0xACC978B1],
    controller: [0x508DB483, 0x089E41B2, 0x6C629072, 0x3FB87A64],
});
