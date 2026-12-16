//! Shiver's typed parameter table. Ids are FOREVER — pick once, never
//! reuse or renumber.
//!
//! ```text
//!   the stage: MODE (big buttons), RATE / SYNC / DIVISION, DEPTH
//!   strip:     SHAPE LEAN STEREO SWING │ BIAS THUMP OPTICAL │ CROSSOVER DIRECTION │ MIX OUTPUT BYPASS
//! ```

use stave::prelude::*;

param_enum! {
    /// What the wave moves: the volume (a clean VCA), a tube's bias,
    /// two tone bands in turn, the sound between the speakers, five
    /// bands in a rising spiral, a stepped rhythm, or volume and pitch.
    pub const MODES: Mode = ["AMPLITUDE", "BIAS", "HARMONIC", "PAN", "SPIRAL", "CHOP", "WARBLE"];
}

param_enum! {
    /// The synced cycle's length: a note value, dotted (D) or triplet (T).
    pub const DIVISIONS: Division = [
        "1/1", "1/2D", "1/2", "1/2T", "1/4D", "1/4", "1/4T", "1/8D", "1/8", "1/8T", "1/16D", "1/16", "1/16T", "1/32",
    ];
}

param_enum! {
    /// Which way the spiral turns: the throb climbs or falls through the bands.
    pub const DIRECTIONS: Direction = ["UP", "DOWN"];
}

/// Each division's cycle in quarter notes (beats), in [`DIVISIONS`] order.
pub const DIVISION_BEATS: [f64; 14] = [
    4.0,
    3.0,
    2.0,
    4.0 / 3.0,
    1.5,
    1.0,
    2.0 / 3.0,
    0.75,
    0.5,
    1.0 / 3.0,
    0.375,
    0.25,
    1.0 / 6.0,
    0.125,
];

/// Mode indices, in [`MODES`] order.
pub const AMPLITUDE: usize = 0;
pub const BIAS: usize = 1;
pub const HARMONIC: usize = 2;
pub const PAN: usize = 3;
pub const SPIRAL: usize = 4;
pub const CHOP: usize = 5;
pub const WARBLE: usize = 6;
pub const MODE_COUNT: usize = 7;

/// The free rate's range (Hz).
pub const RATE_MIN: f64 = 0.1;
pub const RATE_MAX: f64 = 20.0;

#[derive(Params)]
pub struct ShiverParams {
    /// Output trim.
    pub output: FloatParam,
    /// The framework gate owns click-free bypass.
    pub bypass: BoolParam,
    /// What the wave moves.
    pub mode: EnumParam<Mode>,
    /// The free rate (Hz), when SYNC is off.
    pub rate: FloatParam,
    /// Lock the cycle to the host's tempo and bar.
    pub sync: BoolParam,
    /// The synced cycle's length.
    pub division: EnumParam<Division>,
    /// How far the wave moves: 0 still, 100% all the way.
    pub depth: FloatParam,
    /// The wave's shape: 0 sine, 50% triangle, 100% square.
    pub shape: FloatParam,
    /// Where the dip falls in the cycle: −1 a fast drop and a slow
    /// swell back, +1 a slow fade and a snap back.
    pub lean: FloatParam,
    /// The right channel's wave runs this far (degrees) behind the left.
    pub stereo: FloatParam,
    /// Every second cycle late: 0 straight, 100% a triplet shuffle.
    pub swing: FloatParam,
    /// BIAS: how hard the power tubes are driven.
    pub bias: FloatParam,
    /// BIAS: how much of the bias wave leaks through as a thump.
    pub thump: FloatParam,
    /// AMPLITUDE: a photocell's lag (quick down, slow back up).
    pub optical: BoolParam,
    /// HARMONIC and SPIRAL: where the bands split (Hz).
    pub crossover: FloatParam,
    /// SPIRAL: the throb climbs (UP) or falls (DOWN).
    pub direction: EnumParam<Direction>,
    /// Dry and wet: 100% all effect.
    pub mix: FloatParam,
}

impl Default for ShiverParams {
    fn default() -> Self {
        Self {
            output: FloatParam::new(ParamId(1), "output", Range::linear(-24.0, 24.0))
                .default(0.0)
                .unit(Unit::Db)
                .group("Output")
                .smooth(Smooth::ms(5.0)),
            bypass: BoolParam::bypass(ParamId(2), "bypass").group("Output"),
            mode: EnumParam::new(ParamId(3), "mode", Mode(AMPLITUDE as u32)).group("Wave"),
            rate: FloatParam::new(ParamId(4), "rate", Range::skewed(RATE_MIN, RATE_MAX, 3.0))
                .default(4.0)
                .unit(Unit::Hz)
                .group("Wave")
                .smooth(Smooth::ms(30.0)),
            sync: BoolParam::new(ParamId(5), "sync", false).group("Wave"),
            division: EnumParam::new(ParamId(6), "division", Division(8)).group("Wave"),
            depth: FloatParam::new(ParamId(7), "depth", Range::linear(0.0, 1.0))
                .default(0.6)
                .unit(Unit::Percent)
                .group("Wave")
                .smooth(Smooth::ms(20.0)),
            shape: FloatParam::new(ParamId(8), "shape", Range::linear(0.0, 1.0))
                .default(0.0)
                .unit(Unit::Percent)
                .group("Wave")
                .smooth(Smooth::ms(20.0)),
            lean: FloatParam::new(ParamId(9), "lean", Range::linear(-1.0, 1.0))
                .default(0.0)
                .unit(Unit::Plain { decimals: 2 })
                .group("Wave")
                .smooth(Smooth::ms(20.0)),
            stereo: FloatParam::new(ParamId(10), "stereo", Range::linear(0.0, 180.0))
                .default(0.0)
                .unit(Unit::Custom { label: "°", decimals: 0 })
                .group("Wave")
                .smooth(Smooth::ms(40.0)),
            swing: FloatParam::new(ParamId(11), "swing", Range::linear(0.0, 1.0))
                .default(0.0)
                .unit(Unit::Percent)
                .group("Wave")
                .smooth(Smooth::ms(40.0)),
            bias: FloatParam::new(ParamId(12), "bias", Range::linear(0.0, 1.0))
                .default(0.4)
                .unit(Unit::Percent)
                .group("Tube")
                .smooth(Smooth::ms(20.0)),
            thump: FloatParam::new(ParamId(13), "thump", Range::linear(0.0, 1.0))
                .default(0.2)
                .unit(Unit::Percent)
                .group("Tube")
                .smooth(Smooth::ms(20.0)),
            optical: BoolParam::new(ParamId(14), "optical", false).group("Wave"),
            crossover: FloatParam::new(ParamId(15), "crossover", Range::skewed(200.0, 3_000.0, 800.0))
                .default(700.0)
                .unit(Unit::Hz)
                .group("Bands")
                .smooth(Smooth::ms(30.0)),
            direction: EnumParam::new(ParamId(16), "direction", Direction(0)).group("Bands"),
            mix: FloatParam::new(ParamId(17), "mix", Range::linear(0.0, 1.0))
                .default(1.0)
                .unit(Unit::Percent)
                .group("Output")
                .smooth(Smooth::ms(10.0)),
        }
    }
}
