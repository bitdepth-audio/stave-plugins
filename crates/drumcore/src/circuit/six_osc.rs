//! White-box 6-oscillator CMOS metallic network (808/909/CR-78 hi-hat, cymbal,
//! cowbell): six Schmitt-trigger square-wave oscillators at mutually
//! inharmonic RC frequencies plus XOR/ring-modulated metallic cross-terms,
//! shaped by dual resonant TPT bandpass/highpass stages and a dual-slope VCA.

use crate::prim::{Svf, T60_LN};

/// Classic TR-808 / CR-78 Schmitt-trigger frequencies, Hz.
const BASE_FREQS: [f32; 6] = [205.3, 304.4, 369.6, 522.7, 540.0, 800.0];

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SixOscSpec {
    /// Pitch multiplier on the 6-oscillator bank.
    pub pitch_scale: f32,
    /// Primary metallic resonant bandpass frequency, Hz.
    pub band1_hz: f32,
    pub band1_q: f32,
    /// Secondary high sizzle bandpass/highpass frequency, Hz.
    pub band2_hz: f32,
    pub band2_q: f32,
    /// Fast transient VCA T60, s.
    pub fast_t60: f32,
    /// Tail ring VCA T60, s.
    pub tail_t60: f32,
    /// Balance between fast chick/ping and sustained metallic ring (0..=1).
    pub tail_mix: f32,
}

#[derive(Clone, Debug)]
pub struct SixOscMetal {
    spec: SixOscSpec,
    phases: [f32; 6],
    steps: [f32; 6],
    bp1: Svf,
    bp2: Svf,
    hp: Svf,
    fast_env: f32,
    tail_env: f32,
    fast_mul: f32,
    tail_mul: f32,
    tune: f32,
    decay: f32,
    loss: f32,
    sample_rate: f32,
    awake: bool,
    clock: u32,
}

impl SixOscMetal {
    pub fn new(spec: SixOscSpec) -> Self {
        let mut m = Self {
            spec,
            phases: [0.0, 0.17, 0.31, 0.49, 0.63, 0.79],
            steps: [0.0; 6],
            bp1: Svf::default(),
            bp2: Svf::default(),
            hp: Svf::default(),
            fast_env: 0.0,
            tail_env: 0.0,
            fast_mul: 0.99,
            tail_mul: 0.999,
            tune: 1.0,
            decay: 1.0,
            loss: 1.0,
            sample_rate: 48_000.0,
            awake: false,
            clock: 0,
        };
        m.rebuild();
        m
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.rebuild();
        self.reset();
    }

    fn rebuild(&mut self) {
        let fs = self.sample_rate.max(8_000.0);
        for (i, &f) in BASE_FREQS.iter().enumerate() {
            let hz = (f * self.spec.pitch_scale * self.tune).clamp(40.0, 0.45 * fs);
            self.steps[i] = hz / fs;
        }
        self.bp1.set((self.spec.band1_hz * self.tune).clamp(200.0, 0.45 * fs), self.spec.band1_q, fs);
        self.bp2.set((self.spec.band2_hz * self.tune).clamp(400.0, 0.46 * fs), self.spec.band2_q, fs);
        self.hp.set((self.spec.band2_hz * 0.85).clamp(500.0, 0.44 * fs), 0.707, fs);
        let eff_decay = (self.decay / self.loss.max(0.1)).max(0.02);
        self.fast_mul = (-T60_LN / ((self.spec.fast_t60 * eff_decay).max(0.004) * fs)).exp();
        self.tail_mul = (-T60_LN / ((self.spec.tail_t60 * eff_decay).max(0.010) * fs)).exp();
    }

    pub fn set_tuning(&mut self, tune: f32, decay: f32) {
        if (tune - self.tune).abs() > 1e-5 || (decay - self.decay).abs() > 1e-5 {
            self.tune = tune.clamp(0.4, 2.5);
            self.decay = decay.clamp(0.05, 4.0);
            self.rebuild();
        }
    }

    pub fn set_loss(&mut self, loss: f32) {
        let loss = loss.clamp(0.2, 50.0);
        if (loss - self.loss).abs() > 1e-4 {
            self.loss = loss;
            let fs = self.sample_rate.max(8_000.0);
            let eff_decay = (self.decay / self.loss).max(0.01);
            self.fast_mul = (-T60_LN / ((self.spec.fast_t60 * eff_decay).max(0.003) * fs)).exp();
            self.tail_mul = (-T60_LN / ((self.spec.tail_t60 * eff_decay).max(0.006) * fs)).exp();
        }
    }

    pub fn reset(&mut self) {
        self.phases = [0.0, 0.17, 0.31, 0.49, 0.63, 0.79];
        self.bp1.reset();
        self.bp2.reset();
        self.hp.reset();
        self.fast_env = 0.0;
        self.tail_env = 0.0;
        self.awake = false;
        self.clock = 0;
    }

    pub fn strike(&mut self, velocity: f32) {
        let v = velocity.clamp(0.0, 1.5);
        self.fast_env = (self.fast_env * 0.35 + v).min(1.6);
        self.tail_env = (self.tail_env * 0.65 + v).min(1.6);
        self.awake = true;
    }

    pub fn awake(&self) -> bool {
        self.awake
    }

    #[inline]
    pub fn tick(&mut self) -> f32 {
        if !self.awake {
            return 0.0;
        }
        let mut sq = [0.0f32; 6];
        for i in 0..6 {
            let p = self.phases[i] + self.steps[i];
            self.phases[i] = p - p.floor();
            // Asymmetric CMOS duty (~48%) produces both even and odd partials.
            sq[i] = if self.phases[i] < 0.48 { 1.0 } else { -1.0 };
        }
        // Linear sum + CMOS XOR/ring cross-products.
        let sum = (sq[0] + sq[1] + sq[2] + sq[3] + sq[4] + sq[5]) * (1.0 / 6.0);
        let xor = (sq[0] * sq[3] + sq[1] * sq[4] + sq[2] * sq[5]) * (1.0 / 3.0);
        let raw = 0.62 * sum + 0.38 * xor;

        let mid = self.bp1.tick(raw).band;
        let top = self.hp.tick(self.bp2.tick(raw).band).high;
        let env = (1.0 - self.spec.tail_mix) * self.fast_env + self.spec.tail_mix * self.tail_env;
        self.fast_env *= self.fast_mul;
        self.tail_env *= self.tail_mul;

        self.clock = (self.clock + 1) & 31;
        if self.clock == 0 && self.fast_env + self.tail_env < 1e-6 {
            self.reset();
            return 0.0;
        }
        env * (0.45 * mid + 0.85 * top)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_osc_produces_high_metallic_spectrum_and_chokes_under_loss() {
        let mut m = SixOscMetal::new(SixOscSpec {
            pitch_scale: 1.0,
            band1_hz: 3_400.0,
            band1_q: 1.8,
            band2_hz: 7_600.0,
            band2_q: 1.4,
            fast_t60: 0.045,
            tail_t60: 0.35,
            tail_mix: 0.65,
        });
        m.prepare(48_000.0);
        m.strike(1.0);
        let mut peak = 0.0f32;
        for _ in 0..2_000 {
            peak = peak.max(m.tick().abs());
        }
        assert!(peak > 0.05);
        m.set_loss(25.0);
        for _ in 0..8_000 {
            m.tick();
        }
        assert!(!m.awake());
    }
}
