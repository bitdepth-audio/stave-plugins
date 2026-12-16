//! Fracture's parameter table. Ids are FOREVER — pick once, never reuse
//! or renumber.
//!
//! ```text
//!   VOWEL  [ the formant screen ]  VOWEL  FOCUS     GLITCH  STUTTER  RATE  EDGE
//!   VOICE  ATTACK RELEASE DETUNE SUB    COLOUR  SHIMMER DRIVE SCATTER    OUTPUT
//! ```

use stave::prelude::*;

#[derive(Params)]
pub struct FractureParams {
    /// Output trim, after the soft ceiling.
    pub output: FloatParam,
    pub bypass: BoolParam,
    /// Where the choir's mouth sits: A → E → I → O → U.
    pub vowel: FloatParam,
    /// How narrow the two formant bands are (and so how vocal).
    pub focus: FloatParam,
    /// The chopper's depth: 0 is no chop, 1 chops to silence.
    pub stutter: FloatParam,
    /// The chopper's rate.
    pub rate: FloatParam,
    /// The chop's edge: a round swell at 0, a hard gate at 1.
    pub edge: FloatParam,
    /// The octave-up voice, blended in.
    pub shimmer: FloatParam,
    /// The wavefolder: a soft saturation that folds back as it rises.
    pub drive: FloatParam,
    /// The stereo ping-pong echoes: their level and their feedback.
    pub scatter: FloatParam,
    /// The voices' envelope.
    pub attack: FloatParam,
    pub release: FloatParam,
    /// The choir's spread: two saws either side of the note, 0..30 cents.
    pub detune: FloatParam,
    /// The sine an octave below.
    pub sub: FloatParam,
}

impl Default for FractureParams {
    fn default() -> Self {
        Self {
            output: FloatParam::new(ParamId(1), "output", Range::linear(-24.0, 12.0))
                .unit(Unit::Db)
                .group("Output")
                .smooth(Smooth::ms(10.0)),
            bypass: BoolParam::bypass(ParamId(2), "bypass").group("Output"),
            vowel: FloatParam::new(ParamId(3), "vowel", Range::linear(0.0, 1.0))
                .default(0.25)
                .unit(Unit::Percent)
                .group("Vowel")
                .smooth(Smooth::ms(30.0)),
            focus: FloatParam::new(ParamId(4), "focus", Range::linear(0.0, 1.0))
                .default(0.5)
                .unit(Unit::Percent)
                .group("Vowel")
                .smooth(Smooth::ms(30.0)),
            stutter: FloatParam::new(ParamId(5), "stutter", Range::linear(0.0, 1.0))
                .default(0.35)
                .unit(Unit::Percent)
                .group("Glitch")
                .smooth(Smooth::ms(20.0)),
            rate: FloatParam::new(ParamId(6), "rate", Range::log(0.5, 24.0))
                .default(8.0)
                .unit(Unit::Hz)
                .group("Glitch")
                .smooth(Smooth::ms(30.0)),
            edge: FloatParam::new(ParamId(7), "edge", Range::linear(0.0, 1.0))
                .default(0.3)
                .unit(Unit::Percent)
                .group("Glitch")
                .smooth(Smooth::ms(20.0)),
            shimmer: FloatParam::new(ParamId(8), "shimmer", Range::linear(0.0, 1.0))
                .default(0.4)
                .unit(Unit::Percent)
                .group("Colour")
                .smooth(Smooth::ms(20.0)),
            drive: FloatParam::new(ParamId(9), "drive", Range::linear(0.0, 1.0))
                .default(0.2)
                .unit(Unit::Percent)
                .group("Colour")
                .smooth(Smooth::ms(20.0)),
            scatter: FloatParam::new(ParamId(10), "scatter", Range::linear(0.0, 1.0))
                .default(0.35)
                .unit(Unit::Percent)
                .group("Colour")
                .smooth(Smooth::ms(30.0)),
            attack: FloatParam::new(ParamId(11), "attack", Range::log(1.0, 2000.0))
                .default(8.0)
                .unit(Unit::Ms)
                .group("Voice"),
            release: FloatParam::new(ParamId(12), "release", Range::log(20.0, 3000.0))
                .default(350.0)
                .unit(Unit::Ms)
                .group("Voice"),
            detune: FloatParam::new(ParamId(13), "detune", Range::linear(0.0, 1.0))
                .default(0.35)
                .unit(Unit::Percent)
                .group("Voice")
                .smooth(Smooth::ms(30.0)),
            sub: FloatParam::new(ParamId(14), "sub", Range::linear(0.0, 1.0))
                .default(0.5)
                .unit(Unit::Percent)
                .group("Voice")
                .smooth(Smooth::ms(20.0)),
        }
    }
}
