//! Contour's typed parameter table. Ids are FOREVER — pick once, never
//! reuse or renumber.
//!
//! ```text
//!   ┌──────────── the spectrum: bands, curve, resonance ────────────┐
//!   BAND n: TYPE ON SOLO │ FREQ GAIN Q SLOPE STEREO │ RANGE THR ATT REL
//!   RESONANCE: ON Δ │ DEPTH SHARP SELECT MIX ATT REL FOCUS │ OUTPUT
//! ```
//!
//! A host needs a fixed parameter set, so the bands are a fixed bank of
//! [`BANDS`] slots. A slot's USED flag is what the face's add and delete
//! move: an unused slot costs nothing and is not drawn.

use stave::prelude::*;

/// The bank of band slots.
pub const BANDS: usize = 8;

param_enum! {
    /// A band's filter.
    pub const TYPE: BandType = ["BELL", "LO SHELF", "HI SHELF", "NOTCH", "LO CUT", "HI CUT"];
}

param_enum! {
    /// A cut's slope, dB per octave.
    pub const SLOPE: Slope = ["12", "24", "36", "48"];
}

param_enum! {
    /// Where in the stereo image a band works: both channels, one,
    /// the mid or the side.
    pub const STEREO: Stereo = ["ST", "L", "R", "M", "S"];
}

/// One band slot.
#[derive(Params)]
pub struct Band {
    /// The slot holds a band (the face's add and delete).
    pub used: BoolParam,
    /// The band is switched in (a used band can be switched out and keep
    /// its settings).
    pub on: BoolParam,
    pub kind: EnumParam<BandType>,
    pub freq: FloatParam,
    /// Bells and shelves; cuts and notches ignore it.
    pub gain: FloatParam,
    /// Width of a bell or notch, the knee of a shelf, the resonance of a
    /// cut (a steep cut is Butterworth at 0.71).
    pub q: FloatParam,
    /// Cuts only.
    pub slope: EnumParam<Slope>,
    pub stereo: EnumParam<Stereo>,
    /// Listen to just this band's region (a band-pass at its frequency).
    pub solo: BoolParam,
    /// Dynamics: how far the gain moves when the band's own region is
    /// loud (negative ducks it, positive lifts it). 0 = static.
    pub range: FloatParam,
    /// The level (dBFS of a sine in the band) the gain starts moving at.
    pub threshold: FloatParam,
    pub attack: FloatParam,
    pub release: FloatParam,
}

/// A name for every slot: `name!("freq")` is `["b1 freq", …]`.
macro_rules! names {
    ($f:literal) => {
        [
            concat!("b1 ", $f),
            concat!("b2 ", $f),
            concat!("b3 ", $f),
            concat!("b4 ", $f),
            concat!("b5 ", $f),
            concat!("b6 ", $f),
            concat!("b7 ", $f),
            concat!("b8 ", $f),
        ]
    };
}

/// A slot's ids: `BAND_ID + BAND_STRIDE · slot + field`.
pub(super) const BAND_ID: u32 = 100;
pub(super) const BAND_STRIDE: u32 = 20;

/// What a fresh slot holds: (used, type, freq, gain, q, stereo, range,
/// threshold). The first four are the opening curve; the rest are where
/// a newly added band lands, spread across the spectrum.
type Slot = (bool, u32, f64, f64, f64, u32, f64, f64);
const SLOT: [Slot; BANDS] = [
    (true, 4, 38.0, 0.0, 0.71, 0, 0.0, -30.0),
    (true, 0, 240.0, -2.5, 1.3, 0, -5.0, -34.0),
    (true, 0, 2_900.0, 1.5, 0.9, 0, 0.0, -30.0),
    (true, 2, 9_500.0, 2.5, 0.71, 4, 0.0, -30.0),
    (false, 0, 110.0, 0.0, 1.0, 0, 0.0, -30.0),
    (false, 0, 700.0, 0.0, 1.0, 0, 0.0, -30.0),
    (false, 0, 1_400.0, 0.0, 1.0, 0, 0.0, -30.0),
    (false, 0, 5_000.0, 0.0, 1.0, 0, 0.0, -30.0),
];

