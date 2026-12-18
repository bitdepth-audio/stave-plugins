//! White-box analogue multi-pulse RC handclap circuit: 4 sawtooth-decay
//! micro-slaps spaced ~11 ms apart (with seeded human timing jitter so every
//! hit has realistic ensemble spread) feeding a resonant ~1.15 kHz TPT
//! bandpass + reverberant filtered noise tail and ADAA op-amp clip.

use crate::prim::{Noise, Svf, Tanh1, T60_LN};
use samplecore::{bipolar, stream};

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct BurstClapSpec {
    /// Spacing between the 4 initial hand slaps, s (~0.011 s).
    pub spacing_s: f32,
    /// Sawtooth decay T60 of each micro-slap, s (~0.014 s).
    pub burst_t60: f32,
    /// Reverberant tail T60, s (~0.18 s).
    pub tail_t60: f32,
    /// Tail level relative to the slap cluster.
    pub tail_level: f32,
    /// Main vocal/palm cavity resonant bandpass, Hz & Q.
    pub band_hz: f32,
    pub band_q: f32,
    /// Crisp upper-palm crack presence bandpass, Hz.
    pub crack_hz: f32,
    pub seed: u32,
}

#[derive(Clone, Debug)]
pub struct BurstClap {
    spec: BurstClapSpec,
    noise: [Noise; 2],
    band: [Svf; 2],
    crack: [Svf; 2],
    clip: [Tanh1; 2],
    burst_times: [u32; 4],
    age: u32,
    burst_env: f32,
    tail_env: f32,
    burst_mul: f32,
    tail_mul: f32,
    amp: f32,
    next_burst: usize,
    tune: f32,
    decay: f32,
    sample_rate: f32,
    awake: bool,
    clock: u32,
}

impl BurstClap {
    pub fn new(spec: BurstClapSpec) -> Self {
        let mut c = Self {
            spec,
            noise: [Noise::new(spec.seed ^ 0xC1A9), Noise::new(spec.seed ^ 0x77E3)],
            band: [Svf::default(); 2],
            crack: [Svf::default(); 2],
            clip: [Tanh1::default(); 2],
            burst_times: [0; 4],
            age: 0,
            burst_env: 0.0,
            tail_env: 0.0,
            burst_mul: 0.99,
            tail_mul: 0.999,
            amp: 0.0,
            next_burst: 4,
            tune: 1.0,
            decay: 1.0,
            sample_rate: 48_000.0,
            awake: false,
            clock: 0,
        };
        c.rebuild();
        c
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.rebuild();
        self.reset();
    }

    fn rebuild(&mut self) {
        let fs = self.sample_rate.max(8_000.0);
        for b in &mut self.band {
            b.set((self.spec.band_hz * self.tune).clamp(300.0, 0.44 * fs), self.spec.band_q, fs);
        }
        for cr in &mut self.crack {
            cr.set((self.spec.crack_hz * self.tune).clamp(800.0, 0.45 * fs), 1.1, fs);
        }
        self.burst_mul = (-T60_LN / (self.spec.burst_t60.max(0.004) * fs)).exp();
        self.tail_mul = (-T60_LN / ((self.spec.tail_t60 * self.decay).max(0.02) * fs)).exp();
    }

    pub fn set_tuning(&mut self, tune: f32, decay: f32) {
        if (tune - self.tune).abs() > 1e-5 || (decay - self.decay).abs() > 1e-5 {
            self.tune = tune.clamp(0.5, 2.0);
            self.decay = decay.clamp(0.15, 3.0);
            self.rebuild();
        }
    }

    pub fn reset(&mut self) {
        for n in &mut self.noise {
            n.reset();
        }
        for b in &mut self.band {
            b.reset();
        }
        for cr in &mut self.crack {
            cr.reset();
        }
        for cl in &mut self.clip {
            cl.reset();
        }
        self.age = 0;
        self.burst_env = 0.0;
        self.tail_env = 0.0;
        self.next_burst = 4;
        self.awake = false;
        self.clock = 0;
    }

    pub fn strike(&mut self, velocity: f32, seed: u32, spread: f32) {
        let fs = self.sample_rate;
        self.amp = velocity.clamp(0.0, 1.5);
        let base_step = (self.spec.spacing_s * spread.clamp(0.4, 2.2) * fs).max(64.0);
        self.burst_times[0] = 0;
        let mut acc = 0.0f32;
        for i in 1..4 {
            let jitter = 1.0 + 0.22 * bipolar(stream(seed, i as u32));
            acc += (base_step * jitter).max(32.0);
            self.burst_times[i] = acc as u32;
        }
        self.age = 0;
        self.next_burst = 0;
        self.tail_env = self.amp * self.spec.tail_level;
        self.awake = true;
    }

    pub fn awake(&self) -> bool {
        self.awake
    }

    #[inline]
    pub fn tick(&mut self) -> (f32, f32) {
        if !self.awake {
            return (0.0, 0.0);
        }
        while self.next_burst < 4 && self.age >= self.burst_times[self.next_burst] {
            let weight = [0.88, 0.94, 1.0, 0.92][self.next_burst];
            self.burst_env = self.amp * weight;
            self.next_burst += 1;
        }
        self.age = self.age.saturating_add(1);

        let env_slap = self.burst_env;
        let env_tail = self.tail_env;
        self.burst_env *= self.burst_mul;
        self.tail_env *= self.tail_mul;

        let nl = self.noise[0].next();
        let nr = self.noise[1].next();
        // Slap burst is tighter toward centre; reverberant tail is wide stereo.
        let mono_slap = 0.5 * (nl + nr);
        let sl_l = env_slap * (0.82 * mono_slap + 0.18 * nl) + env_tail * nl;
        let sl_r = env_slap * (0.82 * mono_slap + 0.18 * nr) + env_tail * nr;

        let yl = self.band[0].tick(sl_l).band + 0.48 * self.crack[0].tick(sl_l).band;
        let yr = self.band[1].tick(sl_r).band + 0.48 * self.crack[1].tick(sl_r).band;
        let out_l = self.clip[0].tick(yl * 1.65);
        let out_r = self.clip[1].tick(yr * 1.65);

        self.clock = (self.clock + 1) & 31;
        if self.clock == 0 && self.next_burst >= 4 && self.burst_env + self.tail_env < 1e-6 {
            self.reset();
            return (0.0, 0.0);
        }
        (out_l, out_r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clap_emits_multiple_peaks_and_settles() {
        let mut c = BurstClap::new(BurstClapSpec {
            spacing_s: 0.011,
            burst_t60: 0.014,
            tail_t60: 0.18,
            tail_level: 0.32,
            band_hz: 1_150.0,
            band_q: 1.9,
            crack_hz: 2_800.0,
            seed: 19,
        });
        c.prepare(48_000.0);
        c.strike(1.0, 77, 1.0);
        let mut win_rms = [0.0f32; 6];
        for (w, slot) in win_rms.iter_mut().enumerate() {
            let mut sq = 0.0;
            for _ in 0..528 {
                let (l, _) = c.tick();
                sq += l * l;
                let _ = w;
            }
            *slot = (sq / 528.0).sqrt();
        }
        assert!(win_rms[0] > 0.03 && win_rms[2] > 0.03, "multi-burst energy: {win_rms:?}");
        for _ in 0..48_000 {
            c.tick();
        }
        assert!(!c.awake());
    }
}
