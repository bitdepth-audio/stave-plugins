//! Ballast's stable host parameter table. Ids are FOREVER — pick once,
//! never reuse or renumber.
//!
//! ```text
//!   ┌ BALLAST grille ───────────────────────────────────────────────┐
//!   POWER/PRESETS  [harmonic ladder]  FREQ  INTENSITY  CHARACTER
//!   SOLO                              ORIGINAL   OUTPUT     BYPASS
//! ```

use stave::prelude::*;

/// ORIGINAL at or below this reads "-inf" and mutes the low band.
pub const ORIGINAL_FLOOR_DB: f64 = -60.0;

#[derive(Params)]
pub struct BallastParameters {
    /// Make-up trim after everything, ±12 dB.
    pub output: FloatParam,
    /// The framework gate owns click-free bypass.
    pub bypass: BoolParam,
    /// The split: the band below it feeds the harmonic generator, and
    /// the generated harmonics are high-passed here.
    pub frequency: FloatParam,
    /// How loud the harmonics are. 50 % is −6 dB re the low band they
    /// come from; 100 % is +6 dB (gain = 2·i², so 0 is exactly none).
    pub intensity: FloatParam,
    /// Even (warm: 2nd, 4th) ↔ odd (tight: 3rd, 5th), constant power.
    pub character: FloatParam,
    /// The low band's own level: turn it down to buy headroom on small
    /// speakers and let the harmonics carry the pitch.
    pub original: FloatParam,
    /// Listen to the generated harmonics alone.
    pub solo: BoolParam,
}

impl Default for BallastParameters {
    fn default() -> Self {
        Self {
            output: FloatParam::new(ParamId(1), "output", Range::linear(-12.0, 12.0))
                .unit(Unit::Db)
                .group("Output")
                .smooth(Smooth::ms(5.0)),
            bypass: BoolParam::bypass(ParamId(2), "bypass").group("Output"),
            frequency: FloatParam::new(ParamId(3), "freq", Range::log(40.0, 250.0))
                .default(90.0)
                .unit(Unit::Hz)
                .group("Harmonics")
                .smooth(Smooth::ms(30.0)),
            intensity: FloatParam::new(ParamId(4), "intensity", Range::linear(0.0, 1.0))
                .default(0.5)
                .unit(Unit::Percent)
                .group("Harmonics")
                .smooth(Smooth::ms(20.0)),
            character: FloatParam::new(ParamId(5), "character", Range::linear(0.0, 1.0))
                .default(0.35)
                .unit(Unit::Percent)
                .group("Harmonics")
                .smooth(Smooth::ms(20.0)),
            original: FloatParam::new(
                ParamId(6),
                "original",
                Range::skewed(ORIGINAL_FLOOR_DB, 0.0, -12.0),
            )
            .default(0.0)
            .unit(Unit::DbFloor(ORIGINAL_FLOOR_DB as i16))
            .group("Output")
            .smooth(Smooth::ms(20.0)),
            solo: BoolParam::new(ParamId(7), "solo", false).names("MIX", "SOLO").group("Harmonics"),
        }
    }
}
