//! The instruments as built — scale, strings, pickups, circuit — and
//! the fretting hand: which string and fret a MIDI note is played on.
//!
//! A guitar is not a keyboard: every note lives on a string, one note
//! per string, and the same pitch can be played in several places. The
//! hand keeps a position on the neck and reaches for the nearest fret
//! on a free string, the way a player does; a note on a string already
//! sounding takes that string over (the old note stops).

/// One string as built: its open pitch (MIDI key in standard tuning),
/// the stiffness it brings (Fletcher's inharmonicity `B` when open; a
/// fretted string is shorter, so `B` grows as `(L₀/L)²`), and how long
/// its fundamental and its 2 kHz region ring when new (T60, seconds).
#[derive(Copy, Clone, Debug)]
pub struct StringSpec {
    pub open_key: i16,
    pub b_open: f64,
    pub t60_low: f64,
    pub t60_high: f64,
    /// Wound strings scrape under a pick; plain ones do not.
    pub wound: bool,
}

/// A pickup coil's electrical make: inductance (H), DC resistance (Ω),
/// self-capacitance (F) and the pots it sits on (Ω, F).
#[derive(Copy, Clone, Debug)]
pub struct CoilSpec {
    pub inductance: f64,
    pub resistance: f64,
    pub capacitance: f64,
    pub pot: f64,
    pub tone_cap: f64,
}

/// An instrument as built.
#[derive(Copy, Clone, Debug)]
pub struct Build {
    pub strings: &'static [StringSpec],
    /// Nut to bridge saddle, mm.
    pub scale_mm: f64,
    pub frets: i16,
    /// Pickup centres from the bridge (NECK, MIDDLE, BRIDGE), mm.
    pub pickups_mm: [f64; 3],
    /// A humbucker's two coils sit this far apart, mm.
    pub coil_spacing_mm: f64,
    pub single: CoilSpec,
    pub humbucker: CoilSpec,
    /// How far the attack pitch-glide (tension modulation) starts
    /// sharp at full velocity, cents.
    pub attack_glide_cents: f32,
    /// The magnetic nonlinearity's reach at full velocity: string
    /// displacement over pole distance.
    pub reach: f32,
    /// Output scaling: a bass's heavier strings and hotter pickups put
    /// more voltage into the DI.
    pub level: f32,
}

// Decay targets are the defaults the reference comparison tunes
// (plugins/alnico/docs/reference.md): the fundamentals of an electric
// guitar's wound strings ring for tens of seconds (~2–3 dB/s); the
// 1–3 kHz region of a new set falls at ~15–35 dB/s.
const GUITAR_STRINGS: [StringSpec; 6] = [
    StringSpec { open_key: 40, b_open: 1.3e-4, t60_low: 30.0, t60_high: 3.2, wound: true },
    StringSpec { open_key: 45, b_open: 9.0e-5, t60_low: 28.0, t60_high: 3.2, wound: true },
    StringSpec { open_key: 50, b_open: 5.0e-5, t60_low: 25.0, t60_high: 3.2, wound: true },
    StringSpec { open_key: 55, b_open: 1.1e-4, t60_low: 20.0, t60_high: 3.4, wound: false },
    StringSpec { open_key: 59, b_open: 4.5e-5, t60_low: 16.0, t60_high: 3.4, wound: false },
    StringSpec { open_key: 64, b_open: 1.7e-5, t60_low: 14.0, t60_high: 3.4, wound: false },
];

const BASS4_STRINGS: [StringSpec; 4] = [
    StringSpec { open_key: 28, b_open: 2.1e-4, t60_low: 20.0, t60_high: 1.8, wound: true },
    StringSpec { open_key: 33, b_open: 1.8e-4, t60_low: 18.0, t60_high: 1.8, wound: true },
    StringSpec { open_key: 38, b_open: 1.5e-4, t60_low: 15.0, t60_high: 1.8, wound: true },
    StringSpec { open_key: 43, b_open: 1.3e-4, t60_low: 12.0, t60_high: 1.8, wound: true },
];

