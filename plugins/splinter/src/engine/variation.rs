//! Seeded micro-variation: what makes the same take, struck twice, two
//! strokes. Each axis is small enough to read as the player, not as an
//! effect, and every one is a pure function of the hit's seed.

use super::seed::{bipolar, stream, unit};

/// How one hit departs from the recorded take.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Variation {
    /// Pitch, cents.
    pub cents: f32,
    /// Onset delay, seconds (never early: the host's timing is the grid).
    pub onset_s: f32,
    /// High-shelf tilt above ~2 kHz, dB (a slightly different stick angle).
    pub tilt_db: f32,
    /// Ring-time factor applied to the decay control (1 = as set).
    pub decay: f32,
    /// Level, dB.
    pub gain_db: f32,
}

impl Variation {
    /// The bounds at full depth.
    pub const MAX_CENTS: f32 = 4.0;
    pub const MAX_ONSET_S: f32 = 0.0012;
    pub const MAX_TILT_DB: f32 = 1.5;
    pub const MAX_DECAY: f32 = 0.1;
    pub const MAX_GAIN_DB: f32 = 0.6;

    /// No variation at all.
    pub const NONE: Self = Self {
        cents: 0.0,
        onset_s: 0.0,
        tilt_db: 0.0,
        decay: 1.0,
        gain_db: 0.0,
    };

    /// The variation of the hit with `seed`, scaled by `depth` (0..=1).
    pub fn of(seed: u32, depth: f32) -> Self {
        let depth = depth.clamp(0.0, 1.0);
        Self {
            cents: Self::MAX_CENTS * depth * bipolar(stream(seed, 0x0001_C3E7)),
            onset_s: Self::MAX_ONSET_S * depth * unit(stream(seed, 0x0002_0E5E)),
            tilt_db: Self::MAX_TILT_DB * depth * bipolar(stream(seed, 0x0003_7117)),
            decay: 1.0 + Self::MAX_DECAY * depth * bipolar(stream(seed, 0x0004_DECA)),
            gain_db: Self::MAX_GAIN_DB * depth * bipolar(stream(seed, 0x0005_6A1E)),
        }
    }
}
