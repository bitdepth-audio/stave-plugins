//! Replica's stable host parameter table. Ids are FOREVER — pick once,
//! never reuse or renumber.
//!
//! ```text
//!   ┌ REPLICA (2U rack) ──────────────────────────────────────────────┐
//!   POWER  [MODEL ▾]  [  screen: model · ESR · IR  ]  [IR ▾]   BYPASS
//!   INPUT   MODEL on   OUTPUT        IR on   IR MIX   MIX
//! ```
//!
//! The two file choosers are stepped parameters: step 0 is "none", step
//! `k` the `k`th file of the captures folder as the face listed it when
//! it was chosen (library/catalog.rs). A session keeps the chosen PATH
//! (the plugin's extra state), so a renamed or added file never changes
//! what an old session loads.

use stave::prelude::*;

use crate::library::Shared;

/// Steps of a file chooser: "none" and up to 127 files.
pub const SLOTS: u32 = 128;

const SLOT_NAMES: [&str; SLOTS as usize] = [
    "NONE", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15",
    "16", "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30", "31",
    "32", "33", "34", "35", "36", "37", "38", "39", "40", "41", "42", "43", "44", "45", "46", "47",
    "48", "49", "50", "51", "52", "53", "54", "55", "56", "57", "58", "59", "60", "61", "62", "63",
    "64", "65", "66", "67", "68", "69", "70", "71", "72", "73", "74", "75", "76", "77", "78", "79",
    "80", "81", "82", "83", "84", "85", "86", "87", "88", "89", "90", "91", "92", "93", "94", "95",
    "96", "97", "98", "99", "100", "101", "102", "103", "104", "105", "106", "107", "108", "109", "110", "111",
    "112", "113", "114", "115", "116", "117", "118", "119", "120", "121", "122", "123", "124", "125", "126", "127",
];

/// A file chooser's step.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Slot(pub u32);

impl ParamEnum for Slot {
    const COUNT: u32 = SLOTS;
    fn from_index(i: u32) -> Self {
        Slot(i.min(SLOTS - 1))
    }
    fn to_index(self) -> u32 {
        self.0
    }
    fn name(i: u32) -> &'static str {
        SLOT_NAMES[(i as usize).min(SLOT_NAMES.len() - 1)]
    }
}

#[derive(Params)]
pub struct ReplicaParameters {
    /// Drive into the model, dB: at 0 dB a signal at the capture's send
    /// level drives the model as that level drove the hardware.
    pub input: FloatParam,
    /// Trim after everything.
    pub output: FloatParam,
    /// Dry against the whole chain (model and IR).
    pub mix: FloatParam,
    /// The framework gate owns click-free bypass.
    pub bypass: BoolParam,
    /// The model in or out (out: the dry signal, undriven).
    pub model_on: BoolParam,
    /// The impulse response in or out.
    pub ir_on: BoolParam,
    /// How much of the response against the model's output.
    pub ir_mix: FloatParam,
    /// The model file chooser.
    pub model_file: EnumParam<Slot>,
    /// The impulse-response file chooser.
    pub ir_file: EnumParam<Slot>,
    /// The engine's, the loader's and the face's common state.
    #[param(skip)]
    pub shared: Arc<Shared>,
}

impl Default for ReplicaParameters {
    fn default() -> Self {
        Self {
            input: FloatParam::new(ParamId(1), "input", Range::linear(-24.0, 24.0))
                .unit(Unit::Db)
                .group("Model")
                .smooth(Smooth::ms(20.0)),
            output: FloatParam::new(ParamId(2), "output", Range::linear(-24.0, 24.0))
                .unit(Unit::Db)
                .group("Output")
                .smooth(Smooth::ms(10.0)),
            mix: FloatParam::new(ParamId(3), "mix", Range::linear(0.0, 1.0))
                .default(1.0)
                .unit(Unit::Percent)
                .group("Output")
                .smooth(Smooth::ms(20.0)),
            bypass: BoolParam::bypass(ParamId(4), "bypass").group("Output"),
            model_on: BoolParam::new(ParamId(5), "model", true).names("OFF", "ON").group("Model"),
            ir_on: BoolParam::new(ParamId(6), "ir", true).names("OFF", "ON").group("IR"),
            ir_mix: FloatParam::new(ParamId(7), "ir mix", Range::linear(0.0, 1.0))
                .default(1.0)
                .unit(Unit::Percent)
                .group("IR")
                .smooth(Smooth::ms(20.0)),
            model_file: EnumParam::new(ParamId(8), "model file", Slot(0)).group("Model"),
            ir_file: EnumParam::new(ParamId(9), "ir file", Slot(0)).group("IR"),
            shared: Arc::new(Shared::default()),
        }
    }
}
