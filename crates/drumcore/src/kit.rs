//! Full 10-piece `DrumKit` engine, General MIDI + Superior Drummer 3 (SD3)
//! MIDI keymap, continuous CC4 hi-hat pedal, choke groups, and per-piece
//! activity metering.

use crate::mics::{MicMix, Mics};
use crate::piece::{
    crash_art, hihat_art, ride_art, snare_art, Clap, Crash, HiHat, Kick, Piece, PieceId, Ride,
    Sidestick, Snare, Tom, TomSize, Voicing,
};
use samplecore::{stream, Hit};

/// Map a MIDI note number (General MIDI + Superior Drummer 3 extended keys)
/// to `(PieceId, articulation)`.
pub const fn map_midi_key(key: i16) -> Option<(PieceId, u16)> {
    match key {
        // Superior Drummer 3 extended hi-hat & snare keys (low octave)
        21 | 22 => Some((PieceId::HiHat, hihat_art::CLOSED)),
        23 => Some((PieceId::HiHat, hihat_art::PEDAL)),
        24 => Some((PieceId::HiHat, hihat_art::HALF)),
        25 | 26 => Some((PieceId::HiHat, hihat_art::OPEN)),
        33 => Some((PieceId::Snare, snare_art::BUZZ)),
        34 => Some((PieceId::Snare, snare_art::RIMSHOT)),

        // General MIDI standard drum map (35..=59)
        35 | 36 => Some((PieceId::Kick, 0)),
        37 => Some((PieceId::Sidestick, 0)),
        38 => Some((PieceId::Snare, snare_art::HEAD)),
        39 => Some((PieceId::Clap, 0)),
        40 => Some((PieceId::Snare, snare_art::RIMSHOT)),
        41 | 43 => Some((PieceId::TomLow, 0)),
        42 => Some((PieceId::HiHat, hihat_art::CLOSED)),
        44 => Some((PieceId::HiHat, hihat_art::PEDAL)),
        45 | 47 => Some((PieceId::TomMid, 0)),
        46 => Some((PieceId::HiHat, hihat_art::OPEN)),
        48 | 50 => Some((PieceId::TomHigh, 0)),
        49 | 55 | 57 => Some((PieceId::Crash, crash_art::EDGE)),
        51 | 59 => Some((PieceId::Ride, ride_art::BOW)),
        52 => Some((PieceId::Crash, crash_art::BOW)),
        53 => Some((PieceId::Ride, ride_art::BELL)),
        54 => Some((PieceId::Clap, 0)),
        56 => Some((PieceId::Sidestick, 0)),
        58 => Some((PieceId::Crash, crash_art::EDGE)),

        // Extended SD3 / studio articulations (60..=71)
        60 => Some((PieceId::HiHat, hihat_art::TIGHT)),
        61 => Some((PieceId::HiHat, hihat_art::CLOSED)),
        62 => Some((PieceId::HiHat, hihat_art::HALF)),
        63 => Some((PieceId::HiHat, hihat_art::OPEN)),
        64 => Some((PieceId::HiHat, hihat_art::SHANK)),
        65 => Some((PieceId::Snare, snare_art::BUZZ)),
        66 => Some((PieceId::Ride, ride_art::EDGE)),
        _ => None,
    }
}

/// Complete allocation-free 10-piece multi-paradigm drum engine.
#[derive(Clone, Debug)]
pub struct DrumKit {
    pub kick: Kick,
    pub snare: Snare,
    pub sidestick: Sidestick,
    pub tom_low: Tom,
    pub tom_mid: Tom,
    pub tom_high: Tom,
    pub hihat: HiHat,
    pub ride: Ride,
    pub crash: Crash,
    pub clap: Clap,
    pub mics: Mics,
    levels: [f32; PieceId::COUNT],
    level_decay: f32,
    hits: u32,
}

impl Default for DrumKit {
    fn default() -> Self {
        Self::new()
    }
}

impl DrumKit {
    pub fn new() -> Self {
        let mut kit = Self {
            kick: Kick::new(),
            snare: Snare::new(),
            sidestick: Sidestick::new(),
            tom_low: Tom::new(TomSize::Low),
            tom_mid: Tom::new(TomSize::Mid),
            tom_high: Tom::new(TomSize::High),
            hihat: HiHat::new(),
            ride: Ride::new(),
            crash: Crash::new(),
            clap: Clap::new(),
            mics: Mics::new(),
            levels: [0.0; PieceId::COUNT],
            level_decay: 0.999,
            hits: 0,
        };
        for p in PieceId::ALL {
            kit.set_voicing(
                p,
                Voicing {
                    pan: p.default_pan(),
                    ..Voicing::default()
                },
            );
        }
        kit
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.kick.prepare(sample_rate);
        self.snare.prepare(sample_rate);
        self.sidestick.prepare(sample_rate);
        self.tom_low.prepare(sample_rate);
        self.tom_mid.prepare(sample_rate);
        self.tom_high.prepare(sample_rate);
        self.hihat.prepare(sample_rate);
        self.ride.prepare(sample_rate);
        self.crash.prepare(sample_rate);
        self.clap.prepare(sample_rate);
        self.mics.prepare(sample_rate);
        self.level_decay = (-1.0 / (0.085 * sample_rate.max(8_000.0))).exp();
        self.reset();
    }

