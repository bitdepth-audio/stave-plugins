//! Meridian's typed parameter table. Ids are FOREVER — pick once, never
//! reuse or renumber.
//!
//! ```text
//!   the stage: PAN (the bar's middle), WIDTH (its white ends)
//!   studio:    LAW MODE TIME PAN MONO BELOW │ SWAP ø L ø R │ OUTPUT │ MONO CHECK BYPASS
//! ```

use stave::prelude::*;

param_enum! {
    /// The pan law: what a source panned to the middle loses (a source
    /// panned hard to one side is always at unity).
    pub const LAWS: Law = ["0 dB", "-3 dB", "-4.5 dB", "-6 dB"];
}

param_enum! {
    /// STEREO PAN places each input channel as its own point source;
    /// BALANCE keeps the image and turns one side down.
    pub const MODES: Mode = ["STEREO PAN", "BALANCE"];
}

/// MONO BELOW at or under this is off.
pub const MONO_BELOW_MIN_HZ: f64 = 20.0;

#[derive(Params)]
pub struct MeridianParams {
    /// Output trim.
    pub output: FloatParam,
    /// The framework gate owns click-free bypass.
    pub bypass: BoolParam,
    /// Where the sound sits: −1 hard left, 0 the middle, 1 hard right.
    pub pan: FloatParam,
    /// How wide it is: 0 one spot (mono), 100% speaker to speaker
    /// (untouched at pan C), 200% the side doubled past the speakers.
    pub width: FloatParam,
    /// The pan law.
    pub law: EnumParam<Law>,
    /// STEREO PAN or BALANCE.
    pub mode: EnumParam<Mode>,
    /// Haas panning: the far channel waits |pan| × this (ms).
    pub time_pan: FloatParam,
    /// The side is high-passed here, so the lows are mono; off under
    /// 20 Hz.
    pub mono_below: FloatParam,
    /// Left and right swapped at the input.
    pub swap: BoolParam,
    /// The left input's polarity flipped.
    pub flip_l: BoolParam,
    /// The right input's polarity flipped.
    pub flip_r: BoolParam,
    /// Both speakers play the mono sum (a check, after everything).
    pub mono_check: BoolParam,
}

impl Default for MeridianParams {
    fn default() -> Self {
        Self {
            output: FloatParam::new(ParamId(1), "output", Range::linear(-24.0, 24.0))
                .default(0.0)
                .unit(Unit::Db)
                .group("Output")
                .smooth(Smooth::ms(5.0)),
            bypass: BoolParam::bypass(ParamId(2), "bypass").group("Output"),
            pan: FloatParam::new(ParamId(3), "pan", Range::linear(-1.0, 1.0))
                .default(0.0)
                .unit(Unit::Plain { decimals: 2 })
                .group("Image")
                .smooth(Smooth::ms(10.0)),
            width: FloatParam::new(ParamId(4), "width", Range::linear(0.0, 2.0))
                .default(1.0)
                .unit(Unit::Percent)
                .group("Image")
                .smooth(Smooth::ms(10.0)),
            law: EnumParam::new(ParamId(5), "law", Law(1)).group("Image"),
            mode: EnumParam::new(ParamId(6), "mode", Mode(0)).group("Image"),
            time_pan: FloatParam::new(ParamId(7), "time pan", Range::linear(0.0, 2.0))
                .default(0.0)
                .unit(Unit::Ms)
                .group("Image")
                .smooth(Smooth::ms(20.0)),
            mono_below: FloatParam::new(ParamId(8), "mono below", Range::skewed(0.0, 400.0, 100.0))
                .default(0.0)
                .unit(Unit::Hz)
                .group("Image")
                .smooth(Smooth::ms(20.0)),
            swap: BoolParam::new(ParamId(9), "swap", false).group("Fix"),
            flip_l: BoolParam::new(ParamId(10), "flip L", false).group("Fix"),
            flip_r: BoolParam::new(ParamId(11), "flip R", false).group("Fix"),
            mono_check: BoolParam::new(ParamId(12), "mono check", false).group("Output"),
        }
    }
}
