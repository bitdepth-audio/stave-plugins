//! The face's feed: what the engine publishes on capture channel 0 and
//! where. Spectra and the resonance reduction are sampled at [`POINTS`]
//! log-spaced frequencies from 20 Hz to 20 kHz (the display's axis).
//!
//! ```text
//!   [PRE ×256][POST ×256][REDUCTION ×256][DYNAMICS ×8][RATE]
//! ```

use crate::params::BANDS;

/// Display points across 20 Hz – 20 kHz.
pub const POINTS: usize = 256;
pub const LOW_HZ: f64 = 20.0;
pub const HIGH_HZ: f64 = 20_000.0;

/// The input spectrum (dBFS of a sine).
pub const PRE: usize = 0;
/// The output spectrum.
pub const POST: usize = PRE + POINTS;
/// Resonance control's reduction now (dB, positive = cut).
pub const REDUCTION: usize = POST + POINTS;
/// Each band's dynamic gain offset now (dB).
pub const DYNAMICS: usize = REDUCTION + POINTS;
/// The sample rate the engine runs at.
pub const RATE: usize = DYNAMICS + BANDS;
/// The feed's length.
pub const LEN: usize = RATE + 1;

const _: () = assert!(LEN <= stave::telemetry::CAPTURE_LEN, "the feed must fit one capture channel");

/// The frequency of display point `p`.
pub fn point_hz(p: usize) -> f64 {
    LOW_HZ * (HIGH_HZ / LOW_HZ).powf(p as f64 / (POINTS - 1) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_points_span_the_axis() {
        assert_eq!(point_hz(0), LOW_HZ);
        assert!((point_hz(POINTS - 1) - HIGH_HZ).abs() < 1e-6);
    }
}