fn band(k: usize) -> Band {
    let id = |field: u32| ParamId(BAND_ID + BAND_STRIDE * k as u32 + field);
    let (used, kind, freq, gain, q, stereo, range, threshold) = SLOT[k];
    Band {
        used: BoolParam::new(id(0), names!("used")[k], used).group("Bands").names("EMPTY", "USED"),
        on: BoolParam::new(id(1), names!("on")[k], true).group("Bands").names("OFF", "ON"),
        kind: EnumParam::new(id(2), names!("type")[k], BandType(kind)).group("Bands"),
        freq: FloatParam::new(id(3), names!("freq")[k], Range::log(20.0, 20_000.0)).default(freq).unit(Unit::Hz).group("Bands"),
        gain: FloatParam::new(id(4), names!("gain")[k], Range::linear(-30.0, 30.0)).default(gain).unit(Unit::Db).group("Bands"),
        q: FloatParam::new(id(5), names!("q")[k], Range::log(0.1, 30.0))
            .default(q)
            .unit(Unit::Plain { decimals: 2 })
            .group("Bands"),
        slope: EnumParam::new(id(6), names!("slope")[k], Slope(1)).group("Bands"),
        stereo: EnumParam::new(id(7), names!("stereo")[k], Stereo(stereo)).group("Bands"),
        solo: BoolParam::new(id(8), names!("solo")[k], false).group("Bands").names("OFF", "SOLO"),
        range: FloatParam::new(id(9), names!("range")[k], Range::linear(-24.0, 24.0)).default(range).unit(Unit::Db).group("Dynamics"),
        threshold: FloatParam::new(id(10), names!("threshold")[k], Range::linear(-60.0, 0.0))
            .default(threshold)
            .unit(Unit::Db)
            .group("Dynamics"),
        attack: FloatParam::new(id(11), names!("attack")[k], Range::log(0.5, 200.0)).default(8.0).unit(Unit::Ms).group("Dynamics"),
        release: FloatParam::new(id(12), names!("release")[k], Range::log(10.0, 2_000.0))
            .default(140.0)
            .unit(Unit::Ms)
            .group("Dynamics"),
    }
}

#[derive(Params)]
pub struct ContourParams {
    pub output: FloatParam,
    /// The framework gate owns click-free, latency-matched bypass.
    pub bypass: BoolParam,
    /// Resonance control in or out.
    pub resonance: BoolParam,
    /// How hard resonances are pulled down (the slope and the most it
    /// takes from any one).
    pub depth: FloatParam,
    /// How narrow a peak has to be to count: high hears only sharp
    /// whistles, low also broad honks.
    pub sharpness: FloatParam,
    /// How far a peak has to stand out before it is touched.
    pub selectivity: FloatParam,
    /// Processed ↔ unprocessed, inside resonance control.
    pub res_mix: FloatParam,
    pub res_attack: FloatParam,
    pub res_release: FloatParam,
    /// The range resonance control works in.
    pub focus_low: FloatParam,
    pub focus_high: FloatParam,
    /// Listen to what resonance control removes.
    pub delta: BoolParam,
    #[param(group)]
    pub bands: [Band; BANDS],
}

impl Default for ContourParams {
    fn default() -> Self {
        let unit = || Range::linear(0.0, 1.0);
        Self {
            output: FloatParam::new(ParamId(1), "output", Range::linear(-24.0, 12.0))
                .default(0.0)
                .unit(Unit::Db)
                .group("Output")
                .role(Role::Gain)
                .smooth(Smooth::ms(5.0)),
            bypass: BoolParam::bypass(ParamId(2), "bypass").group("Output"),
            resonance: BoolParam::new(ParamId(3), "resonance", true).group("Resonance").names("OFF", "ON"),
            depth: FloatParam::new(ParamId(4), "depth", unit()).default(0.5).unit(Unit::Percent).group("Resonance").role(Role::Depth),
            sharpness: FloatParam::new(ParamId(5), "sharpness", unit()).default(0.6).unit(Unit::Percent).group("Resonance"),
            selectivity: FloatParam::new(ParamId(6), "selectivity", unit()).default(0.35).unit(Unit::Percent).group("Resonance"),
            res_mix: FloatParam::new(ParamId(7), "res mix", unit()).default(1.0).unit(Unit::Percent).group("Resonance").role(Role::Mix),
            res_attack: FloatParam::new(ParamId(8), "res attack", Range::log(0.5, 100.0)).default(5.0).unit(Unit::Ms).group("Resonance"),
            res_release: FloatParam::new(ParamId(9), "res release", Range::log(10.0, 1_000.0))
                .default(80.0)
                .unit(Unit::Ms)
                .group("Resonance"),
            focus_low: FloatParam::new(ParamId(10), "focus low", Range::log(20.0, 20_000.0))
                .default(400.0)
                .unit(Unit::Hz)
                .group("Resonance"),
            focus_high: FloatParam::new(ParamId(11), "focus high", Range::log(20.0, 20_000.0))
                .default(12_000.0)
                .unit(Unit::Hz)
                .group("Resonance"),
            delta: BoolParam::new(ParamId(12), "delta", false).group("Resonance").names("OFF", "DELTA"),
            bands: core::array::from_fn(band),
        }
    }
}
