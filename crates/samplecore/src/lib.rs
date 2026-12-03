//! samplecore: Bitdepth's one sample-playback engine (docs/sampler/design.md).
//! Splinter, Mosaic and Quiver play through it, and the drum products
//! (docs/drums/design.md) build on it. Drums trigger it with the hit model
//! `(piece, articulation, velocity, position, seed)`; nothing here knows any
//! product's articulations, keys or params.
//!
//! ```text
//! hit.rs          Hit: (piece, articulation, velocity, position, seed)
//! seed.rs         the hit's seed, split into independent streams
//! round_robin.rs  take choice that never repeats immediately
//! variation.rs    seeded micro-variation (pitch, onset, tilt, decay, gain)
//! velocity.rs     velocity → crossfaded layer pair
//! sample.rs       Take / Layer / Articulation / SampleSet (decoded audio)
//! wav.rs          WAV decoding, off the audio thread
//! voice.rs        SampleVoice: one hit sounding
//! drums.rs        Drums: the voice pool, chokes and steals
//! ```
//!
//! Realtime contract: [`SampleSet`] is decoded and shared (`Arc`) before
//! the audio thread sees it; [`Drums`] allocates only in `new`; `trigger`,
//! `tick` and the voicing setters are allocation-, lock- and syscall-free.

mod drums;
mod hit;
mod round_robin;
mod sample;
mod seed;
mod variation;
mod velocity;
mod voice;
pub mod wav;

pub use drums::Drums;
pub use hit::Hit;
pub use round_robin::RoundRobin;
pub use sample::{Articulation, Layer, SampleSet, Take};
pub use seed::stream;
pub use variation::Variation;
pub use velocity::{layer_mix, LayerMix};
pub use voice::{SampleVoice, Voicing};
