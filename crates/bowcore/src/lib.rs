//! Shared, real-time-safe primitives for bowed string models.
//!
//! The delay storage is allocated in `prepare`; `Loop::tick` does no
//! allocation, locking, logging or I/O.

use stave::dsp::DelayLine;
use stave::dsp::Xorshift32;

/// Per-string random-walk drift, shared by bowed-string engines.
pub struct Drift {
    value: f32,
    target: f32,
    phase: f32,
}

impl Drift {
    pub fn new(phase: f32) -> Self {
        Self {
            value: 0.0,
            target: 0.0,
            phase,
        }
    }

    pub fn reset(&mut self) {
        self.value = 0.0;
        self.target = 0.0;
    }

    #[inline]
    pub fn tick(&mut self, hz: f32, sample_rate: f32, rng: &mut Xorshift32) -> f32 {
        let step = hz / sample_rate;
        self.phase += step;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
            self.target = rng.next_bipolar();
        }
        self.value += (self.target - self.value) * (4.0 * step);
        self.value
    }
}

/// A tuned, damped string loop. Its equations and operation order match
/// the original Aeolian implementation so moving the primitive preserves
/// its rendered samples exactly.
pub struct Loop {
    line: DelayLine,
    lp: f32,
    /// Period in samples at nominal tuning.
    pub period: f32,
    damp: f32,
    gain: f32,
}

impl Loop {
    pub fn new() -> Self {
        Self {
            line: DelayLine::new(),
            lp: 0.0,
            period: 100.0,
            damp: 0.0,
            gain: 0.0,
        }
    }

    /// Allocate delay storage outside the audio thread.
    pub fn prepare(&mut self, capacity: usize) {
        self.line.allocate(capacity);
        self.lp = 0.0;
    }

    pub fn reset(&mut self) {
        self.line.reset();
        self.lp = 0.0;
    }

    /// Set damping (`harmonics` × fundamental) and T60 loop gain,
    /// compensated for damping loss at the fundamental.
    pub fn tune(&mut self, sr: f32, t60: f32, harmonics: f32) {
        let f0 = sr / self.period;
        let fc = (f0 * harmonics).min(0.45 * sr);
        let a = (-core::f32::consts::TAU * fc / sr).exp();
        let w = core::f32::consts::TAU * f0 / sr;
        let loss = (1.0 - a) / (1.0 - 2.0 * a * w.cos() + a * a).sqrt();
        self.damp = a;
        self.gain = (10f32.powf(-3.0 * self.period / (t60 * sr)) / loss).min(0.9999);
    }

    /// The feedback coefficient after T60 and damping compensation.
    pub fn gain(&self) -> f32 {
        self.gain
    }

    #[inline]
    pub fn tick(&mut self, x: f32, tune: f32) -> f32 {
        let (gain, damp) = (self.gain, self.damp);
        let d = (self.period * tune - damp / (1.0 - damp)).max(2.0);
        let y = self.line.read_cubic(d);
        self.lp = y + damp * (self.lp - y);
        let driven = (x + gain * self.lp).clamp(-3.0, 3.0);
        let soft = driven * (27.0 + driven * driven) / (27.0 + 9.0 * driven * driven);
        self.line.write(soft);
        self.line.advance();
        self.lp
    }
}

impl Default for Loop {
    fn default() -> Self {
        Self::new()
    }
}