const BASS5_STRINGS: [StringSpec; 5] = [
    StringSpec { open_key: 23, b_open: 3.2e-4, t60_low: 20.0, t60_high: 1.6, wound: true },
    StringSpec { open_key: 28, b_open: 2.1e-4, t60_low: 20.0, t60_high: 1.8, wound: true },
    StringSpec { open_key: 33, b_open: 1.8e-4, t60_low: 18.0, t60_high: 1.8, wound: true },
    StringSpec { open_key: 38, b_open: 1.5e-4, t60_low: 15.0, t60_high: 1.8, wound: true },
    StringSpec { open_key: 43, b_open: 1.3e-4, t60_low: 12.0, t60_high: 1.8, wound: true },
];

/// A Strat-like single coil (2.4 H, 6 kΩ, 250 k pots, 22 nF tone cap)
/// and a PAF-like humbucker (4.2 H, 8.2 kΩ, 500 k pots).
const GUITAR_SINGLE: CoilSpec =
    CoilSpec { inductance: 2.4, resistance: 6_000.0, capacitance: 110e-12, pot: 250e3, tone_cap: 22e-9 };
const GUITAR_HUMBUCKER: CoilSpec =
    CoilSpec { inductance: 4.2, resistance: 8_200.0, capacitance: 130e-12, pot: 500e3, tone_cap: 22e-9 };
/// A J-style bass single coil and a passive bass humbucker.
const BASS_SINGLE: CoilSpec =
    CoilSpec { inductance: 3.2, resistance: 7_000.0, capacitance: 120e-12, pot: 250e3, tone_cap: 47e-9 };
const BASS_HUMBUCKER: CoilSpec =
    CoilSpec { inductance: 4.6, resistance: 9_000.0, capacitance: 150e-12, pot: 250e3, tone_cap: 47e-9 };

pub const GUITAR: Build = Build {
    strings: &GUITAR_STRINGS,
    scale_mm: 648.0,
    frets: 22,
    pickups_mm: [160.0, 98.0, 42.0],
    coil_spacing_mm: 18.0,
    single: GUITAR_SINGLE,
    humbucker: GUITAR_HUMBUCKER,
    attack_glide_cents: 7.0,
    reach: 0.22,
    level: 1.0,
};

pub const BASS4: Build = Build {
    strings: &BASS4_STRINGS,
    scale_mm: 864.0,
    frets: 21,
    pickups_mm: [210.0, 150.0, 96.0],
    coil_spacing_mm: 20.0,
    single: BASS_SINGLE,
    humbucker: BASS_HUMBUCKER,
    attack_glide_cents: 12.0,
    reach: 0.25,
    level: 6.0,
};

pub const BASS5: Build = Build { strings: &BASS5_STRINGS, ..BASS4 };

/// The most strings any build has.
pub const MAX_STRINGS: usize = 6;

/// Semitones each string is tuned down from standard, lowest first,
/// for `tuning` (the param's index). Drop tunings take the lowest
/// string a further whole tone.
pub fn tuning_offsets(tuning: usize) -> (i16, i16) {
    // (every string down, extra on the lowest)
    match tuning {
        1 => (0, 2),
        2 => (2, 0),
        3 => (2, 2),
        4 => (4, 0),
        5 => (4, 2),
        6 => (5, 0),
        _ => (0, 0),
    }
}

/// Keyswitches below every build's range: held, they play an
/// articulation.
pub const KEY_PALM_MUTE: i16 = 12;
pub const KEY_HAMMER: i16 = 13;
pub const KEY_SLIDE: i16 = 14;
/// Keys at or below this are keyswitches, never notes.
pub const KEYSWITCH_TOP: i16 = 17;

