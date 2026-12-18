//! Gray-box behavioral drum stage: a system-identified Wiener–Hammerstein
//! cascade (`H(z) -> f_ADAA(·) -> G(z)`) plus measured velocity-to-gain and
//! velocity-to-spectral-tilt laws fitted to the reference drum corpus.
//!
//! Why gray-box sits between white-box and black-box:
//! - White-box modal/circuit equations establish the physical eigenfrequencies
//!   and time constants,
//! - Gray-box captures the lumped head/shell/mic nonlinear compression curve,
//!   even-harmonic air asymmetry, transient presence peak `H(z)`, body/air
//!   radiation shelf `G(z)`, and velocity dynamic/brightness curves with 10
//!   interpretable parameters identified directly from real drum measurements.

use crate::prim::{Svf, Tanh1};

pub const SHELL_FIR_TAPS: usize = 24;
const FIR_RING: usize = 32; // power-of-two >= SHELL_FIR_TAPS

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct GraySpec {
    /// Pre-nonlinearity transient presence peak frequency, Hz, Q, and boost.
    pub pre_hz: f32,
    pub pre_q: f32,
    pub pre_boost: f32,
    /// Calibrated saturation drive (`1.0` = gentle head compression, `>2` = driven).
    pub drive: f32,
    /// Even-harmonic air/head asymmetry (`x + asym * x * |x|`, bounded).
    pub asymmetry: f32,
    /// Post-nonlinearity low-body crossover, Hz, and gain weight.
    pub body_hz: f32,
    pub body_gain: f32,
    /// Post-nonlinearity high-air shelf crossover, Hz, and gain weight.
    pub air_hz: f32,
    pub air_gain: f32,
    /// Measured velocity amplitude exponent (`gain = vel^vel_gamma`).
    pub vel_gamma: f32,
    /// Measured velocity spectral tilt (`0..=1` brightens harder hits).
    pub vel_brightness: f32,
    /// MLE-identified 24-tap minimum-phase shell & close-mic radiation FIR.
    pub shell_fir: [f32; SHELL_FIR_TAPS],
}

#[derive(Clone, Debug)]
pub struct GrayStage {
    spec: GraySpec,
    pre: [Svf; 2],
    sat: [Tanh1; 2],
    body: [Svf; 2],
    air: [Svf; 2],
    dc_x: [f32; 2],
    dc_y: [f32; 2],
    fir_buf: [[f32; FIR_RING]; 2],
    fir_pos: [usize; 2],
    vel_tilt: f32,
    drive_scale: f32,
    sample_rate: f32,
}

impl GrayStage {
    pub fn new(spec: GraySpec) -> Self {
        let mut g = Self {
            spec,
            pre: [Svf::default(); 2],
            sat: [Tanh1::default(); 2],
            body: [Svf::default(); 2],
            air: [Svf::default(); 2],
            dc_x: [0.0; 2],
            dc_y: [0.0; 2],
            fir_buf: [[0.0; FIR_RING]; 2],
            fir_pos: [0; 2],
            vel_tilt: 1.0,
            drive_scale: 1.0,
            sample_rate: 48_000.0,
        };
        g.rebuild();
        g
    }

    pub fn spec(&self) -> &GraySpec {
        &self.spec
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.rebuild();
        self.reset();
    }

    fn rebuild(&mut self) {
        let fs = self.sample_rate.max(8_000.0);
        for p in &mut self.pre {
            p.set(self.spec.pre_hz.clamp(40.0, 0.44 * fs), self.spec.pre_q.max(0.3), fs);
        }
        for b in &mut self.body {
            b.set(self.spec.body_hz.clamp(35.0, 0.40 * fs), 0.707, fs);
        }
        for a in &mut self.air {
            a.set(self.spec.air_hz.clamp(600.0, 0.45 * fs), 0.707, fs);
        }
    }

    pub fn reset(&mut self) {
        for p in &mut self.pre {
            p.reset();
        }
        for s in &mut self.sat {
            s.reset();
        }
        for b in &mut self.body {
            b.reset();
        }
        for a in &mut self.air {
            a.reset();
        }
        self.dc_x = [0.0; 2];
        self.dc_y = [0.0; 2];
        self.fir_buf = [[0.0; FIR_RING]; 2];
        self.fir_pos = [0; 2];
        self.vel_tilt = 1.0;
    }

    /// Update the hit-dependent velocity brightness and user punch/drive trim.
    pub fn on_strike(&mut self, velocity: f32) {
        let v = velocity.clamp(0.02, 1.0);
        // Soft hits darken smoothly; full-velocity hits open to full air gain.
        self.vel_tilt = (1.0 - self.spec.vel_brightness) + self.spec.vel_brightness * v.powf(0.8);
    }

