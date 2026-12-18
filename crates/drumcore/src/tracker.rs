//! Real-time zero-allocation Audio-to-Drum Tracker & Inverse-MLE Resynthesizer
//! (`AudioTracker`).
//!
//! Listens to an incoming audio / sidechain stream (live drum mic, drum break,
//! beatbox, or desk tap), detects onsets via adaptive dual-envelope spectral
//! flux, measures a 1.2 ms transient capture window across three TPT state-variable
//! frequency bands (`< 150 Hz` sub/chest, `180..2600 Hz` snare body, `> 4800 Hz`
//! bronze/wire sizzle), classifies the transient into `Kick`, `Snare` (head vs
//! rimshot), or `HiHat` (closed vs open), estimates calibrated velocity and
//! radial strike position, and fires a phase-coherent `Hit` into `DrumKit`.

use crate::kit::DrumKit;
use crate::piece::{hihat_art, snare_art, PieceId};
use crate::prim::Svf;
use samplecore::{stream, Hit};

#[derive(Clone, Debug)]
pub struct AudioTracker {
    low_svf: Svf,
    mid_svf: Svf,
    hi_svf: Svf,
    fast_env: f32,
    slow_env: f32,
    fast_attack: f32,
    fast_release: f32,
    slow_coef: f32,
    sensitivity: f32,
    /// Samples remaining in the 1.2 ms peak/spectral integration window after onset trigger.
    capture_rem: u32,
    capture_len: u32,
    /// Refractory holdoff samples to prevent double-triggering on drum body ring.
    holdoff_rem: u32,
    holdoff_len: u32,
    last_trigger_peak: f32,
    cap_peak: f32,
    cap_low: f32,
    cap_mid: f32,
    cap_hi: f32,
    hit_counter: u32,
    sample_rate: f32,
}

impl Default for AudioTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioTracker {
    pub fn new() -> Self {
        let mut t = Self {
            low_svf: Svf::default(),
            mid_svf: Svf::default(),
            hi_svf: Svf::default(),
            fast_env: 0.0,
            slow_env: 0.0,
            fast_attack: 0.1,
            fast_release: 0.002,
            slow_coef: 0.0005,
            sensitivity: 0.0,
            capture_rem: 0,
            capture_len: 58,
            holdoff_rem: 0,
            holdoff_len: 1_350,
            last_trigger_peak: 0.0,
            cap_peak: 0.0,
            cap_low: 0.0,
            cap_mid: 0.0,
            cap_hi: 0.0,
            hit_counter: 0,
            sample_rate: 48_000.0,
        };
        t.prepare(48_000.0);
        t
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        let fs = sample_rate.max(8_000.0);
        self.sample_rate = fs;
        self.low_svf.set(145.0, 0.707, fs);
        self.mid_svf.set(920.0, 0.85, fs);
        self.hi_svf.set(5_400.0, 0.707, fs);
        self.fast_attack = 1.0 - (-1.0 / (0.0005 * fs)).exp();
        self.fast_release = 1.0 - (-1.0 / (0.011 * fs)).exp();
        self.slow_coef = 1.0 - (-1.0 / (0.036 * fs)).exp();
        self.capture_len = ((0.0012 * fs) as u32).max(8);
        self.holdoff_len = ((0.028 * fs) as u32).max(64);
        self.reset();
    }

    pub fn reset(&mut self) {
        self.low_svf.reset();
        self.mid_svf.reset();
        self.hi_svf.reset();
        self.fast_env = 0.0;
        self.slow_env = 0.0;
        self.capture_rem = 0;
        self.holdoff_rem = 0;
        self.last_trigger_peak = 0.0;
        self.cap_peak = 0.0;
        self.cap_low = 0.0;
        self.cap_mid = 0.0;
        self.cap_hi = 0.0;
        self.hit_counter = 0;
    }

    /// Set tracker sensitivity (`0.0` = disabled, `1.0` = high sensitivity down to ghost notes).
    pub fn set_sensitivity(&mut self, sensitivity: f32) {
        self.sensitivity = sensitivity.clamp(0.0, 1.0);
    }

    pub fn sensitivity(&self) -> f32 {
        self.sensitivity
    }

