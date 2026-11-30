//! Alnico's typed parameter table. Ids are FOREVER — pick once, never
//! reuse or renumber.

use stave::prelude::*;

param_enum! {
    /// Which instrument is on the bench: a six-string guitar (25.5"
    /// scale, 10–46), or a four- or five-string bass (34", 45–105/130).
    pub const INSTRUMENTS: Instrument = ["GUITAR", "BASS 4", "BASS 5"];
}

param_enum! {
    /// The tuning, as semitones down from standard on every string (the
    /// DROP tunings drop the lowest string a further whole tone).
    pub const TUNINGS: Tuning = ["STANDARD", "DROP D", "D STD", "DROP C", "C STD", "DROP B", "B STD"];
}

param_enum! {
    /// Where the pickup sits along the string.
    pub const POSITIONS: Position = ["NECK", "MIDDLE", "BRIDGE"];
}

param_enum! {
    /// The pickup: one coil (a single-coil's narrow window, low
    /// inductance, a bright resonance) or two side by side (a
    /// humbucker: two sensing points, high inductance, a darker peak).
    pub const COILS: Coil = ["SINGLE", "HUMBUCKER"];
}

param_enum! {
    /// What strikes the string: a plectrum (narrow, hard) or a finger
    /// (wide, soft).
    pub const ATTACKS: Attack = ["PICK", "FINGER"];
}

param_enum! {
    /// What an overlapping note on the same string does: re-pick it
    /// (OFF), hammer on / pull off (HAMMER: the new fret sounds without a
    /// new pick), or slide the finger to it (SLIDE: the pitch glides).
    pub const LEGATOS: Legato = ["OFF", "HAMMER", "SLIDE"];
}

#[derive(Params)]
pub struct AlnicoParams {
    /// Guitar or bass.
    pub instrument: EnumParam<Instrument>,
    pub tuning: EnumParam<Tuning>,
    /// Pickup position along the string.
    pub position: EnumParam<Position>,
    /// Single coil or humbucker.
    pub coil: EnumParam<Coil>,
    /// The guitar's tone pot: 10 is wide open, 0 swings the tone cap
    /// across the pickup (the resonance falls and flattens).
    pub tone: FloatParam,
    /// Cable run to the DI box: its capacitance loads the pickup and
    /// lowers the resonance.
    pub cable: FloatParam,
    /// Pick or finger.
    pub attack: EnumParam<Attack>,
    /// Where along the string it is struck, from the bridge.
    pub pluck: FloatParam,
    /// The plectrum's edge: soft and round to hard and thin.
    pub bite: FloatParam,
    /// Palm mute: the heel of the hand on the strings at the bridge
    /// (also keyswitch C0 while held).
    pub mute: FloatParam,
    /// String age: new strings ring bright and long, old ones go dull.
    pub age: FloatParam,
    pub legato: EnumParam<Legato>,
    /// How long a SLIDE takes.
    pub glide: FloatParam,
    /// Chords spread across the strings like a downstroke.
    pub strum: FloatParam,
    /// How different each pick is from the last (round robin).
    pub vary: FloatParam,
    /// The hand on the strings after a note is let go: how quickly the
    /// fretting hand's release damps it.
    pub release: FloatParam,
    /// Pitch bend range (semitones).
    pub bend: FloatParam,
    /// Output trim (a DI's level; the instrument is mono, sent to both
    /// channels).
    pub output: FloatParam,
    pub bypass: BoolParam,
}

impl Default for AlnicoParams {
    fn default() -> Self {
        AlnicoParams {
            instrument: EnumParam::new(ParamId(3), "instrument", Instrument(0)).group("Instrument"),
            tuning: EnumParam::new(ParamId(4), "tuning", Tuning(0)).group("Instrument"),
            position: EnumParam::new(ParamId(5), "position", Position(2)).group("Pickup"),
            coil: EnumParam::new(ParamId(6), "coil", Coil(1)).group("Pickup"),
            tone: FloatParam::new(ParamId(7), "tone", Range::linear(0.0, 10.0))
                .default(10.0)
                .unit(Unit::Plain { decimals: 1 })
                .group("Pickup")
                .smooth(Smooth::Off),
            cable: FloatParam::new(ParamId(8), "cable", Range::log(0.5, 15.0))
                .default(3.0)
                .unit(Unit::Custom { label: "m", decimals: 1 })
                .group("Pickup")
                .smooth(Smooth::Off),
            attack: EnumParam::new(ParamId(9), "attack", Attack(0)).group("Hand"),
            pluck: FloatParam::new(ParamId(10), "pluck", Range::linear(20.0, 250.0))
                .default(90.0)
                .unit(Unit::Custom { label: "mm", decimals: 0 })
                .group("Hand")
                .smooth(Smooth::Off),
            bite: FloatParam::new(ParamId(11), "bite", Range::linear(0.0, 1.0))
                .default(0.6)
                .unit(Unit::Percent)
                .group("Hand")
                .smooth(Smooth::Off),
            mute: FloatParam::new(ParamId(12), "mute", Range::linear(0.0, 1.0))
                .default(0.0)
                .unit(Unit::Percent)
                .group("Hand")
                .smooth(Smooth::Off),
            age: FloatParam::new(ParamId(13), "age", Range::linear(0.0, 1.0))
                .default(0.25)
                .unit(Unit::Percent)
                .group("Instrument")
                .smooth(Smooth::Off),
            legato: EnumParam::new(ParamId(14), "legato", Legato(1)).group("Hand"),
            glide: FloatParam::new(ParamId(15), "glide", Range::log(10.0, 600.0))
                .default(90.0)
                .unit(Unit::Ms)
                .group("Hand")
                .smooth(Smooth::Off),
            strum: FloatParam::new(ParamId(16), "strum", Range::linear(0.0, 60.0))
                .default(8.0)
                .unit(Unit::Ms)
                .group("Hand")
                .smooth(Smooth::Off),
            vary: FloatParam::new(ParamId(17), "vary", Range::linear(0.0, 1.0))
                .default(0.5)
                .unit(Unit::Percent)
                .group("Hand")
                .smooth(Smooth::Off),
            release: FloatParam::new(ParamId(18), "release", Range::log(20.0, 2_000.0))
                .default(120.0)
                .unit(Unit::Ms)
                .group("Hand")
                .smooth(Smooth::Off),
            bend: FloatParam::new(ParamId(19), "bend", Range::linear(1.0, 12.0))
                .default(2.0)
                .unit(Unit::Custom { label: "st", decimals: 0 })
                .group("Hand")
                .smooth(Smooth::Off),
            output: FloatParam::new(ParamId(1), "output", Range::linear(-24.0, 12.0))
                .default(0.0)
                .unit(Unit::Db)
                .group("Output")
                .smooth(Smooth::ms(5.0)),
            bypass: BoolParam::bypass(ParamId(2), "bypass").group("Output"),
        }
    }
}
