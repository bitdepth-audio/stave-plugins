//! Halo's stable host parameter table. Ids are FOREVER.

use stave::prelude::*;

use cab::CabLibrary;

param_enum! {
    /// The cab's impulse response: the three factory cabinets, or the
    /// user's file (loaded from the CAB page; the session keeps it).
    pub const CAB_IMPULSES: CabImpulse = ["LUMEN", "CORONA", "NIMBUS", "USER"];
}

pub const DEFAULT_PREAMP_GAIN_DECIBELS: f64 = 6.0;

#[derive(Params)]
pub struct HaloParameters {
    pub preamp_gain: FloatParam,
    pub bass_tone: FloatParam,
    pub midrange_tone: FloatParam,
    pub treble_tone: FloatParam,
    pub headroom: FloatParam,
    pub bloom: FloatParam,
    pub reserve: FloatParam,
    pub response: FloatParam,
    pub output_level: FloatParam,
    pub bypass: BoolParam,
    /// Input trim, before the pedals and the head.
    pub input_level: FloatParam,
    /// STILL, the opto compressor in front: its footswitch, how far the
    /// program lights the cell, and the make-up after it.
    pub still_on: BoolParam,
    pub still_peak: FloatParam,
    pub still_level: FloatParam,
    /// DRIFT, the bucket-brigade chorus after it: footswitch, sweep rate,
    /// depth, and the wet line against the dry (all wet: vibrato).
    pub drift_on: BoolParam,
    pub drift_rate: FloatParam,
    pub drift_depth: FloatParam,
    pub drift_mix: FloatParam,
    /// CAB: the cabinet after the head. On for a new instance; a session
    /// saved before the cab existed loads with it off.
    pub cab_on: BoolParam,
    pub cab_ir: EnumParam<CabImpulse>,
    pub cab_low_cut: FloatParam,
    pub cab_high_cut: FloatParam,
    pub cab_mix: FloatParam,
    /// The cab's engine, loader and face state.
    #[param(skip)]
    pub cab_library: Arc<CabLibrary>,
}

impl Default for HaloParameters {
    fn default() -> Self {
        let tone = |id, name, default| {
            FloatParam::new(ParamId(id), name, Range::linear(0.0, 10.0))
                .default(default)
                .unit(Unit::Plain { decimals: 1 })
                .group("Tone")
        };
        let dynamics = |id, name, default| {
            FloatParam::new(ParamId(id), name, Range::linear(0.0, 1.0))
                .default(default)
                .group("Dynamics")
        };
        Self {
            output_level: FloatParam::new(ParamId(1), "output", Range::linear(-24.0, 24.0))
                .unit(Unit::Db)
                .group("Output")
                .smooth(Smooth::ms(5.0)),
            bypass: BoolParam::bypass(ParamId(2), "bypass").group("Output"),
            preamp_gain: FloatParam::new(ParamId(3), "gain", Range::linear(0.0, 18.0))
                .default(DEFAULT_PREAMP_GAIN_DECIBELS)
                .unit(Unit::Db)
                .group("Preamp")
                .smooth(Smooth::ms(8.0)),
            bass_tone: tone(4, "bass", 5.5),
            midrange_tone: tone(5, "mid", 6.0),
            treble_tone: tone(6, "treble", 5.5),
            headroom: dynamics(7, "headroom", 0.7),
            bloom: dynamics(8, "bloom", 0.45),
            reserve: dynamics(9, "reserve", 0.7),
            response: dynamics(10, "response", 0.6),
            input_level: FloatParam::new(ParamId(11), "input", Range::linear(-24.0, 24.0))
                .unit(Unit::Db)
                .group("Output")
                .smooth(Smooth::ms(5.0)),
            still_on: BoolParam::new(ParamId(12), "still", false).group("Still"),
            still_peak: FloatParam::new(ParamId(13), "peak", Range::linear(0.0, 1.0))
                .default(0.4)
                .group("Still")
                .smooth(Smooth::ms(20.0)),
            still_level: FloatParam::new(ParamId(14), "level", Range::linear(-12.0, 18.0))
                .default(0.0)
                .unit(Unit::Db)
                .group("Still")
                .smooth(Smooth::ms(20.0)),
            drift_on: BoolParam::new(ParamId(15), "drift", false).group("Drift"),
            drift_rate: FloatParam::new(ParamId(16), "rate", Range::log(0.1, 8.0))
                .default(0.8)
                .unit(Unit::Hz)
                .group("Drift")
                .smooth(Smooth::ms(20.0)),
            drift_depth: FloatParam::new(ParamId(17), "depth", Range::linear(0.0, 1.0))
                .default(0.5)
                .group("Drift")
                .smooth(Smooth::ms(20.0)),
            drift_mix: FloatParam::new(ParamId(18), "drift mix", Range::linear(0.0, 1.0))
                .default(0.5)
                .unit(Unit::Percent)
                .group("Drift")
                .smooth(Smooth::ms(20.0)),
            cab_on: BoolParam::new(ParamId(19), "cab", true).group("Cab").names("OFF", "ON"),
            cab_ir: EnumParam::new(ParamId(20), "ir", CabImpulse(0)).group("Cab"),
            cab_low_cut: FloatParam::new(ParamId(21), "low cut", Range::log(20.0, 300.0))
                .default(20.0)
                .unit(Unit::Hz)
                .group("Cab")
                .smooth(Smooth::ms(20.0)),
            cab_high_cut: FloatParam::new(ParamId(22), "high cut", Range::log(2_000.0, 20_000.0))
                .default(20_000.0)
                .unit(Unit::Hz)
                .group("Cab")
                .smooth(Smooth::ms(20.0)),
            cab_mix: FloatParam::new(ParamId(23), "cab mix", Range::linear(0.0, 1.0))
                .default(1.0)
                .unit(Unit::Percent)
                .group("Cab")
                .smooth(Smooth::ms(20.0)),
            cab_library: Arc::new(CabLibrary::new(&crate::cab::CABINETS, &crate::cab::HEAD)),
        }
    }
}
