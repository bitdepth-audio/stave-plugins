//! Lodestone's typed parameter table — the face. Ids are FOREVER — pick
//! once, never reuse or renumber.
//!
//! ```text
//!   ┌──────────── the field: input, ball, wells ────────────┐
//!   MAGNET GRID FOLLOW │ PULL WOBBLE │ DRIFT │ MIX
//! ```

use stave::prelude::*;

#[derive(Params)]
pub struct LodestoneParams {
    /// Output trim (host-side; not on the face).
    pub output: FloatParam,
    /// The framework gate owns click-free bypass.
    pub bypass: BoolParam,
    /// How hard the wells hold the ball: 0 lets it glide (a resonant
    /// low-pass), 100% holds it until the input pulls most of a well's
    /// width away.
    pub magnet: FloatParam,
    /// The wells' spacing, as a level: coarse wells chop the wave into
    /// a few big steps, fine ones into grit.
    pub grid: FloatParam,
    /// How far the wells scale with the playing: 0 a fixed grid (quiet
    /// notes stick, loud ones tear free), 100% a grid that follows the
    /// level (the same texture at any loudness).
    pub follow: FloatParam,
    /// The spring between the input and the ball: how fast the ball
    /// chases the sound, and the top of its range.
    pub pull: FloatParam,
    /// How lightly the ball is damped: low settles at once, high rings
    /// after every slip.
    pub wobble: FloatParam,
    /// The wells breathe: their spacing swells and shrinks slowly, the
    /// two channels out of step.
    pub drift: FloatParam,
    /// Dry ↔ the ball (bit-exact dry at 0).
    pub mix: FloatParam,
}

impl Default for LodestoneParams {
    fn default() -> Self {
        let unit = || Range::linear(0.0, 1.0);
        Self {
            output: FloatParam::new(ParamId(1), "output", Range::linear(-24.0, 24.0))
                .default(0.0)
                .unit(Unit::Db)
                .group("Output")
                .smooth(Smooth::ms(5.0)),
            bypass: BoolParam::bypass(ParamId(2), "bypass").group("Output"),
            magnet: FloatParam::new(ParamId(3), "magnet", unit())
                .default(0.6)
                .unit(Unit::Percent)
                .group("Field")
                .smooth(Smooth::ms(20.0)),
            grid: FloatParam::new(ParamId(4), "grid", Range::linear(-48.0, -6.0))
                .default(-24.0)
                .unit(Unit::Db)
                .group("Field")
                .smooth(Smooth::ms(20.0)),
            follow: FloatParam::new(ParamId(5), "follow", unit())
                .default(0.5)
                .unit(Unit::Percent)
                .group("Field")
                .smooth(Smooth::ms(20.0)),
            pull: FloatParam::new(ParamId(6), "pull", Range::log(200.0, 16_000.0))
                .default(6_000.0)
                .unit(Unit::Hz)
                .group("Ball")
                .smooth(Smooth::ms(20.0)),
            wobble: FloatParam::new(ParamId(7), "wobble", Range::log(0.5, 6.0))
                .default(1.0)
                .unit(Unit::Plain { decimals: 2 })
                .group("Ball")
                .smooth(Smooth::ms(20.0)),
            drift: FloatParam::new(ParamId(8), "drift", unit())
                .default(0.15)
                .unit(Unit::Percent)
                .group("Ball")
                .smooth(Smooth::ms(50.0)),
            mix: FloatParam::new(ParamId(9), "mix", unit())
                .default(1.0)
                .unit(Unit::Percent)
                .group("Output")
                .smooth(Smooth::ms(10.0)),
        }
    }
}
