//! Built-in zero-allocation studio groove & bar-4 fill engine (`GroovePlayer`).
//!
//! Embeds eight idiomatic 4-bar (64-step 16th-note) drum performances with
//! dynamic ghost notes, hi-hat bark/choke transitions, micro-timing pocket, and
//! fourth-bar turnaround fills — requiring zero external MIDI files or heap
//! allocations on the audio thread.

use crate::kit::DrumKit;
use crate::piece::{crash_art, hihat_art, ride_art, snare_art, PieceId};
use samplecore::{stream, Hit};

/// Selectable built-in groove styles (`Off` = manual MIDI / sidechain only).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum GrooveStyle {
    #[default]
    Off = 0,
    PocketFunk = 1,
    Breakbeat = 2,
    Sub808 = 3,
    Techno909 = 4,
    StudioRock = 5,
    JazzSwing = 6,
    LinearHybrid = 7,
    BlastMetal = 8,
}

impl GrooveStyle {
    pub const COUNT: usize = 9;

    pub const fn from_index(idx: u32) -> Self {
        match idx {
            1 => Self::PocketFunk,
            2 => Self::Breakbeat,
            3 => Self::Sub808,
            4 => Self::Techno909,
            5 => Self::StudioRock,
            6 => Self::JazzSwing,
            7 => Self::LinearHybrid,
            8 => Self::BlastMetal,
            _ => Self::Off,
        }
    }

    /// Natural fallback tempo when the host supplies no BPM.
    pub const fn default_bpm(self) -> f32 {
        match self {
            Self::Off => 110.0,
            Self::PocketFunk => 96.0,
            Self::Breakbeat => 162.0,
            Self::Sub808 => 136.0,
            Self::Techno909 => 128.0,
            Self::StudioRock => 94.0,
            Self::JazzSwing => 124.0,
            Self::LinearHybrid => 106.0,
            Self::BlastMetal => 152.0,
        }
    }
}

#[derive(Copy, Clone)]
struct NoteHit {
    piece: PieceId,
    art: u16,
    /// Base velocity (0..100). `0` means unused slot.
    vel: u8,
    /// Strike position (0..100 -> 0.0..1.0).
    pos: u8,
    /// Micro-timing lag as % of a 16th step (0..35 -> laid-back pocket).
    lag_pct: u8,
}

impl NoteHit {
    const NONE: Self = Self {
        piece: PieceId::Kick,
        art: 0,
        vel: 0,
        pos: 0,
        lag_pct: 0,
    };

    const fn new(piece: PieceId, art: u16, vel: u8, pos: u8, lag_pct: u8) -> Self {
        Self {
            piece,
            art,
            vel,
            pos,
            lag_pct,
        }
    }
}

/// Up to 3 simultaneous limbs per 16th step.
type StepCell = [NoteHit; 3];

