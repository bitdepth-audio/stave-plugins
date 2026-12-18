//! Black-box learned neural drum transient & spectral-residual synthesizer,
//! trained by Maximum Likelihood Estimation (Itakura–Saito + multi-resolution
//! log-spectral Gaussian NLL) on the residual between the white+gray-box
//! models and our 10,000+ real drum sample corpus.
//!
//! Architecture (100% zero-allocation audio thread, f32 static weights):
//! - Input conditioning vector `c ∈ R^6` on `strike`:
//!   `[velocity, position, log2(tune), circuit_mix, rr_a, rr_b]`
//! - 2-layer MLP (`6 -> 12 (tanh) -> 20`):
//!   - `0..8`: initial log-amplitudes (`softplus`) for an 8-band octave-spaced
//!     TPT SVF stochastic+impulsive residual resonator bank
//!     (`[65, 145, 330, 760, 1750, 3800, 7800, 13500] Hz`),
//!   - `8..16`: per-band decay rates (`2 ms .. 220 ms`), capturing non-uniform
//!     attack click, shell knock, and wire/plate transient evolution,
//!   - `16`: early non-exponential swell inflection (`t · e^{-t/τ_s}`),
//!   - `17`: dipolar transient click amplitude,
//!   - `18`: dipolar transient click frequency (`250 Hz .. 7500 Hz`),
//!   - `19`: stereo micro-decorrelation width.

use crate::prim::{Noise, Svf, T60_LN};

pub const BANDS: usize = 8;
pub const IN_DIM: usize = 6;
pub const HID_DIM: usize = 12;
pub const OUT_DIM: usize = 20;

/// Octave-spaced residual centre frequencies, Hz.
pub const BAND_HZ: [f32; BANDS] = [65.0, 145.0, 330.0, 760.0, 1_750.0, 3_800.0, 7_800.0, 13_500.0];
pub const BAND_Q: [f32; BANDS] = [1.25, 1.30, 1.35, 1.35, 1.25, 1.15, 1.05, 0.95];

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct LearnedSpec {
    pub w1: [[f32; IN_DIM]; HID_DIM],
    pub b1: [f32; HID_DIM],
    pub w2: [[f32; HID_DIM]; OUT_DIM],
    pub b2: [f32; OUT_DIM],
    pub gain: f32,
    pub seed: u32,
    /// 3-stage Causal Dilated WaveNet attack grain taps (dilations d = 1, 3, 9; receptive field = 40 samples).
    pub wn_d1: [f32; 3],
    pub wn_d3: [f32; 3],
    pub wn_d9: [f32; 3],
    pub wn_gain: f32,
    /// 6-subframe LPC-deconvolved sub-18ms micro-attack contour (`0, 0.8, 2.0, 4.2, 7.8, 12.5, 18.0 ms`).
    pub micro_env: [f32; 6],
}

const MICRO_TIMES_S: [f32; 7] = [0.0, 0.0008, 0.0020, 0.0042, 0.0078, 0.0125, 0.0180];
const WN_RING: usize = 32;

#[inline]
fn softplus(x: f32) -> f32 {
    if x > 12.0 {
        x
    } else if x < -12.0 {
        x.exp()
    } else {
        (1.0 + x.exp()).ln()
    }
}

#[inline]
fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x.clamp(-16.0, 16.0)).exp())
}

#[derive(Clone, Debug)]
pub struct NeuralResidual {
    spec: LearnedSpec,
    filters_l: [Svf; BANDS],
    filters_r: [Svf; BANDS],
    noise: [Noise; 2],
    env: [f32; BANDS],
    mul: [f32; BANDS],
    swell_amp: f32,
    swell_env: f32,
    swell_age: f32,
    swell_mul: f32,
    click_env: f32,
    click_phase: f32,
    click_step: f32,
    click_mul: f32,
    wn_x: [[f32; 8]; 2],
    wn_h1: [[f32; 16]; 2],
    wn_h2: [[f32; WN_RING]; 2],
    wn_pos: usize,
    wn_age_s: f32,
    wn_scale: f32,
    wn_active: bool,
    stereo_width: f32,
    amount: f32,
    sample_rate: f32,
    awake: bool,
    clock: u32,
}

