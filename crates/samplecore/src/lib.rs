//! samplecore: Bitdepth's one sample-playback engine (docs/sampler/design.md).
//! Splinter, Mosaic and Quiver play through it, and the drum products
//! (docs/drums/design.md) build on it. Drums trigger it with the hit model
//! `(piece, articulation, velocity, position, seed)`; melodic instruments
//! with notes. Nothing here knows any product's articulations, keys or
//! params.
//!
//! ```text
//! hit.rs          Hit (drums), Note (melodic), NoteTag (what note-offs find)
//! seed.rs         a trigger's seed, split into independent streams
//! round_robin.rs  take choice: never-repeat, sequence, random ranges
//! variation.rs    seeded micro-variation (pitch, onset, tilt, decay, gain)
//! velocity.rs     velocity → layers (drums), crossfades and curves (zones)
//! sample.rs       Sample: decoded mono or stereo frames
//! interp.rs       the interpolator every read goes through
//! wav.rs          WAV decoding, off the audio thread
//! instrument.rs   Instrument: samples, zones, slots, articulations; build()
//! envelope.rs     Ahdsr: a melodic zone's amp and filter envelopes
//! voice.rs        SampleVoice: one drum hit or one zone sounding
//! pool.rs         Pool: the voices, steals, chokes, note-offs, the pedal
//! sfz/            SFZ, the interchange format: the subset in, refusals out
//! state.rs        what a sampler saves: SFZ text and its samples' fingerprints
//! streaming.rs    disk streaming: per-voice rings, one streamer thread
//! synthetic.rs    a library whose every frame is checkable (tests, examples)
//! ```
//!
//! Realtime contract: an [`Instrument`] is built and shared (`Arc`) before
//! the audio thread sees it; [`Pool`] allocates only in `new`; triggers,
//! note-offs, `tick` and the setters are allocation-, lock- and
//! syscall-free.

mod envelope;
mod hit;
mod instrument;
pub mod interp;
mod pool;
mod round_robin;
mod sample;
mod seed;
pub mod sfz;
pub mod state;
pub mod streaming;
pub mod synthetic;
mod variation;
mod velocity;
mod voice;
pub mod wav;

pub use envelope::{Ahdsr, Envelope, MIN_RELEASE_S, SILENT};
pub use hit::{Hit, Note, NoteTag};
pub use instrument::{
    Amp, ArticulationSpec, Articulation, BuildError, FilterKind, Instrument, KitArticulation, Layering, Loop, Off, Slot,
    Trigger, Zone, ZoneFilter, KIT_CHOKE_S,
};
pub use pool::Pool;
pub use round_robin::{random_take, RoundRobin, RrMode};
pub use sample::{read_frames, Sample, Span};
pub use seed::{bipolar, stream, unit};
pub use variation::Variation;
pub use velocity::{layer_mix, LayerMix, VelCurve, VelXfade};
pub use voice::{decay_tau_s, SampleVoice, Shape, Voicing, ZoneStart};
