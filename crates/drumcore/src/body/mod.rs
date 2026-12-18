//! Vibrating bodies, built from the primitives: what a stick strikes.

mod cymbal;
mod membrane;
mod wires;

pub use cymbal::{Cymbal, CymbalSpec};
pub use membrane::{Extra, Membrane, MembraneSpec};
pub use wires::{Wires, WiresSpec};