impl NeuralResidual {
    pub fn new(spec: LearnedSpec) -> Self {
        let mut n = Self {
            spec,
            filters_l: [Svf::default(); BANDS],
            filters_r: [Svf::default(); BANDS],
            noise: [Noise::new(spec.seed ^ 0xA17E), Noise::new(spec.seed ^ 0x3D91)],
            env: [0.0; BANDS],
            mul: [0.99; BANDS],
            swell_amp: 0.0,
            swell_env: 0.0,
            swell_age: 0.0,
            swell_mul: 0.995,
            click_env: 0.0,
            click_phase: 0.0,
            click_step: 0.05,
            click_mul: 0.95,
            wn_x: [[0.0; 8]; 2],
            wn_h1: [[0.0; 16]; 2],
            wn_h2: [[0.0; WN_RING]; 2],
            wn_pos: 0,
            wn_age_s: 0.0,
            wn_scale: 0.0,
            wn_active: false,
            stereo_width: 0.35,
            amount: 1.0,
            sample_rate: 48_000.0,
            awake: false,
            clock: 0,
        };
        n.rebuild_filters();
        n
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8_000.0);
        self.rebuild_filters();
        self.reset();
    }

    fn rebuild_filters(&mut self) {
        let fs = self.sample_rate;
        for b in 0..BANDS {
            let hz = BAND_HZ[b].min(0.45 * fs);
            self.filters_l[b].set(hz, BAND_Q[b], fs);
            self.filters_r[b].set(hz, BAND_Q[b], fs);
        }
    }

    pub fn set_amount(&mut self, amount: f32) {
        self.amount = amount.clamp(0.0, 2.0);
    }

    pub fn reset(&mut self) {
        for b in 0..BANDS {
            self.filters_l[b].reset();
            self.filters_r[b].reset();
            self.env[b] = 0.0;
        }
        for n in &mut self.noise {
            n.reset();
        }
        self.swell_amp = 0.0;
        self.swell_env = 0.0;
        self.swell_age = 0.0;
        self.click_env = 0.0;
        self.click_phase = 0.0;
        self.wn_x = [[0.0; 8]; 2];
        self.wn_h1 = [[0.0; 16]; 2];
        self.wn_h2 = [[0.0; WN_RING]; 2];
        self.wn_pos = 0;
        self.wn_age_s = 0.0;
        self.wn_scale = 0.0;
        self.wn_active = false;
        self.awake = false;
        self.clock = 0;
    }

    /// Forward pass of the MLE-trained neural network (`6 -> 12 -> 20`).
    /// Exact pure function so tests can verify parity against Python MLE.
    pub fn forward(&self, cond: &[f32; IN_DIM]) -> [f32; OUT_DIM] {
        let mut h = [0.0f32; HID_DIM];
        for i in 0..HID_DIM {
            let mut s = self.spec.b1[i];
            for j in 0..IN_DIM {
                s += self.spec.w1[i][j] * cond[j];
            }
            h[i] = s.tanh();
        }
        let mut out = [0.0f32; OUT_DIM];
        for k in 0..OUT_DIM {
            let mut s = self.spec.b2[k];
            for i in 0..HID_DIM {
                s += self.spec.w2[k][i] * h[i];
            }
            out[k] = s;
        }
        out
    }

    /// Trigger the neural transient/residual generator with conditioning
    /// `[velocity, position, log2(tune), circuit_mix, rr_a, rr_b]`.
    pub fn strike(&mut self, cond: [f32; IN_DIM]) {
        if self.amount <= 1e-5 || self.spec.gain <= 1e-6 {
            return;
        }
        let out = self.forward(&cond);
        let vel_scale = cond[0].clamp(0.0, 1.2).powf(1.15) * self.spec.gain;
        let fs = self.sample_rate;
        for b in 0..BANDS {
            let amp = softplus(out[b]).min(4.0) * vel_scale;
            let t60_s = 0.003 + 0.240 * sigmoid(out[BANDS + b]);
            self.env[b] = (self.env[b] * 0.35 + amp).min(3.5);
            self.mul[b] = (-T60_LN / (t60_s * fs)).exp();
        }
        self.swell_amp = sigmoid(out[16]) * 0.65;
        self.swell_env = vel_scale;
        self.swell_age = 0.0;
        self.swell_mul = (-T60_LN / (0.028 * fs)).exp();

        let click_amp = softplus(out[17]).min(3.0) * vel_scale * 0.45;
        let click_hz = 250.0 + 7_250.0 * sigmoid(out[18]);
        self.click_env = click_amp;
        self.click_phase = 0.0;
        self.click_step = core::f32::consts::TAU * click_hz.min(0.42 * fs) / fs;
        self.click_mul = (-T60_LN / (0.0035 * fs)).exp();
        self.stereo_width = 0.10 + 0.75 * sigmoid(out[19]);
        self.wn_age_s = 0.0;
        self.wn_scale = vel_scale * self.spec.wn_gain * (0.85 + 0.35 * cond[1].clamp(0.0, 1.0));
        self.wn_active = self.wn_scale > 1e-5;
        self.awake = true;
    }

    #[inline]
    fn micro_envelope(&self, t_s: f32) -> f32 {
        if t_s >= MICRO_TIMES_S[6] {
            return 0.0;
        }
        let me = &self.spec.micro_env;
        for seg in 0..6 {
            let t0 = MICRO_TIMES_S[seg];
            let t1 = MICRO_TIMES_S[seg + 1];
            if t_s < t1 {
                let u = ((t_s - t0) / (t1 - t0)).clamp(0.0, 1.0);
                let v0 = me[seg];
                let v1 = if seg + 1 < 6 { me[seg + 1] } else { 0.0 };
                return v0 + u * (v1 - v0);
            }
        }
        0.0
    }

    #[inline]
    fn step_wavenet(&mut self, xl: f32, xr: f32) -> (f32, f32) {
        if !self.wn_active {
            return (0.0, 0.0);
        }
        let env_m = self.micro_envelope(self.wn_age_s);
        self.wn_age_s += 1.0 / self.sample_rate;
        if self.wn_age_s >= MICRO_TIMES_S[6] {
            self.wn_active = false;
            self.wn_x = [[0.0; 8]; 2];
            self.wn_h1 = [[0.0; 16]; 2];
            self.wn_h2 = [[0.0; WN_RING]; 2];
            return (0.0, 0.0);
        }

        let p = self.wn_pos;
        let d1 = &self.spec.wn_d1;
        let d3 = &self.spec.wn_d3;
        let d9 = &self.spec.wn_d9;
        let inputs = [xl, xr];
        let mut outs = [0.0f32; 2];

        for ch in 0..2 {
            let p8 = p & 7;
            self.wn_x[ch][p8] = inputs[ch];
            let u1 = inputs[ch]
                + d1[0] * self.wn_x[ch][p.wrapping_sub(1) & 7]
                + d1[1] * self.wn_x[ch][p.wrapping_sub(2) & 7]
                + d1[2] * self.wn_x[ch][p.wrapping_sub(3) & 7];
            // WaveNet gated residual activation
            let h1 = 0.65 * (1.35 * u1).tanh() + 0.35 * u1;

            let p16 = p & 15;
            self.wn_h1[ch][p16] = h1;
            let u2 = h1
                + d3[0] * self.wn_h1[ch][p.wrapping_sub(3) & 15]
                + d3[1] * self.wn_h1[ch][p.wrapping_sub(6) & 15]
                + d3[2] * self.wn_h1[ch][p.wrapping_sub(9) & 15];
            let h2 = 0.65 * (1.25 * u2).tanh() + 0.35 * u2;

            let p32 = p & (WN_RING - 1);
            self.wn_h2[ch][p32] = h2;
            let u3 = h2
                + d9[0] * self.wn_h2[ch][p.wrapping_sub(9) & (WN_RING - 1)]
                + d9[1] * self.wn_h2[ch][p.wrapping_sub(18) & (WN_RING - 1)]
                + d9[2] * self.wn_h2[ch][p.wrapping_sub(27) & (WN_RING - 1)];
            outs[ch] = u3 * env_m * self.wn_scale;
        }
        self.wn_pos = p.wrapping_add(1);
        (outs[0], outs[1])
    }

    pub fn awake(&self) -> bool {
        self.awake && self.amount > 1e-5
    }

    #[inline]
    pub fn tick(&mut self) -> (f32, f32) {
        if !self.awake || self.amount <= 1e-5 {
            return (0.0, 0.0);
        }
        let n0 = self.noise[0].next();
        let n1 = self.noise[1].next();
        let mid = 0.5 * (n0 + n1);
        let xl = mid + self.stereo_width * (n0 - mid);
        let xr = mid + self.stereo_width * (n1 - mid);

        self.swell_age = (self.swell_age + 1.0 / (0.006 * self.sample_rate)).min(4.0);
        let swell = 1.0 + self.swell_amp * self.swell_age * self.swell_env;
        self.swell_env *= self.swell_mul;

        let mut sum_l = 0.0f32;
        let mut sum_r = 0.0f32;
        let mut total_env = self.click_env;
        for b in 0..BANDS {
            let e = self.env[b];
            total_env += e;
            if e > 1e-7 {
                let g = if b >= 3 { e * swell } else { e };
                sum_l += g * self.filters_l[b].tick(xl).band;
                sum_r += g * self.filters_r[b].tick(xr).band;
                self.env[b] = e * self.mul[b];
            }
        }

        // Dipolar beater/stick transient click (zero net DC area: sin(φ)·e^{-t/τ}).
        let click = if self.click_env > 1e-7 {
            let c = self.click_env * self.click_phase.sin();
            self.click_phase += self.click_step;
            self.click_env *= self.click_mul;
            c
        } else {
            0.0
        };

        let (wn_l, wn_r) = self.step_wavenet(xl, xr);

        self.clock = (self.clock + 1) & 31;
        if self.clock == 0 && total_env < 1e-6 && !self.wn_active {
            self.reset();
            return (0.0, 0.0);
        }

        let g = self.amount;
        (g * (sum_l + click + wn_l), g * (sum_r + click + wn_r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zero_spec() -> LearnedSpec {
        LearnedSpec {
            w1: [[0.05; IN_DIM]; HID_DIM],
            b1: [0.0; HID_DIM],
            w2: [[0.08; HID_DIM]; OUT_DIM],
            b2: [-0.5; OUT_DIM],
            gain: 0.25,
            seed: 101,
            wn_d1: [0.25, -0.1, 0.05],
            wn_d3: [0.15, -0.2, 0.1],
            wn_d9: [0.1, 0.05, -0.1],
            wn_gain: 0.2,
            micro_env: [1.0, 0.6, 0.35, 0.2, 0.1, 0.04],
        }
    }

    #[test]
    fn neural_residual_synthesizes_deterministic_transient_and_sleeps() {
        let mut a = NeuralResidual::new(zero_spec());
        let mut b = NeuralResidual::new(zero_spec());
        a.prepare(48_000.0);
        b.prepare(48_000.0);
        let cond = [0.85, 0.2, 0.0, 0.3, 0.1, -0.2];
        a.strike(cond);
        b.strike(cond);
        let mut peak = 0.0f32;
        for _ in 0..2_400 {
            let ya = a.tick();
            let yb = b.tick();
            assert_eq!(ya, yb, "deterministic per seed");
            peak = peak.max(ya.0.abs());
        }
        assert!(peak > 0.01, "transient energy produced: {peak}");
        for _ in 0..36_000 {
            a.tick();
        }
        assert!(!a.awake());
    }
}
