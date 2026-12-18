//! Primitives: each one concept, characterised by its own tests.

mod adaa;
pub mod bessel;
pub mod contact;
mod delay;
mod follower;
mod mode_bank;
mod noise;
mod svf;

pub use adaa::Tanh1;
pub use contact::Contact;
pub use delay::Delay;
pub use follower::{coef, Follower};
pub use mode_bank::{Mode, ModeBank, T60_LN};
pub use noise::Noise;
pub use svf::{Svf, Taps as SvfTaps};
