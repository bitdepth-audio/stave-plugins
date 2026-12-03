//! Streak's typed parameter table. Ids are FOREVER — pick once, never
//! reuse or renumber.
//!
//! ```text
//!   ┌──────────── the window: grains as bars, before ▸ after ────────────┐
//!   LOW  HIGH     [SORT BY]  [DIRECTION]     STREAK  ANGLE     MIX
//!   [SYNC|LIVE]  [WINDOW]  LIVE  GRAIN
//!   advanced: [MASK BY]  SEED  FREE  (glue) (freeze)
//! ```

use stave::prelude::*;

param_enum! {
    /// The four measurements every grain carries (the "pixel's" keys):
    /// LOUD    level (RMS, dB)
    /// BRIGHT  RMS frequency — the spectrum's second moment, from the
    ///         derivative's energy over the signal's
    /// PITCH   YIN fundamental
    /// NOISE   YIN aperiodicity: 0 a clean tone, 1 noise
    pub const KEYS: Key = ["LOUD", "BRIGHT", "PITCH", "NOISE"];
}

param_enum! {
    /// How a span is re-laid:
    /// UP      ascending (a swell, a sweep up)
    /// DOWN    descending
    /// PEAK    rise to the span's largest, then fall
    /// RANDOM  a seeded shuffle (SEED)
    pub const DIRECTIONS: Direction = ["UP", "DOWN", "PEAK", "RANDOM"];
}

param_enum! {
    /// SYNC: a tempo-synced window, played back sorted one window late
    /// (a beat repeat). LIVE: a short window, played sorted in place.
    /// Both run at the plugin's constant, host-compensated 250 ms.
    pub const MODES: Mode = ["SYNC", "LIVE"];
}

param_enum! {
    /// The SYNC window, in note values (4/4: a bar is four beats).
    pub const DIVISIONS: Division = ["1/16", "1/8", "1/4", "1/2", "1 BAR", "2 BARS"];
}

/// Beats per DIVISION step.
pub const DIVISION_BEATS: [f64; 6] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0];

#[derive(Params)]
pub struct StreakParams {
    /// Output trim (host-side; not on the face).
    pub output: FloatParam,
    pub bypass: BoolParam,
    /// The mask's interval on the MASK BY key, 0..1 of its scale.
    pub low: FloatParam,
    pub high: FloatParam,
    /// What each span is sorted by.
    pub sort: EnumParam<Key>,
    pub direction: EnumParam<Direction>,
    /// Grain length: windowed (Hann), overlapping by half. A window
    /// always holds at least three grains, so a grain longer than half
    /// the window plays at half the window (the face shows the count).
    pub grain: FloatParam,
    pub mode: EnumParam<Mode>,
    /// The SYNC window.
    pub window: EnumParam<Division>,
    /// The LIVE window.
    pub live: FloatParam,
    /// Clean dry ↔ the sorted stream (bit-exact dry at 0).
    pub mix: FloatParam,
    /// Stereo shear: the right channel's mask slides later by up to half
    /// a streak, so its streaks start after the left's — a diagonal.
    pub angle: FloatParam,
    /// The longest span, as a fraction of the window's grains.
    pub streak: FloatParam,
    /// The key the mask reads (advanced): sort by one key inside
    /// regions chosen by another.
    pub mask: EnumParam<Key>,
    /// RANDOM's seed (advanced).
    pub seed: FloatParam,
    /// Hold the window playing now and loop it, re-sorted every pass.
    pub freeze: BoolParam,
    /// Resample each sorted grain slightly (±3 semitones at most) so a
    /// span's pitch is one smooth ramp (advanced; off by default).
    pub glue: BoolParam,
    /// SYNC's window when the host sends no tempo (advanced).
    pub free: FloatParam,
}

impl Default for StreakParams {
    fn default() -> Self {
        let unit = || Range::linear(0.0, 1.0);
        Self {
            output: FloatParam::new(ParamId(1), "output", Range::linear(-24.0, 24.0))
                .unit(Unit::Db)
                .group("Output")
                .smooth(Smooth::ms(5.0)),
            bypass: BoolParam::bypass(ParamId(2), "bypass").group("Output"),
            low: FloatParam::new(ParamId(3), "low", unit()).default(0.3).unit(Unit::Percent).group("Mask"),
            high: FloatParam::new(ParamId(4), "high", unit()).default(0.9).unit(Unit::Percent).group("Mask"),
            sort: EnumParam::new(ParamId(5), "sort", Key(0)).group("Sort"),
            direction: EnumParam::new(ParamId(6), "direction", Direction(0)).group("Sort"),
            grain: FloatParam::new(ParamId(7), "grain", Range::log(2.0, 200.0))
                .default(40.0)
                .unit(Unit::Ms)
                .group("Time"),
            mode: EnumParam::new(ParamId(8), "mode", Mode(0)).group("Time"),
            window: EnumParam::new(ParamId(9), "window", Division(2)).group("Time"),
            live: FloatParam::new(ParamId(10), "live", Range::log(20.0, 250.0))
                .default(120.0)
                .unit(Unit::Ms)
                .group("Time"),
            mix: FloatParam::new(ParamId(11), "mix", unit())
                .default(1.0)
                .unit(Unit::Percent)
                .group("Output")
                .smooth(Smooth::ms(10.0)),
            angle: FloatParam::new(ParamId(12), "angle", unit()).default(0.0).unit(Unit::Percent).group("Sort"),
            streak: FloatParam::new(ParamId(13), "streak", Range::log(0.02, 1.0))
                .default(1.0)
                .unit(Unit::Percent)
                .group("Sort"),
            mask: EnumParam::new(ParamId(14), "mask", Key(0)).group("Mask"),
            seed: FloatParam::new(ParamId(15), "seed", Range::linear(0.0, 99.0))
                .default(0.0)
                .unit(Unit::Plain { decimals: 0 })
                .group("Sort"),
            freeze: BoolParam::new(ParamId(16), "freeze", false).group("Time").names("RUN", "FROZEN"),
            glue: BoolParam::new(ParamId(17), "glue", false).group("Sort").names("OFF", "GLUE"),
            free: FloatParam::new(ParamId(18), "free", Range::log(60.0, 8_000.0))
                .default(500.0)
                .unit(Unit::Ms)
                .group("Time"),
        }
    }
}
