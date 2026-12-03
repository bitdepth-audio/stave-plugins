//! Splinter's typed parameter table. Ids are FOREVER: pick once, never
//! reuse or renumber. Globals are 1–9; articulation `k` (kit order) owns
//! 100 + 10·k + 1..=4 (level, pitch, decay, pan); new articulations only
//! ever append, so every existing id keeps its meaning.

use stave::prelude::*;

use crate::kit::{ARTICULATIONS, COUNT};

/// One articulation's strip.
#[derive(Params)]
pub struct ArticulationParams {
    /// Level, dB (−60 is silence).
    pub level: FloatParam,
    /// Pitch, semitones (a playback-rate shift: a smaller or larger drum).
    pub pitch: FloatParam,
    /// 100% rings as recorded; lower closes an envelope over the take.
    pub decay: FloatParam,
    /// −1 left ..=1 right.
    pub pan: FloatParam,
}

macro_rules! strip_names {
    ($($id:literal),* $(,)?) => {
        [$([concat!($id, " level"), concat!($id, " pitch"), concat!($id, " decay"), concat!($id, " pan")]),*]
    };
}

/// Host-visible names per strip, in kit order (`kit::ARTICULATIONS[k].id`).
pub const STRIP_NAMES: [[&str; 4]; COUNT] = strip_names!(
    "rimshot", "xstick", "rimtip", "rimshank", "snshell", "tomrim", "tomshell", "kickhoop", "holder", "hatstand",
    "sticks", "bell", "kickshell", "floorshell", "bigshell", "rackrim", "bigrim", "hatshank", "crashshank", "buzz",
    "stickshot", "tomxstick", "tomrimshot",
);

impl ArticulationParams {
    fn new(k: usize) -> Self {
        let base = 100 + 10 * k as u32;
        let [level, pitch, decay, pan] = STRIP_NAMES[k];
        let group = ARTICULATIONS[k].name;
        Self {
            level: FloatParam::new(ParamId(base + 1), level, Range::linear(-60.0, 6.0))
                .default(0.0)
                .unit(Unit::DbFloor(-60))
                .group(group)
                .smooth(Smooth::Off),
            pitch: FloatParam::new(ParamId(base + 2), pitch, Range::linear(-12.0, 12.0))
                .default(0.0)
                .unit(Unit::Custom { label: "st", decimals: 1 })
                .group(group)
                .smooth(Smooth::Off),
            decay: FloatParam::new(ParamId(base + 3), decay, Range::linear(0.0, 1.0))
                .default(1.0)
                .unit(Unit::Percent)
                .group(group)
                .smooth(Smooth::Off),
            pan: FloatParam::new(ParamId(base + 4), pan, Range::linear(-1.0, 1.0))
                .default(f64::from(ARTICULATIONS[k].pan))
                .unit(Unit::Plain { decimals: 2 })
                .group(group)
                .smooth(Smooth::Off),
        }
    }
}

#[derive(Params)]
pub struct SplinterParams {
    /// Output trim. Smoothing is DECLARED here (table-owned ramp).
    pub output: FloatParam,
    /// The framework gate owns click-free bypass; this carries the flag.
    pub bypass: BoolParam,
    /// −1 dark ..=1 bright: a tilt around 1 kHz over the whole kit.
    pub tone: FloatParam,
    /// The room's send level.
    pub room: FloatParam,
    /// The room's size: its decay, 0.25 s to 2.2 s.
    pub size: FloatParam,
    /// Depth of the per-hit micro-variation (0 = every take as recorded).
    pub variation: FloatParam,
    #[param(group)]
    pub strips: [ArticulationParams; COUNT],
}

impl Default for SplinterParams {
    fn default() -> Self {
        Self {
            output: FloatParam::new(ParamId(1), "output", Range::linear(-24.0, 12.0))
                .default(0.0)
                .unit(Unit::Db)
                .group("Output")
                .smooth(Smooth::ms(5.0)),
            bypass: BoolParam::bypass(ParamId(2), "bypass").group("Output"),
            tone: FloatParam::new(ParamId(3), "tone", Range::linear(-1.0, 1.0))
                .default(0.0)
                .unit(Unit::Plain { decimals: 2 })
                .group("Kit")
                .smooth(Smooth::Off),
            room: FloatParam::new(ParamId(4), "room", Range::linear(0.0, 1.0))
                .default(0.15)
                .unit(Unit::Percent)
                .group("Kit")
                .smooth(Smooth::Off),
            size: FloatParam::new(ParamId(5), "size", Range::linear(0.0, 1.0))
                .default(0.35)
                .unit(Unit::Percent)
                .group("Kit")
                .smooth(Smooth::Off),
            variation: FloatParam::new(ParamId(6), "variation", Range::linear(0.0, 1.0))
                .default(0.6)
                .unit(Unit::Percent)
                .group("Kit")
                .smooth(Smooth::Off),
            strips: core::array::from_fn(ArticulationParams::new),
        }
    }
}