    pub fn set_punch(&mut self, punch: f32) {
        self.drive_scale = punch.clamp(0.0, 2.5);
    }

    /// Measured velocity-to-amplitude curve (`vel^vel_gamma`).
    #[inline]
    pub fn velocity_gain(&self, velocity: f32) -> f32 {
        velocity.clamp(0.0, 1.0).powf(self.spec.vel_gamma)
    }

    pub fn settle(&mut self) {
        for c in 0..2 {
            self.pre[c].settle();
            self.body[c].settle();
            self.air[c].settle();
            if self.dc_y[c].abs() < 1e-14 {
                self.dc_x[c] = 0.0;
                self.dc_y[c] = 0.0;
            }
            let ring_peak = self.fir_buf[c].iter().fold(0.0f32, |m, &v| m.max(v.abs()));
            if ring_peak < 1e-13 {
                self.fir_buf[c] = [0.0; FIR_RING];
            }
        }
    }

    #[inline]
    fn tick_chan(&mut self, ch: usize, x: f32) -> f32 {
        if self.drive_scale <= 1e-4 {
            return x;
        }
        // 1. H(z): linear pre-emphasis peaking filter.
        let pre_band = self.pre[ch].tick(x).band;
        let u = x + self.spec.pre_boost * self.drive_scale.min(1.5) * pre_band;

        // 2. f(·): asymmetric smooth saturation via exact-antiderivative ADAA + DC block.
        let drv = (self.spec.drive * (0.4 + 0.6 * self.drive_scale)).max(0.25);
        let u_clamp = u.clamp(-4.0, 4.0);
        let warped = drv * (u_clamp + self.spec.asymmetry * u_clamp * u_clamp.abs() * 0.25);
        let norm = drv.tanh().max(0.2);
        let s = self.sat[ch].tick(warped) / norm;
        // 5 Hz DC blocker removes any asymmetric DC offset cleanly.
        let dc_r = 1.0 - (31.4 / self.sample_rate.max(8_000.0));
        let y_nl = s - self.dc_x[ch] + dc_r * self.dc_y[ch];
        self.dc_x[ch] = s;
        self.dc_y[ch] = y_nl;

        // 3. G(z): post-nonlinearity body + velocity-coupled air radiation shelf.
        let low = self.body[ch].tick(y_nl).low;
        let high = self.air[ch].tick(y_nl).high;
        let y_g = y_nl + (self.spec.body_gain - 1.0) * low + (self.spec.air_gain * self.vel_tilt - 1.0) * high;

        // 4. R(z): 24-tap minimum-phase shell & close-mic radiation FIR.
        let pos = self.fir_pos[ch];
        self.fir_buf[ch][pos] = y_g;
        let mut acc = 0.0f32;
        let ring = &self.fir_buf[ch];
        let taps = &self.spec.shell_fir;
        for i in 0..SHELL_FIR_TAPS {
            acc += taps[i] * ring[pos.wrapping_sub(i) & (FIR_RING - 1)];
        }
        self.fir_pos[ch] = (pos + 1) & (FIR_RING - 1);
        acc
    }

    #[inline]
    pub fn tick(&mut self, l: f32, r: f32) -> (f32, f32) {
        (self.tick_chan(0, l), self.tick_chan(1, r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harder_hits_open_spectral_brightness_and_stay_finite() {
        let spec = GraySpec {
            pre_hz: 2_200.0,
            pre_q: 1.1,
            pre_boost: 0.45,
            drive: 1.35,
            asymmetry: 0.2,
            body_hz: 160.0,
            body_gain: 1.2,
            air_hz: 4_500.0,
            air_gain: 1.35,
            vel_gamma: 1.35,
            vel_brightness: 0.65,
            shell_fir: {
                let mut h = [0.0; SHELL_FIR_TAPS];
                h[0] = 1.0;
                h
            },
        };
        let hf_rms = |vel: f32| {
            let mut g = GrayStage::new(spec);
            g.prepare(48_000.0);
            g.on_strike(vel);
            let mut sq = 0.0f32;
            for n in 0..2_400 {
                let x = 0.3 * (core::f32::consts::TAU * 7_000.0 * n as f32 / 48_000.0).sin();
                let (y, _) = g.tick(x, x);
                assert!(y.is_finite());
                sq += y * y;
            }
            (sq / 2_400.0).sqrt()
        };
        assert!(hf_rms(1.0) > 1.2 * hf_rms(0.1), "harder velocity opens top end");
    }
}
