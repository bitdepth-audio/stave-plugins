//! Stave Replica — your hardware, captured. Runs neural models of
//! amps, preamps, pedals and processors (trained from captures by
//! `replica-train`, in the stave repo's tools/, or any Neural Amp
//! Modeler `.nam` file) and loads impulse responses of cabinets and
//! rooms, in one chain: INPUT drive → MODEL → IR → MIX → OUTPUT.
//! **Start here**: this file is the plugin's root.
//!
//! ```text
//! lib.rs      ← you are here: the crate's map and its export
//! params.rs   every knob and both file choosers, with forever-stable ids
//! presets.rs  factory presets
//! engine/     the ENGINE half (audio thread):
//!   mod.rs          the spine: `impl Plugin for Replica`
//!   model.rs        ModelStage — the network, per channel
//!   convolution.rs  IrStage — the partitioned convolver
//!   swap.rs         Exchange, Fader — lock-free hand-over, crossfades
//!   telemetry.rs    ReplicaTaps — what sounds, the meters
//! library/    the LIBRARY half (off the audio thread):
//!   mod.rs          Shared, Status, the session's extra state
//!   catalog.rs      the captures folder, listed for the dropdowns
//!   loader.rs       the loader thread
//!   model_file.rs   .replica.json / .nam → network
//!   ir_file.rs      .wav → impulse response
//!   wav.rs, json.rs the readers
//! editor/     the face: the choosers, the screen, the controls
//! tests/      the shared checks, THE PROPERTIES (properties.rs), the
//!             golden inference (golden.rs), convolution against direct
//!             form (convolution.rs), swaps and state (swap.rs), the
//!             render bench (listen.rs)
//! ```
//!
//! The model file format: docs/replica-model-format.md in the stave repo.

mod editor;
mod engine;
mod library;
mod params;
mod presets;

pub use engine::{IrPayload, ModelPayload, Replica, ReplicaTaps};
pub use library::catalog;
pub use library::json::Json;
pub use library::{host_chunk, ir_file, model_file, IrInfo, ModelInfo, Request, Status};
pub use params::{ReplicaParameters, Slot, SLOTS};

// The class ids are FOREVER (saved sessions key on them); they are
// pinned in conformance/tests/identity.rs.
stave::export!(Replica, vst3_class_ids: {
    component: [0x8D8E8317, 0xC6679C79, 0x4FAE9B0A, 0x3FF8CFF5],
    controller: [0xBB0499C0, 0xBE8715DB, 0x33441D80, 0x9114493F],
});