    pub fn reset(&mut self) {
        self.kick.reset();
        self.snare.reset();
        self.sidestick.reset();
        self.tom_low.reset();
        self.tom_mid.reset();
        self.tom_high.reset();
        self.hihat.reset();
        self.ride.reset();
        self.crash.reset();
        self.clap.reset();
        self.mics.reset();
        self.levels = [0.0; PieceId::COUNT];
        self.hits = 0;
    }

    pub fn set_voicing(&mut self, piece: PieceId, voicing: Voicing) {
        match piece {
            PieceId::Kick => self.kick.set_voicing(voicing),
            PieceId::Snare => self.snare.set_voicing(voicing),
            PieceId::Sidestick => self.sidestick.set_voicing(voicing),
            PieceId::TomLow => self.tom_low.set_voicing(voicing),
            PieceId::TomMid => self.tom_mid.set_voicing(voicing),
            PieceId::TomHigh => self.tom_high.set_voicing(voicing),
            PieceId::HiHat => self.hihat.set_voicing(voicing),
            PieceId::Ride => self.ride.set_voicing(voicing),
            PieceId::Crash => self.crash.set_voicing(voicing),
            PieceId::Clap => self.clap.set_voicing(voicing),
        }
    }

    pub fn set_mic_mix(&mut self, mix: MicMix) {
        self.mics.set_mix(mix);
    }

    /// MIDI CC4 foot controller (`0.0` = open pedal, `1.0` = foot pressed closed,
    /// per standard MIDI CC4 convention; or use `set_hihat_openness` directly).
    pub fn set_hihat_pedal_cc4(&mut self, cc4_closed: f32) {
        let prev = self.hihat.pedal_openness();
        let next = (1.0 - cc4_closed.clamp(0.0, 1.0)).clamp(0.0, 1.0);
        self.hihat.set_pedal_openness(next);
        // Fast foot stomp from open (>0.55) to tight (<0.05) triggers a subtle pedal chick!
        if prev > 0.55 && next < 0.05 {
            let seed = self.next_seed();
            self.strike(Hit {
                piece: PieceId::HiHat.index() as u16,
                articulation: hihat_art::PEDAL,
                velocity: ((prev - next) * 0.65).clamp(0.15, 0.75),
                position: 0.0,
                seed,
            });
        }
    }

    fn next_seed(&mut self) -> u32 {
        self.hits = self.hits.wrapping_add(1);
        stream(self.hits, 0xD204_C02E)
    }

    /// Trigger a MIDI note-on (with optional per-note position/timbre `0..=1`).
    pub fn trigger_key(&mut self, key: i16, velocity: f32, position: f32) -> bool {
        let Some((piece, articulation)) = map_midi_key(key) else {
            return false;
        };
        let seed = self.next_seed();
        self.strike(Hit {
            piece: piece.index() as u16,
            articulation,
            velocity: velocity.clamp(0.0, 1.0),
            position: position.clamp(0.0, 1.0),
            seed,
        });
        true
    }

    /// Choke a MIDI note's piece (NoteKind::Choke or cymbal grab).
    pub fn choke_key(&mut self, key: i16) {
        if let Some((piece, _)) = map_midi_key(key) {
            self.choke_piece(piece);
        }
    }

    pub fn choke_piece(&mut self, piece: PieceId) {
        match piece {
            PieceId::HiHat => self.hihat.choke(),
            PieceId::Ride => self.ride.choke(),
            PieceId::Crash => self.crash.choke(),
            _ => {}
        }
    }

    /// Strike any piece directly using `samplecore::Hit`.
    pub fn strike(&mut self, hit: Hit) {
        match hit.piece as usize {
            0 => self.kick.strike(hit),
            1 => self.snare.strike(hit),
            2 => self.sidestick.strike(hit),
            3 => self.tom_low.strike(hit),
            4 => self.tom_mid.strike(hit),
            5 => self.tom_high.strike(hit),
            6 => self.hihat.strike(hit),
            7 => self.ride.strike(hit),
            8 => self.crash.strike(hit),
            9 => self.clap.strike(hit),
            _ => {}
        }
    }

    /// Advance the entire 10-piece kit + multi-mic matrix by one stereo frame.
    #[inline]
    pub fn tick(&mut self) -> (f32, f32) {
        let raw = [
            self.kick.tick(),
            self.snare.tick(),
            self.sidestick.tick(),
            self.tom_low.tick(),
            self.tom_mid.tick(),
            self.tom_high.tick(),
            self.hihat.tick(),
            self.ride.tick(),
            self.crash.tick(),
            self.clap.tick(),
        ];
        for i in 0..PieceId::COUNT {
            let pk = raw[i].0.abs().max(raw[i].1.abs());
            let next = (self.levels[i] * self.level_decay).max(pk);
            self.levels[i] = if next < 1e-6 { 0.0 } else { next };
        }
        let ((l, r), _symp) = self.mics.tick(&raw);
        (l, r)
    }

    pub fn level(&self, piece: PieceId) -> f32 {
        self.levels[piece.index()]
    }

    pub fn active_pieces(&self) -> usize {
        [
            self.kick.awake(),
            self.snare.awake(),
            self.sidestick.awake(),
            self.tom_low.awake(),
            self.tom_mid.awake(),
            self.tom_high.awake(),
            self.hihat.awake(),
            self.ride.awake(),
            self.crash.awake(),
            self.clap.awake(),
        ]
        .into_iter()
        .filter(|&a| a)
        .count()
    }

    pub fn awake(&self) -> bool {
        self.active_pieces() > 0 || self.mics.awake()
    }
}