/// What the hand knows about one string while choosing.
#[derive(Copy, Clone, Debug, Default)]
pub struct StringState {
    /// The key it is playing, if a finger (or the pedal) holds it.
    pub held: Option<i16>,
    /// When its current note started (samples).
    pub started: u64,
    /// How loud it still rings (0 = silent).
    pub level: f32,
}

/// The fretting hand: its place on the neck, and the choice.
#[derive(Copy, Clone, Debug)]
pub struct Hand {
    /// Where the hand sits, in frets (the index finger's fret).
    pub position: f32,
}

impl Default for Hand {
    fn default() -> Self {
        Self { position: 3.0 }
    }
}

/// Where a key landed: its string and fret.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    pub string: usize,
    pub fret: i16,
}

impl Hand {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Choose the string and fret for `key` on strings tuned to `open`
    /// (keys, lowest string first). A string already holding a note
    /// struck within `chord_window` samples of `now` is busy (one note
    /// per string in a chord); a held string costs more than a free
    /// one; and the hand prefers frets near where it already is, open
    /// strings being free to reach. Keys outside the neck are folded by
    /// octaves onto it.
    pub fn place(
        &mut self,
        key: i16,
        open: &[i16],
        frets: i16,
        strings: &[StringState],
        now: u64,
        chord_window: u64,
    ) -> Option<Placement> {
        let n = open.len().min(strings.len());
        if n == 0 {
            return None;
        }
        let lowest = open[0];
        let highest = open[n - 1] + frets;
        let mut key = key;
        while key < lowest {
            key += 12;
        }
        while key > highest {
            key -= 12;
        }
        let mut best: Option<(f32, Placement)> = None;
        for s in 0..n {
            let fret = key - open[s];
            if fret < 0 || fret > frets {
                continue;
            }
            let st = &strings[s];
            let mut cost = if fret == 0 {
                // Open strings: always in reach, a touch less
                // preferred than a fretted note right under the hand.
                1.0
            } else {
                let reach = (fret as f32 - self.position).abs();
                // Within the hand's four-fret box is cheap; stretches
                // beyond cost more and more.
                reach.max(0.0) * 0.6 + (reach - 3.0).max(0.0) * 1.2
            };
            if st.held.is_some() {
                cost += if now.saturating_sub(st.started) < chord_window { 1_000.0 } else { 12.0 };
            } else if st.level > 1e-3 {
                // Ringing but let go: taking it over cuts the ring.
                cost += 1.5 * st.level.min(1.0);
            }
            if best.is_none_or(|(c, _)| cost < c) {
                best = Some((cost, Placement { string: s, fret }));
            }
        }
        let (_, place) = best?;
        if place.fret > 0 {
            // The hand follows the fretted notes (the index finger sits
            // a fret or so below the note).
            let target = (place.fret as f32 - 1.0).max(1.0);
            self.position += 0.5 * (target - self.position);
        }
        Some(place)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPEN: [i16; 6] = [40, 45, 50, 55, 59, 64];

    #[test]
    fn a_chord_lands_one_note_per_string() {
        let mut hand = Hand::default();
        let mut strings = [StringState::default(); 6];
        // An open E major chord: E2 B2 E3 G#3 B3 E4.
        let mut used = Vec::new();
        for key in [40, 47, 52, 56, 59, 64] {
            let p = hand.place(key, &OPEN, 22, &strings, 0, 960).unwrap();
            assert!(!used.contains(&p.string), "key {key} doubled string {}", p.string);
            used.push(p.string);
            strings[p.string].held = Some(key);
        }
    }

    #[test]
    fn keys_off_the_neck_fold_by_octaves() {
        let mut hand = Hand::default();
        let strings = [StringState::default(); 6];
        let low = hand.place(28, &OPEN, 22, &strings, 0, 960).unwrap();
        assert_eq!((low.string, low.fret), (0, 0), "E1 folds onto the open low E");
        let high = hand.place(100, &OPEN, 22, &strings, 0, 960).unwrap();
        assert_eq!(OPEN[high.string] + high.fret, 76, "E7 folds onto the neck by octaves");
    }
}