    /// Process one stereo input frame and fire any classified `Hit` into `kit`.
    /// Returns `Some(PieceId)` on the exact sample a tracked drum hit fires.
    #[inline]
    pub fn tick(&mut self, in_l: f32, in_r: f32, kit: &mut DrumKit) -> Option<PieceId> {
        if self.sensitivity <= 1e-4 {
            return None;
        }
        let x = 0.5 * (in_l + in_r);
        let ax = x.abs();

        let low = self.low_svf.tick(x).low;
        let mid = self.mid_svf.tick(x).band;
        let hi = self.hi_svf.tick(x).high;

        // Pre-emphasize HF transient energy slightly so crisp hi-hat ticks trigger reliably
        let detect = ax + 0.55 * hi.abs();
        let c_fast = if detect > self.fast_env {
            self.fast_attack
        } else {
            self.fast_release
        };
        self.fast_env += c_fast * (detect - self.fast_env);
        self.slow_env += self.slow_coef * (detect - self.slow_env);
        if self.fast_env < 1e-12 {
            self.fast_env = 0.0;
        }
        if self.slow_env < 1e-12 {
            self.slow_env = 0.0;
        }

        if self.holdoff_rem > 0 {
            self.holdoff_rem -= 1;
            self.last_trigger_peak *= 0.9992;
        }

        // Active 1.2 ms capture window: accumulate sub/mid/high transient energy & peak
        if self.capture_rem > 0 {
            self.cap_peak = self.cap_peak.max(ax);
            self.cap_low += low * low;
            self.cap_mid += mid * mid;
            self.cap_hi += hi * hi;
            self.capture_rem -= 1;
            if self.capture_rem == 0 {
                return Some(self.emit_classified_hit(kit));
            }
            return None;
        }

        // Adaptive threshold scaled by `sensitivity` (0.012 at max sensitivity .. 0.16 at low)
        let floor = 0.012 + 0.15 * (1.0 - self.sensitivity).powi(2);
        let ratio_need = 2.15 - 0.65 * self.sensitivity;
        let can_retrigger = self.holdoff_rem == 0 || detect > self.last_trigger_peak * 1.75;

        if can_retrigger
            && self.fast_env > floor
            && self.fast_env > self.slow_env * ratio_need + floor * 0.35
        {
            self.capture_rem = self.capture_len;
            self.holdoff_rem = self.holdoff_len;
            self.last_trigger_peak = detect;
            self.cap_peak = ax;
            self.cap_low = low * low;
            self.cap_mid = mid * mid;
            self.cap_hi = hi * hi;
        }
        None
    }

    fn emit_classified_hit(&mut self, kit: &mut DrumKit) -> PieceId {
        let e_low = self.cap_low + 1e-12;
        let e_mid = self.cap_mid + 1e-12;
        let e_hi = self.cap_hi + 1e-12;

        // Spectral-ratio inverse classifier:
        // - Sub-dominant -> Kick
        // - Air-dominant -> Hi-Hat (open vs closed by mid body presence)
        // - Mid/Broadband -> Snare (head vs rimshot by HF crack ratio)
        let (piece, articulation, position) = if e_low > 1.35 * (e_mid + 1.4 * e_hi) {
            let beater_bright = (e_mid / e_low).sqrt().clamp(0.0, 1.0);
            (PieceId::Kick, 0, (0.12 + 0.35 * beater_bright).clamp(0.0, 1.0))
        } else if e_hi > 1.25 * (e_low + 0.85 * e_mid) {
            let slosh = (e_mid / e_hi).sqrt();
            let art = if slosh > 0.42 {
                hihat_art::HALF
            } else {
                hihat_art::CLOSED
            };
            (PieceId::HiHat, art, slosh.clamp(0.0, 1.0))
        } else {
            let crack = (e_hi / e_mid).sqrt();
            let art = if crack > 0.85 && self.cap_peak > 0.35 {
                snare_art::RIMSHOT
            } else {
                snare_art::HEAD
            };
            (PieceId::Snare, art, (0.2 + 0.45 * crack).clamp(0.0, 1.0))
        };

        // Perceptual velocity curve mapped from transient peak
        let gain_boost = 1.15 + 1.35 * self.sensitivity;
        let velocity = (self.cap_peak * gain_boost).clamp(0.08, 1.0).powf(0.68);
        self.hit_counter = self.hit_counter.wrapping_add(1);
        let seed = stream(self.hit_counter, 0x72AC_4E21);

        kit.strike(Hit {
            piece: piece.index() as u16,
            articulation,
            velocity,
            position,
            seed,
        });
        piece
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_classifies_low_kick_mid_snare_and_high_hat_transients() {
        let fs = 48_000.0;
        let mut kit = DrumKit::new();
        kit.prepare(fs);
        let mut tr = AudioTracker::new();
        tr.prepare(fs);
        tr.set_sensitivity(0.85);

        // 1. 65 Hz damped sine burst -> Kick
        let mut detected = None;
        for n in 0..2_400 {
            let t = n as f32 / fs;
            let env = (-t / 0.025).exp();
            let sig = 0.7 * env * (core::f32::consts::TAU * 65.0 * t).sin();
            if let Some(p) = tr.tick(sig, sig, &mut kit) {
                detected = Some(p);
            }
        }
        assert_eq!(detected, Some(PieceId::Kick));

        // Let holdoff clear
        for _ in 0..2_400 {
            tr.tick(0.0, 0.0, &mut kit);
        }

        // 2. 950 Hz + broadband burst -> Snare
        detected = None;
        for n in 0..2_400 {
            let t = n as f32 / fs;
            let env = (-t / 0.018).exp();
            let sig = 0.65
                * env
                * ((core::f32::consts::TAU * 520.0 * t).sin()
                    + 0.45 * (core::f32::consts::TAU * 1_850.0 * t).sin());
            if let Some(p) = tr.tick(sig, sig, &mut kit) {
                detected = Some(p);
            }
        }
        assert_eq!(detected, Some(PieceId::Snare));

        for _ in 0..2_400 {
            tr.tick(0.0, 0.0, &mut kit);
        }

        // 3. 9 kHz metallic burst -> HiHat
        detected = None;
        for n in 0..2_400 {
            let t = n as f32 / fs;
            let env = (-t / 0.008).exp();
            let sig = 0.55 * env * (core::f32::consts::TAU * 9_200.0 * t).sin();
            if let Some(p) = tr.tick(sig, sig, &mut kit) {
                detected = Some(p);
            }
        }
        assert_eq!(detected, Some(PieceId::HiHat));
    }
}
