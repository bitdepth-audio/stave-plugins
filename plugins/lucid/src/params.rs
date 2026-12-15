//! Lucid's typed parameter table. Ids are FOREVER — pick once, never
//! reuse or renumber.
//!
//! ```text
//!   RECOVER  TAME  BIAS  BRIGHTEN  BOOST            the five big ones
//!   SPEED  LOW  HIGH  DELTA  MIX  LEVEL MATCH  OUTPUT  BYPASS
//! ```

use stave::prelude::*;

#[derive(Params)]
pub struct LucidParams {
    /// Raise what is masked: bands heard below what they would be if the
    /// rest of the mix were not covering them.
    pub recover: FloatParam,
    /// Lower what dominates: bands louder than their neighbourhood and
    /// the tonal balance.
    pub tame: FloatParam,
    /// Where the line between recovering and taming sits: + leans to
    /// taming, − to recovering.
    pub bias: FloatParam,
    /// Tilt the result darker (−) or brighter (+).
    pub brighten: FloatParam,
    /// Overall gain, applied with the EQ.
    pub boost: FloatParam,
    /// How fast the curve follows the music (its time constant).
    pub speed: FloatParam,
    /// The focus range: outside it the curve eases to 0 dB.
    pub low: FloatParam,
    pub high: FloatParam,
    /// Hear only what Lucid changes (dry − wet).
    pub delta: BoolParam,
    pub mix: FloatParam,
    /// A slow loudness compensation, so switching Lucid in and out is a
    /// fair comparison.
    pub level_match: BoolParam,
    pub output: FloatParam,
    /// The framework gate owns click-free bypass.
    pub bypass: BoolParam,
}

impl Default for LucidParams {
    fn default() -> Self {
        let unit = || Range::linear(0.0, 1.0);
        let bipolar = || Range::linear(-1.0, 1.0);
        LucidParams {
            recover: FloatParam::new(ParamId(3), "recover", unit()).default(0.5).unit(Unit::Percent).group("Lucid"),
            tame: FloatParam::new(ParamId(4), "tame", unit()).default(0.5).unit(Unit::Percent).group("Lucid"),
            bias: FloatParam::new(ParamId(5), "bias", bipolar()).default(0.0).unit(Unit::Percent).group("Lucid"),
            brighten: FloatParam::new(ParamId(6), "brighten", bipolar()).default(0.0).unit(Unit::Percent).group("Lucid"),
            boost: FloatParam::new(ParamId(7), "boost", Range::linear(-12.0, 12.0))
                .default(0.0)
                .unit(Unit::Db)
                .group("Lucid")
                .smooth(Smooth::ms(20.0)),
            speed: FloatParam::new(ParamId(8), "speed", Range::log(20.0, 1_000.0)).default(250.0).unit(Unit::Ms).group("Detail"),
            low: FloatParam::new(ParamId(9), "low", Range::log(20.0, 20_000.0)).default(20.0).unit(Unit::Hz).group("Detail"),
            high: FloatParam::new(ParamId(10), "high", Range::log(20.0, 20_000.0)).default(20_000.0).unit(Unit::Hz).group("Detail"),
            delta: BoolParam::new(ParamId(11), "delta", false).group("Detail").names("OFF", "DELTA"),
            mix: FloatParam::new(ParamId(12), "mix", unit()).default(1.0).unit(Unit::Percent).group("Detail").smooth(Smooth::ms(20.0)),
            level_match: BoolParam::new(ParamId(13), "level match", true).group("Detail").names("OFF", "ON"),
            output: FloatParam::new(ParamId(1), "output", Range::linear(-24.0, 12.0))
                .default(0.0)
                .unit(Unit::Db)
                .group("Output")
                .smooth(Smooth::ms(5.0)),
            bypass: BoolParam::bypass(ParamId(2), "bypass").group("Output"),
        }
    }
}
