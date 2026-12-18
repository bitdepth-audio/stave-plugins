//! Full 10-piece `DrumKit` engine, General MIDI + Superior Drummer 3 (SD3)
//! MIDI keymap, continuous CC4 hi-hat pedal, choke groups, and per-piece
//! activity metering.

use crate::mics::{KitBuses, MicMix, Mics};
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
    /// Sympathetic snare bottom-head & wire coupling (`0.0` = isolated, `1.0` = studio live buzz).
    sympathy: f32,
    /// Two-hand drummer stick model: samples elapsed since last strike per piece & current hand (`0`=R, `1`=L).
    since_last_hit: [u32; PieceId::COUNT],
    stick_hand: [u8; PieceId::COUNT],
    hand_alt_window: u32,
    hand_variation: [f32; PieceId::COUNT],
    /// MPE / aftertouch pressure-driven press/buzz roll & cymbal swell physics.
    held_pieces: [u8; PieceId::COUNT],
    piece_pressure: [f32; PieceId::COUNT],
    global_pressure: f32,
    roll_phase: [f32; PieceId::COUNT],
    roll_energy: [f32; PieceId::COUNT],
    sample_rate: f32,
    /// Cached modal-proximity weights [kick, tom low, tom mid, tom high] vs the snare head
    /// (recomputed only when a tuning changes, never per sample).
    symp_w: [f32; 4],
    /// Fundamentals the weights were computed for [snare, kick, tom low, mid, high].
    symp_f: [f32; 5],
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
            sympathy: 0.45,
            since_last_hit: [1_000_000; PieceId::COUNT],
            stick_hand: [0; PieceId::COUNT],
            hand_alt_window: 6_960, // 145 ms at 48 kHz
            hand_variation: [0.6; PieceId::COUNT],
            held_pieces: [0; PieceId::COUNT],
            piece_pressure: [0.0; PieceId::COUNT],
            global_pressure: 0.0,
            roll_phase: [0.0; PieceId::COUNT],
            roll_energy: [0.0; PieceId::COUNT],
            sample_rate: 48_000.0,
            symp_w: [1.0; 4],
            symp_f: [-1.0; 5],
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
        let fs = sample_rate.max(8_000.0);
        self.sample_rate = fs;
        self.level_decay = (-1.0 / (0.085 * fs)).exp();
        self.hand_alt_window = (0.145 * fs) as u32;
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
        self.since_last_hit = [1_000_000; PieceId::COUNT];
        self.stick_hand = [0; PieceId::COUNT];
        self.held_pieces = [0; PieceId::COUNT];
        self.piece_pressure = [0.0; PieceId::COUNT];
        self.global_pressure = 0.0;
        self.roll_phase = [0.0; PieceId::COUNT];
        self.roll_energy = [0.0; PieceId::COUNT];
        self.hits = 0;
    }

    pub fn set_voicing(&mut self, piece: PieceId, voicing: Voicing) {
        self.hand_variation[piece.index()] = voicing.variation;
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
        if matches!(piece, PieceId::Kick | PieceId::Snare | PieceId::TomLow | PieceId::TomMid | PieceId::TomHigh) {
            let f = [
                self.snare.fundamental_hz(),
                self.kick.fundamental_hz(),
                self.tom_low.fundamental_hz(),
                self.tom_mid.fundamental_hz(),
                self.tom_high.fundamental_hz(),
            ];
            if f.iter().zip(&self.symp_f).any(|(a, b)| (a - b).abs() > 1e-3) {
                self.symp_f = f;
                self.symp_w = [
                    Self::modal_sympathy_weight(f[1], f[0]),
                    Self::modal_sympathy_weight(f[2], f[0]),
                    Self::modal_sympathy_weight(f[3], f[0]),
                    Self::modal_sympathy_weight(f[4], f[0]),
                ];
            }
        }
    }

    pub fn set_mic_mix(&mut self, mix: MicMix) {
        self.mics.set_mix(mix);
    }

    /// Set tuning-sensitive sympathetic snare buzz amount (`0.0..=1.5`).
    pub fn set_sympathy(&mut self, sympathy: f32) {
        self.sympathy = sympathy.clamp(0.0, 1.5);
    }

    pub fn sympathy(&self) -> f32 {
        self.sympathy
    }

    /// Set MPE per-note pressure (`0.0..=1.0`) on a MIDI drum key for physical press/buzz rolls
    /// and multi-stroke cymbal swells.
    pub fn set_key_pressure(&mut self, key: i16, pressure: f32) {
        if let Some((piece, _)) = map_midi_key(key) {
            self.set_piece_pressure(piece, pressure);
        }
    }

    pub fn set_piece_pressure(&mut self, piece: PieceId, pressure: f32) {
        let idx = piece.index();
        let p = pressure.clamp(0.0, 1.0);
        let delta = (p - self.piece_pressure[idx]).max(0.0);
        self.piece_pressure[idx] = p;
        if p > 0.08 {
            self.roll_energy[idx] = (self.roll_energy[idx] + 0.85 * delta + 0.15 * p).min(1.0);
        }
    }

    /// Set channel aftertouch pressure (`0.0..=1.0`), driving rebound rolls/swells on any held drum key.
    pub fn set_global_pressure(&mut self, pressure: f32) {
        let p = pressure.clamp(0.0, 1.0);
        let delta = (p - self.global_pressure).max(0.0);
        self.global_pressure = p;
        if p > 0.08 {
            for i in 0..PieceId::COUNT {
                if self.held_pieces[i] > 0 {
                    self.roll_energy[i] = (self.roll_energy[i] + 0.85 * delta + 0.15 * p).min(1.0);
                }
            }
        }
    }

    /// Release a held MIDI drum key (stops active stick-pressure rebound on that piece).
    pub fn release_key(&mut self, key: i16) {
        if let Some((piece, _)) = map_midi_key(key) {
            let idx = piece.index();
            self.held_pieces[idx] = self.held_pieces[idx].saturating_sub(1);
            if self.held_pieces[idx] == 0 {
                self.piece_pressure[idx] = 0.0;
                self.roll_energy[idx] = 0.0;
            }
        }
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
        let idx = piece.index();
        self.held_pieces[idx] = self.held_pieces[idx].saturating_add(1);
        self.roll_energy[idx] = velocity.clamp(0.15, 1.0);
        self.roll_phase[idx] = 0.0;
        let seed = self.next_seed();
        self.strike(Hit {
            piece: idx as u16,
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

    /// Strike any piece directly using `samplecore::Hit`, applying two-hand (`Left`/`Right`)
    /// physical stick alternation on rapid subdivisions (<145 ms).
    pub fn strike(&mut self, mut hit: Hit) {
        let idx = hit.piece as usize;
        if idx < PieceId::COUNT {
            if self.since_last_hit[idx] <= self.hand_alt_window {
                self.stick_hand[idx] ^= 1;
            } else {
                self.stick_hand[idx] = 0; // Dominant hand on isolated / backbeat strikes
            }
            self.since_last_hit[idx] = 0;

            if self.stick_hand[idx] == 1 {
                let var = self.hand_variation[idx].clamp(0.0, 1.0);
                // Left/off-hand lands a couple mm off the right stick's spot with subtle mass asymmetry
                hit.position = (hit.position + 0.055 * var).clamp(0.0, 1.0);
                hit.velocity = (hit.velocity * (1.0 - 0.032 * var)).clamp(0.01, 1.0);
                hit.seed ^= 0x1EF7_4A1D;
            }
        }
        self.dispatch_strike(hit);
    }

    fn dispatch_strike(&mut self, hit: Hit) {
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

    /// Modal frequency proximity factor between a source drum (`f_src`) and the snare's
    /// resonant head (`f_sn`), peaking when `f_src` or `2 * f_src` aligns with `f_sn`.
    #[inline]
    fn modal_sympathy_weight(f_src: f32, f_sn: f32) -> f32 {
        let ratio = (f_src.max(25.0) / f_sn.max(50.0)).ln();
        let oct_ratio = ((2.0 * f_src.max(25.0)) / f_sn.max(50.0)).ln();
        let direct = (-ratio * ratio / 0.20).exp();
        let octave = (-oct_ratio * oct_ratio / 0.24).exp();
        0.35 + 0.95 * direct + 0.65 * octave
    }

    #[inline]
    fn step_pressure_rolls(&mut self) {
        let dt = 1.0 / self.sample_rate;
        let energy_decay = 1.0 - dt * 0.72; // ~1.4 s natural stick-bounce energy decay unless cymbals swell
        for idx in 0..PieceId::COUNT {
            self.since_last_hit[idx] = self.since_last_hit[idx].saturating_add(1);
            if self.held_pieces[idx] == 0 && self.piece_pressure[idx] <= 0.08 {
                continue;
            }
            let p = self.piece_pressure[idx].max(if self.held_pieces[idx] > 0 {
                self.global_pressure
            } else {
                0.0
            });
            if p <= 0.08 {
                continue;
            }
            let is_cymbal = matches!(idx, 6..=8);
            if is_cymbal {
                // Continuous mallet/stick cymbal swell tracks down-force directly!
                self.roll_energy[idx] = p;
            } else {
                self.roll_energy[idx] *= energy_decay;
            }
            if self.roll_energy[idx] < 0.04 {
                continue;
            }
            // Down-force narrows stick clearance, accelerating the bounce rate. Two-hand
            // press rolls top out near 60 Hz on drums; mallet cymbal swells near 30 Hz.
            let bounce_hz = if is_cymbal { 9.0 + 21.0 * p * p } else { 14.5 + 45.5 * p * p };
            self.roll_phase[idx] += bounce_hz * dt;
            if self.roll_phase[idx] >= 1.0 {
                self.roll_phase[idx] -= 1.0;
                let seed = self.next_seed();
                let art = match idx {
                    1 => snare_art::BUZZ,
                    6 => hihat_art::HALF,
                    7 => ride_art::EDGE,
                    8 => crash_art::BOW,
                    _ => 0,
                };
                let vel = (self.roll_energy[idx] * (0.26 + 0.34 * p)).clamp(0.05, 0.72);
                self.dispatch_strike(Hit {
                    piece: idx as u16,
                    articulation: art,
                    velocity: vel,
                    position: (0.32 + 0.25 * p).clamp(0.0, 1.0),
                    seed,
                });
            }
        }
    }

    /// Advance the entire 10-piece kit + sympathetic coupling + studio multi-mic matrix,
    /// returning discrete multi-out `KitBuses` alongside the summed `master` stereo mix.
    #[inline]
    pub fn tick_buses(&mut self) -> KitBuses {
        self.step_pressure_rolls();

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
        let (buses, _bleed_symp) = self.mics.tick_buses(&raw);

        // Tuning-sensitive physical sympathetic snare wire excitation from Kick & Toms!
        if self.sympathy > 1e-3 {
            let k_m = 0.5 * (raw[0].0 + raw[0].1);
            let tl_m = 0.5 * (raw[3].0 + raw[3].1);
            let tm_m = 0.5 * (raw[4].0 + raw[4].1);
            let th_m = 0.5 * (raw[5].0 + raw[5].1);
            if (k_m.abs() + tl_m.abs() + tm_m.abs() + th_m.abs()) > 1e-3 {
                let [wk, wtl, wtm, wth] = self.symp_w;
                let air_pressure =
                    (k_m * wk * 0.36 + tl_m * wtl * 0.42 + tm_m * wtm * 0.48 + th_m * wth * 0.52)
                        * self.sympathy
                        * 0.16;
                self.snare.push_sympathetic(air_pressure);
            }
        }
        buses
    }

    /// Advance the entire 10-piece kit + multi-mic matrix by one stereo frame.
    #[inline]
    pub fn tick(&mut self) -> (f32, f32) {
        self.tick_buses().master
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
        self.active_pieces() > 0
            || self.mics.awake()
            || (0..PieceId::COUNT).any(|i| {
                let p = self.piece_pressure[i].max(if self.held_pieces[i] > 0 {
                    self.global_pressure
                } else {
                    0.0
                });
                p > 0.08 && self.roll_energy[i] >= 0.04
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sympathetic_snare_buzz_is_tuning_sensitive_and_respects_sympathy_knob() {
        let measure_snare_stem = |tom_tune: f32, sympathy: f32| -> f32 {
            let mut kit = DrumKit::new();
            kit.prepare(48_000.0);
            kit.set_sympathy(sympathy);
            kit.set_mic_mix(MicMix {
                bleed: 0.0, // isolate pure physical snare wire sympathy from close-mic electrical bleed
                ..MicMix::default()
            });
            kit.set_voicing(
                PieceId::TomHigh,
                Voicing {
                    tune: tom_tune,
                    ..Voicing::default()
                },
            );
            kit.trigger_key(48, 0.92, 0.25); // High tom (~179 Hz, right next to Snare ~187 Hz!)
            let mut sn_e = 0.0f32;
            for _ in 0..12_000 {
                let b = kit.tick_buses();
                sn_e += b.snare.0 * b.snare.0 + b.snare.1 * b.snare.1;
            }
            sn_e
        };

        let e_off = measure_snare_stem(1.0, 0.0);
        let e_resonant = measure_snare_stem(1.04, 1.0); // Tom tuned right onto snare fundamental
        let e_detuned = measure_snare_stem(1.55, 1.0); // Tom detuned far away from snare fundamental
        assert_eq!(e_off, 0.0, "zero sympathy & zero bleed must leave snare stem completely silent");
        assert!(e_resonant > 1e-3, "kick/tom pressure wave must excite physical snare wires ({e_resonant})");
        assert!(
            e_resonant > 1.35 * e_detuned,
            "resonant tom tuning ({e_resonant}) must excite snare wires stronger than detuned ({e_detuned})"
        );
    }

    #[test]
    fn channel_aftertouch_rolls_every_held_key() {
        let tail = |aftertouch: bool| -> f32 {
            let mut kit = DrumKit::new();
            kit.prepare(48_000.0);
            kit.trigger_key(38, 0.8, 0.3);
            if aftertouch {
                kit.set_global_pressure(0.8);
            }
            let mut e = 0.0f32;
            for n in 0..48_000 {
                let (l, r) = kit.tick();
                if n >= 24_000 {
                    e += l * l + r * r;
                }
            }
            e
        };
        let (plain, rolled) = (tail(false), tail(true));
        assert!(rolled > 4.0 * plain.max(1e-9), "aftertouch roll ({rolled} vs {plain})");
    }

    #[test]
    fn mpe_pressure_drives_snare_buzz_roll_and_room_fet_smash_reports_gr() {
        let mut kit = DrumKit::new();
        kit.prepare(48_000.0);
        kit.set_mic_mix(MicMix {
            room: 0.65,
            smash: 0.90,
            ..MicMix::default()
        });
        kit.trigger_key(38, 0.85, 0.3);
        kit.set_key_pressure(38, 0.82);

        let mut early_e = 0.0f32;
        let mut sustain_roll_e = 0.0f32;
        let mut peak_gr = 0.0f32;
        for n in 0..36_000 {
            let b = kit.tick_buses();
            let p = b.master.0 * b.master.0 + b.master.1 * b.master.1;
            if n < 12_000 {
                early_e += p;
            } else {
                sustain_roll_e += p;
            }
            peak_gr = peak_gr.max(b.smash_gr);
        }
        assert!(early_e > 1.0);
        assert!(sustain_roll_e > 0.25, "held pressure must sustain multi-bounce press roll ({sustain_roll_e})");
        assert!(peak_gr > 0.05, "FET room smash compressor must engage and report GR ({peak_gr})");

        kit.release_key(38);
        for _ in 0..144_000 {
            kit.tick();
        }
        assert!(!kit.awake(), "kit must sleep cleanly after key release");
    }
}
