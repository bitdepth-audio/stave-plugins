//! Timber's typed parameter table. Ids are FOREVER: globals are 1..=13;
//! piece `k` (`PieceId::ALL[k]`) owns `100 + 10·k + 1..=5` (`level`, `tune`,
//! `decay`, `snap`, `pan`).

use drumcore::PieceId;
use stave::prelude::*;

pub const COUNT: usize = PieceId::COUNT;

#[derive(Params)]
pub struct PieceParams {
    /// Strip level, dB (-60 is silence).
    pub level: FloatParam,
    /// Tuning offset, semitones (-12 .. +12).
    pub tune: FloatParam,
    /// Decay T60 multiplier (15% .. 250%).
    pub decay: FloatParam,
    /// Piece character (beater click / snare wires / tom bend / cymbal sizzle / clap spread).
    pub snap: FloatParam,
    /// Stereo placement (-1 left .. +1 right).
    pub pan: FloatParam,
}

macro_rules! strip_names {
    ($($id:literal),* $(,)?) => {
        [$([
            concat!($id, " level"),
            concat!($id, " tune"),
            concat!($id, " decay"),
            concat!($id, " snap"),
            concat!($id, " pan"),
        ]),*]
    };
}

pub const STRIP_NAMES: [[&str; 5]; COUNT] = strip_names!(
    "kick", "snare", "rim", "tomlo", "tommid", "tomhi", "hihat", "ride", "crash", "clap",
);

impl PieceParams {
    fn new(k: usize) -> Self {
        let base = 100 + 10 * k as u32;
        let [level, tune, decay, snap, pan] = STRIP_NAMES[k];
        let piece = PieceId::ALL[k];
        let group = piece.title();
        Self {
            level: FloatParam::new(ParamId(base + 1), level, Range::linear(-60.0, 6.0))
                .default(0.0)
                .unit(Unit::DbFloor(-60))
                .group(group)
                .smooth(Smooth::Off),
            tune: FloatParam::new(ParamId(base + 2), tune, Range::linear(-12.0, 12.0))
                .default(0.0)
                .unit(Unit::Custom { label: "st", decimals: 1 })
                .group(group)
                .smooth(Smooth::Off),
            decay: FloatParam::new(ParamId(base + 3), decay, Range::linear(0.15, 2.5))
                .default(1.0)
                .unit(Unit::Percent)
                .group(group)
                .smooth(Smooth::Off),
            snap: FloatParam::new(ParamId(base + 4), snap, Range::linear(0.0, 1.0))
                .default(0.55)
                .unit(Unit::Percent)
                .group(group)
                .smooth(Smooth::Off),
            pan: FloatParam::new(ParamId(base + 5), pan, Range::linear(-1.0, 1.0))
                .default(f64::from(piece.default_pan()))
                .unit(Unit::Plain { decimals: 2 })
                .group(group)
                .smooth(Smooth::Off),
        }
    }
}

#[derive(Params)]
pub struct TimberParams {
    /// Master output trim.
    pub output: FloatParam,
    /// Click-free host bypass.
    pub bypass: BoolParam,
    /// White-box morph: 0% physical bodies ↔ 100% analogue drum circuits.
    pub circuit: FloatParam,
    /// Gray-box Wiener–Hammerstein transient drive & harmonic compression.
    pub punch: FloatParam,
    /// Black-box MLE neural transient & spectral residual amount.
    pub neural: FloatParam,
    /// Close-mic bus level.
    pub close: FloatParam,
    /// Stereo overhead mic pair level.
    pub overhead: FloatParam,
    /// Studio room FDN mic level.
    pub room: FloatParam,
    /// Studio room size / decay (0.22 s .. 2.2 s).
    pub size: FloatParam,
    /// Inter-mic close bleed amount.
    pub bleed: FloatParam,
    /// Continuous hi-hat pedal closure (0% wide open .. 100% foot tight).
    pub pedal: FloatParam,
    /// Per-hit human strike position & force scatter.
    pub variation: FloatParam,
    /// Master studio spectral tilt (-1 dark .. +1 bright).
    pub tone: FloatParam,
    #[param(group)]
    pub strips: [PieceParams; COUNT],
}

impl Default for TimberParams {
    fn default() -> Self {
        Self {
            output: FloatParam::new(ParamId(1), "output", Range::linear(-24.0, 12.0))
                .default(0.0)
                .unit(Unit::Db)
                .group("Output")
                .smooth(Smooth::ms(5.0)),
            bypass: BoolParam::bypass(ParamId(2), "bypass").group("Output"),
            circuit: FloatParam::new(ParamId(3), "circuit", Range::linear(0.0, 1.0))
                .default(0.12)
                .unit(Unit::Percent)
                .group("Model")
                .smooth(Smooth::Off),
            punch: FloatParam::new(ParamId(4), "punch", Range::linear(0.0, 2.0))
                .default(1.0)
                .unit(Unit::Percent)
                .group("Model")
                .smooth(Smooth::Off),
            neural: FloatParam::new(ParamId(5), "neural", Range::linear(0.0, 1.5))
                .default(1.0)
                .unit(Unit::Percent)
                .group("Model")
                .smooth(Smooth::Off),
            close: FloatParam::new(ParamId(6), "close", Range::linear(0.0, 1.5))
                .default(1.0)
                .unit(Unit::Percent)
                .group("Mics")
                .smooth(Smooth::Off),
            overhead: FloatParam::new(ParamId(7), "overhead", Range::linear(0.0, 1.5))
                .default(0.48)
                .unit(Unit::Percent)
                .group("Mics")
                .smooth(Smooth::Off),
            room: FloatParam::new(ParamId(8), "room", Range::linear(0.0, 1.5))
                .default(0.24)
                .unit(Unit::Percent)
                .group("Mics")
                .smooth(Smooth::Off),
            size: FloatParam::new(ParamId(9), "size", Range::linear(0.0, 1.0))
                .default(0.38)
                .unit(Unit::Percent)
                .group("Mics")
                .smooth(Smooth::Off),
            bleed: FloatParam::new(ParamId(10), "bleed", Range::linear(0.0, 1.0))
                .default(0.35)
                .unit(Unit::Percent)
                .group("Mics")
                .smooth(Smooth::Off),
            pedal: FloatParam::new(ParamId(11), "pedal", Range::linear(0.0, 1.0))
                .default(0.88)
                .unit(Unit::Percent)
                .group("Kit")
                .smooth(Smooth::Off),
            variation: FloatParam::new(ParamId(12), "variation", Range::linear(0.0, 1.0))
                .default(0.60)
                .unit(Unit::Percent)
                .group("Model")
                .smooth(Smooth::Off),
            tone: FloatParam::new(ParamId(13), "tone", Range::linear(-1.0, 1.0))
                .default(0.0)
                .unit(Unit::Plain { decimals: 2 })
                .group("Output")
                .smooth(Smooth::Off),
            strips: core::array::from_fn(PieceParams::new),
        }
    }
}