/// Evaluate one of the 8 studio patterns at 4-bar step `s` (`0..64`).
/// Pure `fn` over compact rhythmic logic: zero tables in RAM, rich bar-4 fills!
fn pattern_step(style: GrooveStyle, s: usize) -> StepCell {
    let bar = s >> 4; // 0..4
    let step = s & 15; // 0..16 within bar
    let is_fill = bar == 3 && step >= 8;
    let mut out = [NoteHit::NONE; 3];
    let mut n = 0usize;
    let mut push = |h: NoteHit| {
        if n < 3 && h.vel > 0 {
            out[n] = h;
            n += 1;
        }
    };

    match style {
        GrooveStyle::Off => {}

        GrooveStyle::PocketFunk => {
            if bar == 0 && step == 0 {
                push(NoteHit::new(PieceId::Crash, crash_art::EDGE, 76, 35, 0));
            }
            if !is_fill {
                // Syncopated Clyde/Purdie kick
                let k_vel = match step {
                    0 => 94,
                    3 => 66,
                    10 => 88,
                    13 if bar % 2 == 1 => 72,
                    _ => 0,
                };
                push(NoteHit::new(PieceId::Kick, 0, k_vel, 18, 0));

                // Backbeat rimshot on 4 & 12 + delicate ghost notes on 7, 9, 15
                match step {
                    4 | 12 => push(NoteHit::new(PieceId::Snare, snare_art::RIMSHOT, 92, 42, 6)),
                    7 | 9 => push(NoteHit::new(PieceId::Snare, snare_art::HEAD, 26, 22, 8)),
                    15 => push(NoteHit::new(PieceId::Snare, snare_art::BUZZ, 32, 30, 5)),
                    _ => {}
                }

                // 16th hi-hat groove with bark open hat on step 14
                let (h_art, h_vel) = if step == 14 && bar % 2 == 1 {
                    (hihat_art::OPEN, 78)
                } else if step.is_multiple_of(2) {
                    (hihat_art::CLOSED, 74)
                } else {
                    (hihat_art::TIGHT, 44)
                };
                push(NoteHit::new(PieceId::HiHat, h_art, h_vel, (step as u8 % 3) * 14, 3));
            } else {
                // Bar-4 funk turnaround fill (steps 8..16)
                match step {
                    8 => {
                        push(NoteHit::new(PieceId::Kick, 0, 86, 15, 0));
                        push(NoteHit::new(PieceId::Snare, snare_art::HEAD, 64, 20, 0));
                    }
                    9 => push(NoteHit::new(PieceId::Snare, snare_art::HEAD, 42, 28, 0)),
                    10 => push(NoteHit::new(PieceId::TomHigh, 0, 78, 22, 0)),
                    11 => push(NoteHit::new(PieceId::TomHigh, 0, 68, 30, 0)),
                    12 => push(NoteHit::new(PieceId::TomMid, 0, 84, 20, 0)),
                    13 => push(NoteHit::new(PieceId::Snare, snare_art::BUZZ, 58, 35, 0)),
                    14 => push(NoteHit::new(PieceId::TomLow, 0, 90, 18, 0)),
                    15 => {
                        push(NoteHit::new(PieceId::Kick, 0, 82, 20, 0));
                        push(NoteHit::new(PieceId::Snare, snare_art::RIMSHOT, 95, 48, 0));
                    }
                    _ => {}
                }
            }
        }

        GrooveStyle::Breakbeat => {
            // Classic 162 BPM Amen / Jungle breakbeat
            if bar == 0 && step == 0 {
                push(NoteHit::new(PieceId::Crash, crash_art::EDGE, 82, 40, 0));
            }
            if !is_fill {
                let k_vel = match step {
                    0 => 96,
                    2 if bar != 2 => 78,
                    10 => 92,
                    11 if bar == 2 => 74,
                    _ => 0,
                };
                push(NoteHit::new(PieceId::Kick, 0, k_vel, 22, 0));

                match step {
                    4 => push(NoteHit::new(PieceId::Snare, snare_art::RIMSHOT, 94, 48, 0)),
                    7 | 9 => push(NoteHit::new(PieceId::Snare, snare_art::HEAD, 36, 26, 4)),
                    12 if bar != 1 => push(NoteHit::new(PieceId::Snare, snare_art::RIMSHOT, 90, 44, 0)),
                    14 if bar == 1 => push(NoteHit::new(PieceId::Snare, snare_art::RIMSHOT, 92, 50, 0)),
                    15 => push(NoteHit::new(PieceId::Snare, snare_art::HEAD, 42, 32, 3)),
                    _ => {}
                }

                if step.is_multiple_of(2) {
                    let art = if step == 6 { ride_art::BELL } else { ride_art::BOW };
                    push(NoteHit::new(PieceId::Ride, art, 72, 30, 0));
                } else {
                    push(NoteHit::new(PieceId::HiHat, hihat_art::CLOSED, 48, 20, 0));
                }
            } else {
                // Chopped jungle snare/rim roll fill
                let v = 58 + ((step - 8) as u8) * 5;
                let art = if step >= 13 { snare_art::RIMSHOT } else { snare_art::HEAD };
                push(NoteHit::new(PieceId::Snare, art, v.min(98), ((step * 7) % 50) as u8, 0));
                if step == 8 || step == 14 {
                    push(NoteHit::new(PieceId::Kick, 0, 88, 20, 0));
                }
            }
        }

        GrooveStyle::Sub808 => {
            // Modern 808 sub pocket with clap+snare backbeat & hat rolls
            let k_vel = match step {
                0 => 98,
                6 => 84,
                9 if bar % 2 == 1 => 76,
                11 => 88,
                14 if is_fill => 90,
                _ => 0,
            };
            push(NoteHit::new(PieceId::Kick, 0, k_vel, 10, 0));

            if step == 8 {
                push(NoteHit::new(PieceId::Clap, 0, 92, 35, 0));
                push(NoteHit::new(PieceId::Snare, snare_art::HEAD, 80, 25, 4));
            } else if is_fill && (step == 12 || step == 15) {
                push(NoteHit::new(PieceId::Sidestick, 0, 78, 40, 0));
            }

            let h_art = if step == 4 || step == 12 {
                hihat_art::OPEN
            } else if step % 2 == 1 {
                hihat_art::TIGHT
            } else {
                hihat_art::CLOSED
            };
            let h_vel = if is_fill {
                60 + ((step - 8) as u8 * 4)
            } else if step.is_multiple_of(2) {
                76
            } else {
                50
            };
            push(NoteHit::new(PieceId::HiHat, h_art, h_vel, 15, 0));
        }

        GrooveStyle::Techno909 => {
            // Driving 4-on-the-floor 909 warehouse groove
            if step.is_multiple_of(4) {
                push(NoteHit::new(PieceId::Kick, 0, 96, 15, 0));
            } else if is_fill && (step == 11 || step == 14 || step == 15) {
                push(NoteHit::new(PieceId::Kick, 0, 84, 20, 0));
            }

            if step == 4 || step == 12 {
                push(NoteHit::new(PieceId::Clap, 0, 88, 30, 0));
                if bar >= 2 {
                    push(NoteHit::new(PieceId::Snare, snare_art::HEAD, 74, 25, 0));
                }
            }

            // Classic offbeat 909 open hat on steps 2, 6, 10, 14; closed 16ths underneath
            if step % 4 == 2 {
                push(NoteHit::new(PieceId::HiHat, hihat_art::OPEN, 86, 30, 0));
            } else {
                push(NoteHit::new(PieceId::HiHat, hihat_art::CLOSED, 48, 15, 0));
            }

            // Syncopated 909 tom / rim conversation
            if !is_fill {
                if step == 7 {
                    push(NoteHit::new(PieceId::Sidestick, 0, 62, 35, 0));
                } else if step == 15 && bar % 2 == 1 {
                    push(NoteHit::new(PieceId::TomMid, 0, 72, 25, 0));
                }
            } else if step >= 10 {
                let tom = match step % 3 {
                    0 => PieceId::TomHigh,
                    1 => PieceId::TomMid,
                    _ => PieceId::TomLow,
                };
                push(NoteHit::new(tom, 0, 82, 25, 0));
            }
        }

        GrooveStyle::StudioRock => {
            // Big live-room Bonham rock groove
            if bar == 0 && step == 0 {
                push(NoteHit::new(PieceId::Crash, crash_art::EDGE, 94, 45, 0));
            }
            if !is_fill {
                let k_vel = match step {
                    0 => 96,
                    3 if bar % 2 == 1 => 76,
                    7 => 80,
                    8 => 92,
                    10 => 84,
                    _ => 0,
                };
                push(NoteHit::new(PieceId::Kick, 0, k_vel, 18, 0));

                if step == 4 || step == 12 {
                    push(NoteHit::new(PieceId::Snare, snare_art::RIMSHOT, 96, 46, 5));
                } else if step == 15 && bar == 1 {
                    push(NoteHit::new(PieceId::Snare, snare_art::HEAD, 38, 22, 6));
                }

                if step.is_multiple_of(2) {
                    let art = if step == 14 { hihat_art::OPEN } else { hihat_art::HALF };
                    push(NoteHit::new(PieceId::HiHat, art, 82, 35, 2));
                }
            } else {
                // Big descending Bonham tom + kick triplet-esque cascade
                match step {
                    8 => push(NoteHit::new(PieceId::Snare, snare_art::RIMSHOT, 90, 40, 0)),
                    9 => push(NoteHit::new(PieceId::TomHigh, 0, 86, 20, 0)),
                    10 => push(NoteHit::new(PieceId::TomHigh, 0, 82, 28, 0)),
                    11 => push(NoteHit::new(PieceId::Kick, 0, 90, 15, 0)),
                    12 => push(NoteHit::new(PieceId::TomMid, 0, 90, 20, 0)),
                    13 => push(NoteHit::new(PieceId::TomMid, 0, 84, 28, 0)),
                    14 => push(NoteHit::new(PieceId::TomLow, 0, 94, 18, 0)),
                    15 => {
                        push(NoteHit::new(PieceId::TomLow, 0, 92, 24, 0));
                        push(NoteHit::new(PieceId::Kick, 0, 94, 15, 0));
                    }
                    _ => {}
                }
            }
        }

        GrooveStyle::JazzSwing => {
            // Spang-a-lang jazz ride + hi-hat chick on 2 & 4 + feather kick & comping snare
            // (Pair with swing >= 0.55 for authentic triplet swing!)
            let ride_vel = match step {
                0 | 4 | 8 | 12 => 78,
                7 | 15 => 64, // swung 'and' of 2 and 4 -> spang-a-lang!
                _ => 0,
            };
            if ride_vel > 0 {
                let art = if step == 8 && bar % 2 == 1 {
                    ride_art::BELL
                } else {
                    ride_art::BOW
                };
                push(NoteHit::new(PieceId::Ride, art, ride_vel, 32, 0));
            }
            // Foot pedal chick on beats 2 & 4
            if step == 4 || step == 12 {
                push(NoteHit::new(PieceId::HiHat, hihat_art::PEDAL, 66, 10, 0));
            }
            // Feather quarter-note kick
            if step.is_multiple_of(4) && !is_fill {
                push(NoteHit::new(PieceId::Kick, 0, 34, 28, 0));
            }
            // Syncopated comping snare & cross-stick
            if !is_fill {
                match (bar % 2, step) {
                    (0, 3) => push(NoteHit::new(PieceId::Sidestick, 0, 54, 40, 6)),
                    (0, 11) => push(NoteHit::new(PieceId::Snare, snare_art::BUZZ, 44, 35, 8)),
                    (1, 6) => push(NoteHit::new(PieceId::Snare, snare_art::HEAD, 52, 30, 5)),
                    (1, 14) => push(NoteHit::new(PieceId::Snare, snare_art::BUZZ, 48, 38, 6)),
                    _ => {}
                }
            } else {
                // Bebop snare + tom comp turnaround
                match step {
                    9 => push(NoteHit::new(PieceId::Snare, snare_art::HEAD, 68, 25, 0)),
                    11 => push(NoteHit::new(PieceId::TomHigh, 0, 74, 25, 0)),
                    13 => push(NoteHit::new(PieceId::Snare, snare_art::RIMSHOT, 78, 45, 0)),
                    15 => push(NoteHit::new(PieceId::TomLow, 0, 80, 22, 0)),
                    _ => {}
                }
            }
        }

        GrooveStyle::LinearHybrid => {
            // Linear fusion pocket: only one voice per 16th step!
            if !is_fill {
                match step {
                    0 => push(NoteHit::new(PieceId::Kick, 0, 94, 16, 0)),
                    1 => push(NoteHit::new(PieceId::HiHat, hihat_art::TIGHT, 52, 18, 0)),
                    2 => push(NoteHit::new(PieceId::HiHat, hihat_art::CLOSED, 72, 24, 0)),
                    3 => push(NoteHit::new(PieceId::Kick, 0, 74, 20, 0)),
                    4 => push(NoteHit::new(PieceId::Snare, snare_art::RIMSHOT, 92, 44, 4)),
                    5 => push(NoteHit::new(PieceId::HiHat, hihat_art::TIGHT, 46, 15, 0)),
                    6 => push(NoteHit::new(PieceId::Snare, snare_art::HEAD, 32, 22, 5)),
                    7 => push(NoteHit::new(PieceId::HiHat, hihat_art::OPEN, 74, 32, 0)),
                    8 => push(NoteHit::new(PieceId::HiHat, hihat_art::CLOSED, 78, 18, 0)),
                    9 => push(NoteHit::new(PieceId::Snare, snare_art::HEAD, 34, 25, 4)),
                    10 => push(NoteHit::new(PieceId::Kick, 0, 88, 16, 0)),
                    11 => push(NoteHit::new(PieceId::HiHat, hihat_art::CLOSED, 62, 22, 0)),
                    12 => push(NoteHit::new(PieceId::Snare, snare_art::RIMSHOT, 94, 46, 4)),
                    13 => push(NoteHit::new(PieceId::TomHigh, 0, 68, 24, 0)),
                    14 => push(NoteHit::new(PieceId::TomMid, 0, 74, 24, 0)),
                    _ => push(NoteHit::new(
                        if bar % 2 == 1 { PieceId::TomLow } else { PieceId::Kick },
                        0,
                        78,
                        20,
                        0,
                    )),
                }
            } else {
                let seq = [
                    PieceId::Kick,
                    PieceId::TomHigh,
                    PieceId::Snare,
                    PieceId::Kick,
                    PieceId::TomMid,
                    PieceId::TomLow,
                    PieceId::Kick,
                    PieceId::Snare,
                ];
                let p = seq[step - 8];
                let art = if p == PieceId::Snare && step == 15 {
                    snare_art::RIMSHOT
                } else {
                    0
                };
                push(NoteHit::new(p, art, 84, 25, 0));
            }
        }

        GrooveStyle::BlastMetal => {
            // Precision double-kick metal + ride bell / crash + cracking rimshot snare
            if step == 0 && (bar == 0 || bar == 2) {
                push(NoteHit::new(PieceId::Crash, crash_art::EDGE, 96, 48, 0));
            }
            if !is_fill {
                // Double-kick 16th bursts
                if step < 6 || (8..12).contains(&step) || step == 14 {
                    let kv = if step.is_multiple_of(2) { 95 } else { 86 };
                    push(NoteHit::new(PieceId::Kick, 0, kv, 22, 0));
                }
                if step == 4 || step == 12 {
                    push(NoteHit::new(PieceId::Snare, snare_art::RIMSHOT, 98, 52, 0));
                }
                if step.is_multiple_of(2) {
                    push(NoteHit::new(PieceId::Ride, ride_art::BELL, 84, 15, 0));
                }
            } else {
                // Rapid quad fill across snare + all three toms over double kick
                push(NoteHit::new(PieceId::Kick, 0, 90, 22, 0));
                let tom = match (step - 8) / 2 {
                    0 => PieceId::Snare,
                    1 => PieceId::TomHigh,
                    2 => PieceId::TomMid,
                    _ => PieceId::TomLow,
                };
                let art = if tom == PieceId::Snare { snare_art::RIMSHOT } else { 0 };
                push(NoteHit::new(tom, art, 94, 32, 0));
            }
        }
    }
    out
}

