//! White-box bridged-T / twin-T analogue drum resonator (808/909 kick, tom,
//! conga, woodblock): an op-amp with an RC bridged-T network in its negative
//! feedback path (Werner, Abel & Smith, "A Physically-Informed, Circuit-Bendable,
//! Digital Model of the Roland TR-808 Bass Drum Circuit", DAFx 2014).
//!
//! Triggered by a differentiated diode-coupled pulse (positive transient spike
//! followed by a shallow RC discharge undershoot), with an exponential sweep
//! capacitor raising the instantaneous resonant frequency right after trigger
//! and internal op-amp collector clipping via exact-antiderivative ADAA.

use crate::prim::{Svf, Tanh1, T60_LN};

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BridgedTSpec {
    /// Resting resonant frequency f0, Hz.
    pub hz: f32,
    /// Decay time T60 at tune/decay = 1, s.
    pub t60: f32,
    /// Initial pitch sweep excursion in octaves/ratio (`f_start = f0 * (1 + sweep)`).
    pub sweep_ratio: f32,
    /// Sweep capacitor discharge time constant, s.
    pub sweep_tau_s: f32,
    /// Differentiated trigger pulse width, s.
    pub pulse_s: f32,
    /// High-frequency trigger click mix (diode pulse bleed into output).
    pub click: f32,
    /// Op-amp collector drive into ADAA saturation.
    pub drive: f32,
}

#[derive(Clone, Debug)]
pub struct BridgedT {
    spec: BridgedTSpec,
    tone_lp: Svf,
    clip: Tanh1,
    phase_re: f32,
    phase_im: f32,
    sweep_env: f32,
    sweep_mul: f32,
    pulse_env: f32,
    pulse_mul: f32,
    dc_cap: f32,
    tune: f32,
    decay: f32,
    sample_rate: f32,
    awake: bool,
    clock: u32,
}

impl BridgedT {
    pub fn new(spec: BridgedTSpec) -> Self {
        Self {
            spec,
            tone_lp: Svf::default(),
            clip: Tanh1::default(),
            phase_re: 0.0,
            phase_im: 0.0,
            sweep_env: 0.0,
            sweep_mul: 0.999,
            pulse_env: 0.0,
            pulse_mul: 0.95,
            dc_cap: 0.0,
            tune: 1.0,
            decay: 1.0,
            sample_rate: 48_000.0,
            awake: false,
            clock: 0,
        }
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.recompute_rates();
        self.reset();
    }

    fn recompute_rates(&mut self) {
        let fs = self.sample_rate.max(8_000.0);
        self.sweep_mul = (-1.0 / (self.spec.sweep_tau_s.max(1e-4) * fs)).exp();
        self.pulse_mul = (-1.0 / (self.spec.pulse_s.max(8e-5) * fs)).exp();
        self.tone_lp.set((self.spec.hz * self.tune * 7.5).clamp(180.0, 12_000.0), 0.707, fs);
    }

    pub fn set_tuning(&mut self, tune: f32, decay: f32) {
        let tune = tune.clamp(0.25, 4.0);
        let decay = decay.clamp(0.1, 4.0);
        if (tune - self.tune).abs() > 1e-5 || (decay - self.decay).abs() > 1e-5 {
            self.tune = tune;
            self.decay = decay;
            self.recompute_rates();
        }
    }

    pub fn reset(&mut self) {
        self.tone_lp.reset();
        self.clip.reset();
        self.phase_re = 0.0;
        self.phase_im = 0.0;
        self.sweep_env = 0.0;
        self.pulse_env = 0.0;
        self.dc_cap = 0.0;
        self.awake = false;
        self.clock = 0;
    }

    pub fn strike(&mut self, velocity: f32) {
        let v = velocity.clamp(0.0, 1.5);
        // Unidirectional diode-coupled trigger charge into the bridged-T capacitor
        // (starts `phase_im` smoothly from zero while delivering full fundamental body).
        self.phase_re = (self.phase_re * 0.5 + 0.72 * v).min(1.6);
        self.sweep_env = v.powf(0.75);
        self.pulse_env = v;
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
        let fs = self.sample_rate;
        // Differentiated trigger diode pulse: sharp positive transient + RC discharge.
        let prev_cap = self.dc_cap;
        self.dc_cap += 0.18 * (self.pulse_env - self.dc_cap);
        let trig = self.pulse_env - prev_cap;
        self.pulse_env *= self.pulse_mul;

        let f_inst = (self.spec.hz * self.tune * (1.0 + self.spec.sweep_ratio * self.sweep_env))
            .clamp(18.0, 0.44 * fs);
        self.sweep_env *= self.sweep_mul;

        let t60 = (self.spec.t60 * self.decay).max(0.008);
        let r = (-T60_LN / (t60 * fs)).exp();
        let (s, c) = (core::f32::consts::TAU * f_inst / fs).sin_cos();

        let re = self.phase_re;
        let im = self.phase_im;
        let drive_in = 0.015 * self.pulse_env;
        self.phase_re = re * (r * c) - im * (r * s) + drive_in;
        self.phase_im = re * (r * s) + im * (r * c);

        let raw = self.phase_im + self.spec.click * self.tone_lp.tick(trig).low;
        let y = self.clip.tick(raw * self.spec.drive) / self.spec.drive.max(0.5).tanh();

        self.clock = (self.clock + 1) & 31;
        if self.clock == 0 {
            let energy = self.phase_re * self.phase_re + self.phase_im * self.phase_im + self.pulse_env;
            if energy < 1e-12 {
                self.reset();
            }
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridged_t_sweeps_down_to_resting_pitch_and_sleeps() {
        let mut bt = BridgedT::new(BridgedTSpec {
            hz: 52.0,
            t60: 0.45,
            sweep_ratio: 2.6,
            sweep_tau_s: 0.018,
            pulse_s: 0.0008,
            click: 0.18,
            drive: 1.4,
        });
        bt.prepare(48_000.0);
        bt.strike(1.0);
        let mut early = Vec::with_capacity(2_400);
        let mut late = Vec::with_capacity(4_800);
        for n in 0..7_200 {
            let y = bt.tick();
            assert!(y.is_finite());
            if n < 2_400 {
                early.push(y);
            } else {
                late.push(y);
            }
        }
        let zc = |buf: &[f32]| buf.windows(2).filter(|w| w[0].signum() != w[1].signum()).count() as f32 / buf.len() as f32;
        assert!(zc(&early) > 1.3 * zc(&late), "early pitch sweep higher than tail");
        for _ in 0..96_000 {
            bt.tick();
        }
        assert!(!bt.awake());
    }
}
