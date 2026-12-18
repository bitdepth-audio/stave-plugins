//! White-box analogue drum-machine circuits: bridged-T damped resonators,
//! six-oscillator CMOS metallic networks, and multi-pulse RC clap bursts.

mod bridged_t;
mod clap_burst;
mod six_osc;

pub use bridged_t::{BridgedT, BridgedTSpec};
pub use clap_burst::{BurstClap, BurstClapSpec};
pub use six_osc::{SixOscMetal, SixOscSpec};
