//! Alnico — a DI electric guitar and bass, physically modelled. **Start
//! here**: this file is the plugin's root; everything below is one
//! click away.
//!
//! ```text
//! lib.rs        ← you are here: the crate's map and its export
//! params.rs     every knob, with its forever-stable id
//! editor.rs     the face: a fretboard that lights where it is played
//! engine/       the ENGINE half
//!   mod.rs      `impl Plugin for Alnico`: the neck beside the output trim
//!   neck.rs     MIDI → the hand → strings → pickup → circuit, a sample
//!                 at a time (pluck, hammer, slide, mute, release, strum)
//!   voice.rs    one string's life: held keys, fret, glide, pending pick
//!   fretboard.rs the instruments as built (strings, scale, pickups,
//!                 coils) and the fretting hand
//!   string.rs   one string: a two-polarisation digital waveguide
//!   pickup.rs   the magnetic pickup and its L–R–C circuit
//! tests/        the shared checks, the face, the controllers, and THE
//!                 LAWS (tests/properties.rs); tests/listen.rs renders the
//!                 audition phrases
//! ```
//!
//! The name is the magnet: Alnico (aluminium–nickel–cobalt) is what a
//! pickup's pole pieces are made of, the part that turns a vibrating
//! steel string into the voltage a DI records. The output is that
//! voltage — dry, no amp and no cabinet — meant for Anvil or Halo and
//! Tolex, or Replica.

mod editor;
mod engine;
mod params;

pub use engine::{build_of, Alnico, AlnicoTaps, Build, Circuit, BASS4, BASS5, GUITAR};
pub use params::{AlnicoParams, Attack, Coil, Instrument, Legato, Position, Tuning};

// The class ids are FOREVER (saved sessions key on them).
stave::export!(Alnico, vst3_class_ids: {
    component: [0x63188015, 0x006256FD, 0x2328F23A, 0xDFDC95BF],
    controller: [0x42EC9CDF, 0x0628F290, 0x4AD8878A, 0x70737CD8],
});
