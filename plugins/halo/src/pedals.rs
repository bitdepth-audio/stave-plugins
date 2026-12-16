//! The two pedals in front of the head, in signal order:
//!
//! ```text
//! pedals/still.rs  STILL: an opto studio compressor (a T4-style cell, LA-2A-like)
//! pedals/drift.rs  DRIFT: a bucket-brigade chorus (MN3007, NE570, CE-2-like)
//! ```
//!
//! A clean head shows everything in front of it, so these are the two
//! pedals that make a clean amp sound finished: an optical compressor
//! that evens the picking without touching the attack's shape (the
//! cell's attack slows as it lights), and the analog chorus a clean
//! amp has worn since 1979. Both are stave-dsp's circuits (its
//! `OptoCompressor` and `BucketBrigade`), each switched by its own
//! footswitch; off, a pedal is out of the path (bit-identical).

mod drift;
mod still;

pub use drift::Drift;
pub use still::Still;
