//! The face's feed: what the engine publishes on capture channel 0 and
//! where. The spectrum is sampled at [`POINTS`] log-spaced frequencies
//! from 20 Hz to 20 kHz (the display's axis); the curve and the bells'
//! gains are per band.
//!
//! ```text
//!   [SPECTRUM ×256][GAINS ×40][CURVE ×40][RATE][GATED][MATCH][LEVEL]
//! ```

use crate::bands::BANDS;

/// Display points across 20 Hz – 20 kHz.
pub const POINTS: usize = 256;
pub const LOW_HZ: f64 = 20.0;
pub const HIGH_HZ: f64 = 20_000.0;

/// The input's spectrum (dBFS of a sine).
pub const SPECTRUM: usize = 0;
/// The bells' gains now (dB): the curve as it is realized.
pub const GAINS: usize = SPECTRUM + POINTS;
/// The curve now (dB at each band centre).
pub const CURVE: usize = GAINS + BANDS;
/// The sample rate the engine runs at.
pub const RATE: usize = CURVE + BANDS;
/// 1 while the input is too quiet to listen to (the curve holds).
pub const GATED: usize = RATE + 1;
/// LEVEL MATCH's gain now (dB).
pub const MATCH: usize = GATED + 1;
/// The input's weighted level (dBFS).
pub const LEVEL: usize = MATCH + 1;
/// The feed's length.
pub const LEN: usize = LEVEL + 1;

const _: () = assert!(LEN <= stave::telemetry::CAPTURE_LEN, "the feed must fit one capture channel");

/// The frequency of display point `p`.
pub fn point_hz(p: usize) -> f64 {
    LOW_HZ * (HIGH_HZ / LOW_HZ).powf(p as f64 / (POINTS - 1) as f64)
}
