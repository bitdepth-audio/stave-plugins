//! Bitdepth Fracture — a formant choir synth: eight voices of detuned
//! saws over a sub sine, sung through a two-formant vowel filter
//! (A → E → I → O → U), then chopped by a stutter gate, thickened by an
//! octave shimmer and a wavefolder, and thrown across the stereo field
//! by a ping-pong scatter. **Start here**: this file is the plugin's
//! root; everything below is one click away.
//!
//! ```text
//! lib.rs      ← you are here: the crate's map and its export
//! params.rs   every knob, with its forever-stable id
//! presets.rs  factory presets
//! editor/     the face: VOWEL with its formant screen, GLITCH, VOICE,
//!               COLOUR, OUTPUT (see editor/mod.rs)
//! engine/     the ENGINE half (see engine/mod.rs for its map)
//! tests/      the shared checks, the face, the controllers and THE
//!               PROPERTIES (tests/properties.rs)
//! ```

mod editor;
mod engine;
mod params;
mod presets;

pub use engine::{damping, formants, gate_shape, response, Fracture, FractureTaps, LETTERS};
pub use params::FractureParams;

// The class ids are FOREVER (saved sessions key on them).
stave::export!(Fracture, vst3_class_ids: {
    component: [0xFF8F5727, 0x08527AB6, 0xDCEDD334, 0x0FBD8A40],
    controller: [0x73B93653, 0x8690B28C, 0x7EC27B12, 0xA2186657],
});
