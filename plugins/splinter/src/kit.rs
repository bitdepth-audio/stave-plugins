//! Splinter's kit: the twenty-three articulations, the bodies they are
//! played on, their choke groups and the MIDI map. Data only.
//!
//! ## MIDI map (both layouts are live at once; no key switches)
//!
//! **The SPLINTER block** — every articulation, one per key, from C3
//! (MIDI 60) up, in two rows. The first row (60–71) is the original
//! twelve, unchanged; the second (72–82) extends it, so a key never
//! changes what it plays:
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
//! | 72 | C4  | KICK SHELL  | 24″ kick, stick on the shell (Big Rusty) |
//! | 73 | C♯4 | FLOOR SHELL | 18″ floor tom, shell (Big Rusty) |
//! | 74 | D4  | BIG SHELL   | 22″ floor tom (a kick on its side), shell (Big Rusty) |
//! | 75 | D♯4 | RACK RIM    | 15″ rack tom, counter-hoop (Big Rusty) |
//! | 76 | E4  | BIG RIM     | 22″ floor tom, triple-flange hoop (Big Rusty) |
//! | 77 | F4  | HAT SHANK   | 14″ hats tight-closed, stick shank on the edge (Big Rusty) |
//! | 78 | F♯4 | CRASH SHANK | Paiste Giant Beat crash, stick shoulder on the edge (DrumGizmo DRSKit, CC BY 4.0) |
//! | 79 | G4  | BUZZ        | snare, a single buzz (pressed, multiple-bounce) stroke (Virtuosity) |
//! | 80 | G♯4 | STICK SHOT  | snare, one stick laid on the head struck by the other (Virtuosity) |
//! | 81 | A4  | TOM XSTICK  | low tom, cross-stick (Virtuosity) |
//! | 82 | A♯4 | TOM RIMSHOT | low tom, head + rim (Virtuosity) |
//!
//! **GM-friendly** — a General MIDI groove played into Splinter becomes
//! its off-the-head shadow: 36 kick → KICK HOOP, 35 kick → KICK SHELL,
//! 38 snare → RIMSHOT, 37 side stick → CROSS-STICK, 42/44 hats → HAT
//! STAND, 46 open hat → HAT SHANK, 49/57 crashes → CRASH SHANK, 51 ride →
//! RIM TIP, 53 ride bell → BELL, toms → the tom rims and shells by size
//! (see [`GM`]). Articulations with no GM role (BUZZ, STICK SHOT, the
//! cross-sticks…) live in the block only.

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
    /// Big Rusty's 22″ RMIF kick, set up as a floor tom.
    Tom22 = 10,
    /// Big Rusty's 14″ hi-hats (cymbals, not the stand).
    Hats14 = 11,
    /// DRSKit's left crash, a Paiste Giant Beat.
    Crash = 12,
    /// Virtuosity's snare.
    SnareVirtuosity = 13,
    /// Virtuosity's low tom.
    TomVirtuosity = 14,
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
pub const ARTICULATIONS: [Articulation; 23] = [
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
    art("kickshell", "KICK SHELL", Piece::Kick24, 6, 72, 0.02),
    art("floorshell", "FLOOR SHELL", Piece::Tom18, 4, 73, 0.45),
    art("bigshell", "BIG SHELL", Piece::Tom22, 7, 74, 0.6),
    art("rackrim", "RACK RIM", Piece::Tom15, 5, 75, -0.22),
    art("bigrim", "BIG RIM", Piece::Tom22, 7, 76, 0.58),
    art("hatshank", "HAT SHANK", Piece::Hats14, 8, 77, -0.5),
    art("crashshank", "CRASH SHANK", Piece::Crash, 0, 78, -0.4),
    art("buzz", "BUZZ", Piece::SnareVirtuosity, 9, 79, 0.02),
    art("stickshot", "STICK SHOT", Piece::SnareVirtuosity, 9, 80, -0.02),
    art("tomxstick", "TOM XSTICK", Piece::TomVirtuosity, 10, 81, 0.3),
    art("tomrimshot", "TOM RIMSHOT", Piece::TomVirtuosity, 10, 82, 0.32),
];

/// Articulations in the kit.
pub const COUNT: usize = ARTICULATIONS.len();

/// The SPLINTER block's first key (C3); it runs one key per articulation,
/// to 82 (A♯4).
pub const BLOCK_START: i16 = 60;

/// The GM-friendly layout: (key, articulation index).
pub const GM: &[(i16, usize)] = &[
    (31, 10), // GM2 Sticks → STICKS
    (33, 2),  // GM2 Metronome Click → RIM TIP
    (35, 12), // Acoustic Bass Drum → KICK SHELL
    (36, 7),  // Bass Drum 1 → KICK HOOP
    (37, 1),  // Side Stick → CROSS-STICK
    (38, 0),  // Acoustic Snare → RIMSHOT
    (39, 4),  // Hand Clap → SNARE SHELL
    (40, 3),  // Electric Snare → RIM SHANK
    (41, 13), // Low Floor Tom → FLOOR SHELL
    (42, 9),  // Closed Hi-Hat → HAT STAND
    (43, 6),  // High Floor Tom → TOM SHELL
    (44, 9),  // Pedal Hi-Hat → HAT STAND
    (45, 5),  // Low Tom → TOM RIM
    (46, 17), // Open Hi-Hat → HAT SHANK
    (47, 5),  // Low-Mid Tom → TOM RIM
    (48, 15), // Hi-Mid Tom → RACK RIM
    (49, 18), // Crash Cymbal 1 → CRASH SHANK
    (50, 15), // High Tom → RACK RIM
    (51, 2),  // Ride Cymbal 1 → RIM TIP
    (53, 11), // Ride Bell → BELL
    (56, 8),  // Cowbell → TOM HOLDER
    (57, 18), // Crash Cymbal 2 → CRASH SHANK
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
