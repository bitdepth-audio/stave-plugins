//! Worldline's typed parameter table — the face. Ids are FOREVER — pick
//! once, never reuse or renumber.
//!
//! ```text
//!   ┌─ the worldline · 16 × SPEED · 16 × JUMP ─┐
//!   [CYCLE]  GLIDE  [SNAP]  TEMPO │ SIZE  PITCH  DOPPLER  SPRAY │ FOLD  MIX
//! ```

use stave::prelude::*;

use crate::shape::STEPS;

param_enum! {
    /// How long one pass of the worldline takes, in beats of the host's
    /// tempo (a bar is four).
    pub const CYCLE: Cycle = ["1/4", "1/2", "1 BAR", "2 BARS"];
}

/// One step of the worldline.
#[derive(Params)]
pub struct Step {
    /// The playhead's speed through the recording during the step:
    /// 1 as recorded, 0 frozen, negative backwards, above 1 catching up.
    pub speed: FloatParam,
    /// The leap as the step begins, in steps: up is further back (a
    /// repeat), down is towards NOW.
    pub jump: FloatParam,
}

const SPEED_NAMES: [&str; STEPS] =
    ["v1", "v2", "v3", "v4", "v5", "v6", "v7", "v8", "v9", "v10", "v11", "v12", "v13", "v14", "v15", "v16"];
const JUMP_NAMES: [&str; STEPS] =
    ["j1", "j2", "j3", "j4", "j5", "j6", "j7", "j8", "j9", "j10", "j11", "j12", "j13", "j14", "j15", "j16"];
/// The first step's speed and jump ids; the rest follow in order
/// (20..=35 and 40..=55).
const SPEED_ID: u32 = 20;
const JUMP_ID: u32 = 40;
/// The speed a fresh instance opens on, at every step: half time.
const HALF_TIME: f64 = 0.5;

#[derive(Params)]
pub struct WorldlineParams {
    /// Output trim (host-side; not on the face).
    pub output: FloatParam,
    /// The framework gate owns click-free bypass.
    pub bypass: BoolParam,
    pub cycle: EnumParam<Cycle>,
    /// The tempo the cycle runs at when the host gives none.
    pub tempo: FloatParam,
    /// How much of each step its speed takes to ease in from the last
    /// one's: 0 switches, 100% turns a staircase of speeds into a tape
    /// slowing down.
    pub glide: FloatParam,
    /// Speeds land on quarters and jumps on half steps, so repeats
    /// fall on the grid.
    pub snap: BoolParam,
    /// Grain length: short follows the line tightly, long smears it.
    pub size: FloatParam,
    /// Grain pitch, independent of where the line goes.
    pub pitch: FloatParam,
    /// How much the line's speed is heard as pitch. 0: time moves and
    /// pitch stays (a frozen playhead still sounds). 100%: tape — half
    /// speed is an octave down, a stopped playhead is silent, a reversed
    /// one plays backwards.
    pub doppler: FloatParam,
    /// Scatter: each grain starts a little further back, off to a side.
    pub spray: FloatParam,
    /// The output written back into the past, so the line reads its own
    /// warps: an echo whose time is the line's depth.
    pub fold: FloatParam,
    /// Clean dry ↔ the warped past (bit-exact dry at 0).
    pub mix: FloatParam,
    /// The worldline: sixteen steps.
    #[param(group)]
    pub steps: [Step; STEPS],
}

impl Default for WorldlineParams {
    fn default() -> Self {
        let unit = || Range::linear(0.0, 1.0);
        Self {
            output: FloatParam::new(ParamId(1), "output", Range::linear(-24.0, 24.0))
                .default(0.0)
                .unit(Unit::Db)
                .group("Output")
                .smooth(Smooth::ms(5.0)),
            bypass: BoolParam::bypass(ParamId(2), "bypass").group("Output"),
            cycle: EnumParam::new(ParamId(3), "cycle", Cycle(2)).group("Time"),
            tempo: FloatParam::new(ParamId(4), "tempo", Range::linear(40.0, 240.0))
                .default(120.0)
                .unit(Unit::Plain { decimals: 0 })
                .group("Time"),
            glide: FloatParam::new(ParamId(5), "glide", unit()).default(0.25).unit(Unit::Percent).group("Time"),
            snap: BoolParam::new(ParamId(6), "snap", true).group("Time").names("FREE", "SNAP"),
            size: FloatParam::new(ParamId(7), "size", Range::log(8.0, 250.0))
                .default(45.0)
                .unit(Unit::Plain { decimals: 0 })
                .group("Grain"),
            pitch: FloatParam::new(ParamId(8), "pitch", Range::linear(-12.0, 12.0))
                .default(0.0)
                .unit(Unit::Plain { decimals: 1 })
                .group("Grain")
                .smooth(Smooth::ms(20.0)),
            doppler: FloatParam::new(ParamId(9), "doppler", unit())
                .default(1.0)
                .unit(Unit::Percent)
                .group("Grain")
                .smooth(Smooth::ms(20.0)),
            spray: FloatParam::new(ParamId(10), "spray", unit()).default(0.0).unit(Unit::Percent).group("Grain"),
            fold: FloatParam::new(ParamId(11), "fold", unit())
                .default(0.0)
                .unit(Unit::Percent)
                .group("Output")
                .smooth(Smooth::ms(30.0)),
            mix: FloatParam::new(ParamId(12), "mix", unit())
                .default(1.0)
                .unit(Unit::Percent)
                .group("Output")
                .smooth(Smooth::ms(10.0)),
            steps: core::array::from_fn(|k| Step {
                speed: FloatParam::new(ParamId(SPEED_ID + k as u32), SPEED_NAMES[k], Range::linear(-2.0, 2.0))
                    .default(HALF_TIME)
                    .unit(Unit::Plain { decimals: 2 })
                    .group("Speed"),
                jump: FloatParam::new(ParamId(JUMP_ID + k as u32), JUMP_NAMES[k], Range::linear(-8.0, 8.0))
                    .default(0.0)
                    .unit(Unit::Plain { decimals: 1 })
                    .group("Jump"),
            }),
        }
    }
}
