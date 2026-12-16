//! Strata's parameter table. Ids are FOREVER — pick once, never reuse
//! or renumber.
//!
//! ```text
//!   [ the transfer, live: it bends as the caps charge and the rail sags ]
//!   STATE  I  II  III  IV  V
//!   GAIN   VOLTAGE   BASS   TREBLE   VOLUME   MIX
//!   quality: ADAA [OFF|1ST|2ND]  OVERSAMPLING [1×…16×]  FILTER [LINEAR|MINIMUM]  BIAS
//! ```

use stave::prelude::*;

param_enum! {
    /// The five states (Eons-inspired):
    /// I    rounded, compressed silicon
    /// II   bass-heavy crunch
    /// III  dynamic germanium
    /// IV   LED clipping behind a high cut
    /// V    hard silicon into LED + silicon diodes
    pub const STATES: State = ["I", "II", "III", "IV", "V"];
}

/// What each state is, for the face.
pub const STATE_NAMES: [&str; 5] = ["SILICON", "LOW", "GERMANIUM", "LED", "RIOT"];

param_enum! {
    /// Antiderivative anti-aliasing on every nonlinearity: off, the
    /// first-order (rectangular) kernel, or the second-order
    /// (triangular) kernel. Exact antiderivatives at both orders.
    pub const ADAA_ORDERS: AdaaOrderP = ["OFF", "1ST", "2ND"];
}

param_enum! {
    /// How many times faster the fuzz core runs than the host.
    pub const FACTORS: Factor = ["1×", "2×", "4×", "8×", "16×"];
}

/// The factor each FACTORS position means.
pub const FACTOR_VALUES: [u32; 5] = [1, 2, 4, 8, 16];

param_enum! {
    /// The resampling filters: linear phase (Kaiser half-bands,
    /// symmetric, the reference) or minimum phase (elliptic allpass
    /// half-bands, no pre-ring). The plugin's latency stays constant.
    pub const PHASES: Phase = ["LINEAR", "MINIMUM"];
}

#[derive(Params)]
pub struct StrataParams {
    /// Output trim (host-side; not on the face).
    pub output: FloatParam,
    pub bypass: BoolParam,
    pub state: EnumParam<State>,
    /// Q1's drive, 0..1 over the state's range.
    pub gain: FloatParam,
    /// The supply: 3 V (gated sputter) … 18 V (wide open).
    pub voltage: FloatParam,
    /// Active shelves, ±15 dB.
    pub bass: FloatParam,
    pub treble: FloatParam,
    pub volume: FloatParam,
    /// Clean dry ↔ fuzz, phase-aligned.
    pub mix: FloatParam,
    pub adaa: EnumParam<AdaaOrderP>,
    pub oversampling: EnumParam<Factor>,
    pub filter: EnumParam<Phase>,
    /// Operating-point trim, −1 (toward cutoff) … +1 (toward saturation).
    pub bias: FloatParam,
}

impl Default for StrataParams {
    fn default() -> Self {
        Self {
            output: FloatParam::new(ParamId(1), "output", Range::linear(-24.0, 24.0))
                .unit(Unit::Db)
                .group("Output")
                .smooth(Smooth::ms(5.0)),
            bypass: BoolParam::bypass(ParamId(2), "bypass").group("Output"),
            state: EnumParam::new(ParamId(3), "state", State(0)).group("Fuzz"),
            gain: FloatParam::new(ParamId(4), "gain", Range::linear(0.0, 1.0))
                .default(0.6)
                .unit(Unit::Percent)
                .group("Fuzz")
                .smooth(Smooth::ms(20.0)),
            voltage: FloatParam::new(ParamId(5), "voltage", Range::linear(3.0, 18.0))
                .default(9.0)
                .unit(Unit::Plain { decimals: 1 })
                .group("Fuzz")
                .smooth(Smooth::ms(30.0)),
            bass: FloatParam::new(ParamId(6), "bass", Range::linear(-15.0, 15.0))
                .unit(Unit::Db)
                .group("Tone")
                .smooth(Smooth::ms(20.0)),
            treble: FloatParam::new(ParamId(7), "treble", Range::linear(-15.0, 15.0))
                .unit(Unit::Db)
                .group("Tone")
                .smooth(Smooth::ms(20.0)),
            volume: FloatParam::new(ParamId(8), "volume", Range::linear(-30.0, 12.0))
                .unit(Unit::Db)
                .group("Output")
                .smooth(Smooth::ms(10.0)),
            mix: FloatParam::new(ParamId(9), "mix", Range::linear(0.0, 1.0))
                .default(1.0)
                .unit(Unit::Percent)
                .group("Output")
                .smooth(Smooth::ms(10.0)),
            adaa: EnumParam::new(ParamId(10), "adaa", AdaaOrderP(1)).group("Quality"),
            oversampling: EnumParam::new(ParamId(11), "oversampling", Factor(2)).group("Quality"),
            filter: EnumParam::new(ParamId(12), "filter", Phase(0)).group("Quality"),
            bias: FloatParam::new(ParamId(13), "bias", Range::linear(-1.0, 1.0))
                .unit(Unit::Plain { decimals: 2 })
                .group("Fuzz")
                .smooth(Smooth::ms(30.0)),
        }
    }
}
