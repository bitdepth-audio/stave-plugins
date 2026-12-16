//! Undertow's typed parameter table — the face. Ids are FOREVER — pick
//! once, never reuse or renumber.
//!
//! ```text
//!   ┌──────────── sonar: the note, the sub, both waves ────────────┐
//!   SUB [INTERVAL] FOCUS DRIVE │ ROOT WIDTH │ GROWL │ GLIDE │ FLOOR MIX
//! ```

use stave::prelude::*;

param_enum! {
    /// The sub's interval from the tracked fundamental, as a ratio of
    /// its phase.
    pub const INTERVAL: Interval = ["−2 OCT", "−OCT−5TH", "−1 OCT", "−5TH", "ROOT", "+5TH", "+1 OCT"];
}

/// Each INTERVAL step's frequency ratio: exact, so the sub never beats
/// against the note it comes from.
pub const INTERVAL_RATIOS: [f32; 7] = [0.25, 1.0 / 3.0, 0.5, 2.0 / 3.0, 1.0, 1.5, 2.0];

#[derive(Params)]
pub struct UndertowParams {
    /// Output trim (host-side; not on the face).
    pub output: FloatParam,
    /// The framework gate owns click-free bypass.
    pub bypass: BoolParam,
    /// The sub's level: 100% is as loud as the fundamental it comes from.
    pub sub: FloatParam,
    pub interval: EnumParam<Interval>,
    /// How tightly the bands hug the fundamental: low answers a note's
    /// attack and release sooner, high leaves the sub purer still (the
    /// comb has already cancelled most harmonics either way).
    pub focus: FloatParam,
    /// A 12AX7 on the sub: harmonics above it, so small speakers hear it.
    pub drive: FloatParam,
    /// An EQ bell on the note's fundamental, boost or cut, following it.
    pub root: FloatParam,
    /// The ROOT bell's Q.
    pub width: FloatParam,
    /// A tuned resonant low-pass on the note, driven, in parallel.
    pub growl: FloatParam,
    /// How fast the tuning follows a new note; the sub itself follows
    /// the input's phase at every sample regardless.
    pub glide: FloatParam,
    /// A high-pass under everything: the sub can reach below what a
    /// system plays.
    pub floor: FloatParam,
    /// Clean dry ↔ enhanced (bit-exact dry at 0).
    pub mix: FloatParam,
}

impl Default for UndertowParams {
    fn default() -> Self {
        let unit = || Range::linear(0.0, 1.0);
        Self {
            output: FloatParam::new(ParamId(1), "output", Range::linear(-24.0, 24.0))
                .default(0.0)
                .unit(Unit::Db)
                .group("Output")
                .smooth(Smooth::ms(5.0)),
            bypass: BoolParam::bypass(ParamId(2), "bypass").group("Output"),
            sub: FloatParam::new(ParamId(3), "sub", Range::linear(0.0, 2.0))
                .default(0.8)
                .unit(Unit::Percent)
                .group("Sub")
                .smooth(Smooth::ms(20.0)),
            interval: EnumParam::new(ParamId(4), "interval", Interval(2)).group("Sub"),
            focus: FloatParam::new(ParamId(5), "focus", unit()).default(0.4).unit(Unit::Percent).group("Sub").smooth(Smooth::ms(30.0)),
            drive: FloatParam::new(ParamId(6), "drive", unit()).default(0.15).unit(Unit::Percent).group("Sub").smooth(Smooth::ms(40.0)),
            root: FloatParam::new(ParamId(7), "root", Range::linear(-18.0, 18.0))
                .default(0.0)
                .unit(Unit::Db)
                .group("Root")
                .smooth(Smooth::ms(30.0)),
            width: FloatParam::new(ParamId(8), "width", Range::log(0.3, 8.0))
                .default(1.4)
                .unit(Unit::Custom { label: "Q", decimals: 1 })
                .group("Root")
                .smooth(Smooth::ms(30.0)),
            growl: FloatParam::new(ParamId(9), "growl", unit())
                .default(0.0)
                .unit(Unit::Percent)
                .group("Growl")
                .smooth(Smooth::ms(30.0)),
            glide: FloatParam::new(ParamId(10), "glide", Range::log(1.0, 250.0)).default(12.0).unit(Unit::Ms).group("Track"),
            floor: FloatParam::new(ParamId(11), "floor", Range::log(10.0, 80.0))
                .default(22.0)
                .unit(Unit::Hz)
                .group("Output")
                .smooth(Smooth::ms(30.0)),
            mix: FloatParam::new(ParamId(12), "mix", unit())
                .default(1.0)
                .unit(Unit::Percent)
                .group("Output")
                .smooth(Smooth::ms(10.0)),
        }
    }
}