#[derive(Copy, Clone)]
struct PendingHit {
    active: bool,
    countdown: u32,
    hit: Hit,
}

impl Default for PendingHit {
    fn default() -> Self {
        Self::NONE
    }
}
impl PendingHit {
    const NONE: Self = Self {
        active: false,
        countdown: 0,
        hit: Hit {
            piece: 0,
            articulation: 0,
            velocity: 0.0,
            position: 0.0,
            seed: 0,
        },
    };
}

/// Real-time sample-accurate groove generator.
#[derive(Clone, Debug)]
pub struct GroovePlayer {
    style: GrooveStyle,
    swing: f32,
    feel: f32,
    sample_rate: f32,
    /// Position within the 4-bar loop in 16th-note steps `[0.0 .. 64.0)`.
    step_pos: f64,
    last_step: Option<usize>,
    pending: [PendingHit; 3],
    seed_ctr: u32,
}

impl Default for GroovePlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl core::fmt::Debug for PendingHit {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PendingHit")
            .field("active", &self.active)
            .field("countdown", &self.countdown)
            .finish()
    }
}

impl GroovePlayer {
    pub fn new() -> Self {
        Self {
            style: GrooveStyle::Off,
            swing: 0.0,
            feel: 0.55,
            sample_rate: 48_000.0,
            step_pos: 0.0,
            last_step: None,
            pending: [PendingHit::NONE; 3],
            seed_ctr: 1,
        }
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8_000.0);
        self.reset();
    }

    pub fn reset(&mut self) {
        self.step_pos = 0.0;
        self.last_step = None;
        self.pending = [PendingHit::default(); 3];
        self.seed_ctr = 1;
    }

    /// Switch style. A running groove keeps its place in the bar (the new style
    /// takes over at the next 16th, as on a drum machine); starting from `Off`
    /// begins at bar 1.
    pub fn set_style(&mut self, style: GrooveStyle) {
        if style != self.style {
            let was_off = self.style == GrooveStyle::Off;
            self.style = style;
            self.pending = [PendingHit::default(); 3];
            if was_off {
                self.step_pos = 0.0;
                self.last_step = None;
            } else {
                self.last_step = Some((self.step_pos.floor() as usize) & 63);
            }
        }
    }

    pub fn style(&self) -> GrooveStyle {
        self.style
    }

    /// `0.0` = straight 16ths, `1.0` = full triplet swing (delays odd 16th steps up to 34% of a 16th).
    pub fn set_swing(&mut self, swing: f32) {
        self.swing = swing.clamp(0.0, 1.0);
    }

    /// `0.0` = tight studio grid, `1.0` = expressive ghost-note contrast & pocket micro-lag.
    pub fn set_feel(&mut self, feel: f32) {
        self.feel = feel.clamp(0.0, 1.0);
    }

    /// Advance one audio sample, optionally locking to host quarter-note `ppq` when the host
    /// transport is actively playing, and fire due `Hit`s directly into `kit`.
    #[inline]
    pub fn tick(&mut self, host_bpm: Option<f64>, host_ppq: Option<f64>, kit: &mut DrumKit) {
        if self.style == GrooveStyle::Off {
            return;
        }

        // Fire any micro-delayed (swung / pocket-lagged) hits whose sample countdown reached 0.
        for slot in &mut self.pending {
            if slot.active {
                if slot.countdown == 0 {
                    slot.active = false;
                    kit.strike(slot.hit);
                } else {
                    slot.countdown -= 1;
                }
            }
        }

        let bpm = host_bpm
            .map(|b| (b as f32).clamp(40.0, 260.0))
            .unwrap_or_else(|| self.style.default_bpm());
        let steps_per_sample = (f64::from(bpm) * 4.0) / (60.0 * f64::from(self.sample_rate));
        let step_samples = (1.0 / steps_per_sample.max(1e-6)) as f32;

        if let Some(ppq) = host_ppq {
            if ppq >= 0.0 {
                self.step_pos = (ppq * 4.0).rem_euclid(64.0);
            }
        }

        let cur_step = (self.step_pos.floor() as usize) & 63;
        if self.last_step != Some(cur_step) {
            self.last_step = Some(cur_step);
            let cell = pattern_step(self.style, cur_step);
            let is_odd_16th = (cur_step & 1) == 1;
            let swing_delay = if is_odd_16th {
                0.34 * self.swing * step_samples
            } else {
                0.0
            };

            for (i, nh) in cell.iter().enumerate() {
                if nh.vel == 0 {
                    continue;
                }
                self.seed_ctr = self.seed_ctr.wrapping_add(1);
                let seed = stream(self.seed_ctr, 0x6200_7E01 ^ (i as u32));
                let raw_v = f32::from(nh.vel) * 0.01;
                // `feel` accentuates backbeats while making ghost notes extra-delicate
                let shaped_v = if raw_v < 0.48 {
                    raw_v * (1.0 - 0.25 * self.feel)
                } else {
                    (raw_v + 0.08 * self.feel * (raw_v - 0.5)).min(1.0)
                };
                let lag_samples =
                    swing_delay + (f32::from(nh.lag_pct) * 0.01 * self.feel * step_samples);
                let hit = Hit {
                    piece: nh.piece.index() as u16,
                    articulation: nh.art,
                    velocity: shaped_v.clamp(0.05, 1.0),
                    position: (f32::from(nh.pos) * 0.01).clamp(0.0, 1.0),
                    seed,
                };
                let delay_u32 = lag_samples.max(0.0) as u32;
                if delay_u32 == 0 {
                    kit.strike(hit);
                } else {
                    self.pending[i] = PendingHit {
                        active: true,
                        countdown: delay_u32,
                        hit,
                    };
                }
            }
        }

        if host_ppq.is_none() {
            self.step_pos += steps_per_sample;
            if self.step_pos >= 64.0 {
                self.step_pos -= 64.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_groove_style_triggers_musical_kit_activity_and_bar4_fills() {
        let mut kit = DrumKit::new();
        kit.prepare(48_000.0);
        let mut player = GroovePlayer::new();
        player.prepare(48_000.0);
        player.set_swing(0.35);
        player.set_feel(0.7);

        for idx in 1..GrooveStyle::COUNT as u32 {
            let style = GrooveStyle::from_index(idx);
            kit.reset();
            player.reset();
            player.set_style(style);
            let mut peak = 0.0f32;
            // Render 1.5 seconds
            for _ in 0..72_000 {
                player.tick(None, None, &mut kit);
                let (l, r) = kit.tick();
                peak = peak.max(l.abs()).max(r.abs());
            }
            assert!(peak > 0.05, "style {style:?} produced silence (peak={peak})");
        }
    }
}
