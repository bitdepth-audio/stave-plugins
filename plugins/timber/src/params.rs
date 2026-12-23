//! Timber's typed parameter table. Ids are FOREVER:
//! - Original v1 globals: `1..=13`
//! - Timber v2 studio room smash, room profile, physical sympathy, built-in
//!   groove engine (+ `play` at 21), and sidechain audio-to-drum tracker: `14..=21`
//! - Piece `k` (`PieceId::ALL[k]`): `100 + 10·k + 1..=5` (`level`, `tune`,
//!   `decay`, `snap`, `pan`).

use drumcore::PieceId;
use stave::param_enum;
use stave::prelude::*;

pub const COUNT: usize = PieceId::COUNT;

param_enum! {
    /// Physical tracking room acoustic architecture (`TightBooth`, `HardwoodStudio`, `ConcreteChamber`).
    pub const ROOM_SPACES: RoomSpace = ["Booth", "Studio", "Chamber"];
}

param_enum! {
    /// Built-in 4-bar studio groove & bar-4 fill selector (`Midi` = external MIDI / sidechain only).
    pub const GROOVE_MODES: GrooveMode = [
        "Pocket",
        "Break",
        "808",
        "909",
        "Rock",
        "Jazz",
        "Linear",
        "Metal",
        "Midi",
    ];
}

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
                .unit(Unit::Custom {
                    label: "st",
                    decimals: 1,
                })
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
    /// Gray-box Wiener–Hammerstein transient drive, compression & shell FIR presence.
    pub punch: FloatParam,
    /// Black-box MLE neural residual + deconvolved causal WaveNet attack grain.
    pub neural: FloatParam,
    /// Close-mic bus level.
    pub close: FloatParam,
    /// Stereo overhead mic pair level.
    pub overhead: FloatParam,
    /// Studio room FDN mic level.
    pub room: FloatParam,
    /// Studio room size / decay (0.20 s .. 2.2 s).
    pub size: FloatParam,
    /// Inter-mic close bleed amount.
    pub bleed: FloatParam,
    /// Continuous hi-hat pedal closure (0% wide open .. 100% foot tight).
    pub pedal: FloatParam,
    /// Per-hit human strike position, two-hand stick alternation & force scatter.
    pub variation: FloatParam,
    /// Master studio spectral tilt (-1 dark .. +1 bright).
    pub tone: FloatParam,
    /// 1176 / SSL Listen-Mic 12:1 FET Room Smash parallel compressor amount.
    pub smash: FloatParam,
    /// Physical studio room architecture (`Booth`, `Studio`, `Chamber`).
    pub space: EnumParam<RoomSpace>,
    /// Tuning-sensitive physical sympathetic snare wire buzz from kick & toms.
    pub sympathy: FloatParam,
    /// Built-in 4-bar groove & bar-4 fill player (`Midi` = off).
    pub groove: EnumParam<GrooveMode>,
    /// Built-in groove 16th-note swing (`0%` straight .. `100%` triplet swing).
    pub swing: FloatParam,
    /// Built-in groove pocket lag & ghost-note dynamic contrast.
    pub feel: FloatParam,
    /// Sidechain Audio-to-Drum tracker & inverse-MLE resynthesis sensitivity (`0%` = off).
    pub tracker: FloatParam,
    /// Built-in groove transport: runs the selected style from bar 1 (locked to the
    /// host bar while the host plays).
    pub play: BoolParam,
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
                .role(Role::Gain)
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
                .role(Role::Mix)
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
                .role(Role::Tone)
                .smooth(Smooth::Off),
            smash: FloatParam::new(ParamId(14), "smash", Range::linear(0.0, 1.0))
                .default(0.22)
                .unit(Unit::Percent)
                .group("Mics")
                .smooth(Smooth::Off),
            space: EnumParam::new(ParamId(15), "space", RoomSpace(1)).group("Mics"),
            sympathy: FloatParam::new(ParamId(16), "sympathy", Range::linear(0.0, 1.0))
                .default(0.45)
                .unit(Unit::Percent)
                .group("Kit")
                .smooth(Smooth::Off),
            groove: EnumParam::new(ParamId(17), "groove", GrooveMode(8)).group("Groove"),
            swing: FloatParam::new(ParamId(18), "swing", Range::linear(0.0, 1.0))
                .default(0.15)
                .unit(Unit::Percent)
                .group("Groove")
                .smooth(Smooth::Off),
            feel: FloatParam::new(ParamId(19), "feel", Range::linear(0.0, 1.0))
                .default(0.55)
                .unit(Unit::Percent)
                .group("Groove")
                .smooth(Smooth::Off),
            tracker: FloatParam::new(ParamId(20), "tracker", Range::linear(0.0, 1.0))
                .default(0.0)
                .unit(Unit::Percent)
                .group("Kit")
                .smooth(Smooth::Off),
            play: BoolParam::new(ParamId(21), "play", false).group("Groove"),
            strips: core::array::from_fn(PieceParams::new),
        }
    }
}
