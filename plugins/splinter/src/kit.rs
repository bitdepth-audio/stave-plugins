//! Splinter's kit: the twelve articulations, the bodies they are played
//! on, their choke groups and the MIDI map. Data only.
//!
//! ## MIDI map (both layouts are live at once; no key switches)
//!
//! **The SPLINTER block** — every articulation, one per key, C3..B3
//! (MIDI 60–71):
//!
//! | key | note | articulation | source |
//! |---|---|---|---|
//! | 60 | C3  | RIMSHOT     | 14″×8″ snare, head + rim (Big Rusty) |
//! | 61 | C♯3 | CROSS-STICK | 14″ Trixon snare, stick laid across (Unruly) |
//! | 62 | D3  | RIM TIP     | 14″ Trixon snare, stick tip on the rim only (Unruly) |
//! | 63 | D♯3 | RIM SHANK   | 22″ snare, stick shank on the rim only (Unruly) |
//! | 64 | E3  | SNARE SHELL | 14″×8″ snare, stick on the shell (Big Rusty) |
//! | 65 | F3  | TOM RIM     | 18″ floor tom, counter-hoop (Big Rusty) |
//! | 66 | F♯3 | TOM SHELL   | 15″ rack tom, shell (Big Rusty) |
//! | 67 | G3  | KICK HOOP   | 24″ kick, stick on the hoop (Big Rusty) |
//! | 68 | G♯3 | TOM HOLDER  | 24″ kick's tom holder, stick on the hardware (Big Rusty) |
//! | 69 | A3  | HAT STAND   | hi-hat stand shaft, stick tap (Big Rusty) |
//! | 70 | A♯3 | STICKS      | stick on stick (VCSL) |
//! | 71 | B3  | BELL        | 22″ ride bell, stick shoulder (Big Rusty) |
//!
//! **GM-friendly** — a General MIDI groove played into Splinter becomes
//! its off-the-head shadow: 36 kick → KICK HOOP, 38 snare → RIMSHOT,
//! 37 side stick → CROSS-STICK, 42/44 hats → HAT STAND, 51 ride → RIM
//! TIP, 53 ride bell → BELL, toms → TOM RIM / TOM SHELL (see [`GM`]).

/// A physical body a stick lands on.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum Piece {
    /// Big Rusty's 14″×8″ Szpaderski snare.
    Snare14x8 = 1,
    /// Unruly's 14″ Trixon snare.
    Snare14Trixon = 2,
    /// Unruly's 22″ snare.
    Snare22 = 3,
    /// Big Rusty's 18″ floor tom.
    Tom18 = 4,
    /// Big Rusty's 15″ rack tom.
    Tom15 = 5,
    /// Big Rusty's 24″ kick, its hoop and its tom holder.
    Kick24 = 6,
    /// Big Rusty's hi-hat stand.
    HatStand = 7,
    /// A pair of sticks.
    Sticks = 8,
    /// Big Rusty's 22″ ride.
    Ride22 = 9,
}

/// One articulation: its sample folder, its face name, the body it is
/// played on, its choke group and its key in the SPLINTER block.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Articulation {
    /// The sample folder and file prefix (`samples/<id>/<id>_v1_rr1.wav`).
    pub id: &'static str,
    /// As the face prints it.
    pub name: &'static str,
    pub piece: Piece,
    /// Strokes on the same body damp each other (40 ms): a stick on a
    /// ringing drum re-excites it, it does not stack a second ring on
    /// top. 0 = never choked by another articulation.
    pub choke: u8,
    pub key: i16,
    /// Default pan (drummer's view: hats left, floor tom right).
    pub pan: f32,
}

const fn art(id: &'static str, name: &'static str, piece: Piece, choke: u8, key: i16, pan: f32) -> Articulation {
    Articulation { id, name, piece, choke, key, pan }
}

/// The articulations, in key order. Indices are `Hit::articulation`.
pub const ARTICULATIONS: [Articulation; 12] = [
    art("rimshot", "RIMSHOT", Piece::Snare14x8, 1, 60, 0.0),
    art("xstick", "CROSS-STICK", Piece::Snare14Trixon, 2, 61, -0.08),
    art("rimtip", "RIM TIP", Piece::Snare14Trixon, 2, 62, -0.12),
    art("rimshank", "RIM SHANK", Piece::Snare22, 3, 63, 0.18),
    art("snshell", "SNARE SHELL", Piece::Snare14x8, 1, 64, 0.04),
    art("tomrim", "TOM RIM", Piece::Tom18, 4, 65, 0.42),
    art("tomshell", "TOM SHELL", Piece::Tom15, 5, 66, -0.25),
    art("kickhoop", "KICK HOOP", Piece::Kick24, 6, 67, 0.0),
    art("holder", "TOM HOLDER", Piece::Kick24, 6, 68, 0.06),
    art("hatstand", "HAT STAND", Piece::HatStand, 0, 69, -0.45),
    art("sticks", "STICKS", Piece::Sticks, 0, 70, 0.0),
    art("bell", "BELL", Piece::Ride22, 0, 71, 0.35),
];

/// Articulations in the kit.
pub const COUNT: usize = ARTICULATIONS.len();

/// The SPLINTER block's first key (C3).
pub const BLOCK_START: i16 = 60;

/// The GM-friendly layout: (key, articulation index).
pub const GM: &[(i16, usize)] = &[
    (31, 10), // GM2 Sticks → STICKS
    (33, 2),  // GM2 Metronome Click → RIM TIP
    (35, 8),  // Acoustic Bass Drum → TOM HOLDER
    (36, 7),  // Bass Drum 1 → KICK HOOP
    (37, 1),  // Side Stick → CROSS-STICK
    (38, 0),  // Acoustic Snare → RIMSHOT
    (39, 4),  // Hand Clap → SNARE SHELL
    (40, 3),  // Electric Snare → RIM SHANK
    (41, 6),  // Low Floor Tom → TOM SHELL
    (42, 9),  // Closed Hi-Hat → HAT STAND
    (43, 6),  // High Floor Tom → TOM SHELL
    (44, 9),  // Pedal Hi-Hat → HAT STAND
    (45, 5),  // Low Tom → TOM RIM
    (46, 2),  // Open Hi-Hat → RIM TIP
    (47, 5),  // Low-Mid Tom → TOM RIM
    (48, 5),  // Hi-Mid Tom → TOM RIM
    (50, 5),  // High Tom → TOM RIM
    (51, 2),  // Ride Cymbal 1 → RIM TIP
    (53, 11), // Ride Bell → BELL
    (56, 8),  // Cowbell → TOM HOLDER
    (59, 11), // Ride Cymbal 2 → BELL
];

/// The articulation a key plays, if any.
pub fn articulation_for_key(key: i16) -> Option<usize> {
    let block = key - BLOCK_START;
    if (0..COUNT as i16).contains(&block) {
        return Some(block as usize);
    }
    GM.iter().find(|(k, _)| *k == key).map(|&(_, a)| a)
}

/// Choke group per articulation, in index order.
pub fn choke_groups() -> [u8; COUNT] {
    ARTICULATIONS.map(|a| a.choke)
}
