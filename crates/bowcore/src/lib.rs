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

#[cfg(test)]
mod tests {
    use super::*;

    /// Aeolian's loop as it was before the move (stave-plugins f5e81fc),
    /// kept as the oracle `Loop` must match bit for bit on every target.
    struct Original {
        line: DelayLine,
        lp: f32,
        period: f32,
        damp: f32,
        gain: f32,
    }

    fn soft(x: f32) -> f32 {
        let x = x.clamp(-3.0, 3.0);
        x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
    }

    impl Original {
        fn tune(&mut self, sr: f32, t60: f32, harmonics: f32) {
            let f0 = sr / self.period;
            let fc = (f0 * harmonics).min(0.45 * sr);
            let a = (-core::f32::consts::TAU * fc / sr).exp();
            let w = core::f32::consts::TAU * f0 / sr;
            let loss = (1.0 - a) / (1.0 - 2.0 * a * w.cos() + a * a).sqrt();
            self.damp = a;
            self.gain = (10f32.powf(-3.0 * self.period / (t60 * sr)) / loss).min(0.9999);
        }

        fn tick(&mut self, x: f32, tune: f32) -> f32 {
            let (gain, damp) = (self.gain, self.damp);
            let d = (self.period * tune - damp / (1.0 - damp)).max(2.0);
            let y = self.line.read_cubic(d);
            self.lp = y + damp * (self.lp - y);
            self.line.write(soft(x + gain * self.lp));
            self.line.advance();
            self.lp
        }
    }

    #[test]
    fn loop_and_drift_match_aeolians_original_bit_for_bit() {
        let sr = 48_000.0;
        for (period, t60, harmonics) in [(1100.0, 0.3, 3.0), (183.4, 4.0, 12.0), (37.9, 12.0, 40.0)] {
            let mut moved = Loop::new();
            moved.prepare(2048);
            moved.period = period;
            moved.tune(sr, t60, harmonics);
            let mut line = DelayLine::new();
            line.allocate(2048);
            let mut original = Original { line, lp: 0.0, period, damp: 0.0, gain: 0.0 };
            original.tune(sr, t60, harmonics);
            assert_eq!(moved.gain().to_bits(), original.gain.to_bits());

            // Original drift state, as Aeolian held it in three arrays.
            let (mut d, mut d_to, mut d_phase) = (0.0f32, 0.0f32, 0.25f32);
            let mut drift = Drift::new(0.25);
            let (mut rng_a, mut rng_b) = (Xorshift32::new(0xAE01_1A11), Xorshift32::new(0xAE01_1A11));
            let mut noise = Xorshift32::new(7);
            for i in 0..48_000 {
                let step = 1.3 / sr;
                d_phase += step;
                if d_phase >= 1.0 {
                    d_phase -= 1.0;
                    d_to = rng_a.next_bipolar();
                }
                d += (d_to - d) * (4.0 * step);
                assert_eq!(drift.tick(1.3, sr, &mut rng_b).to_bits(), d.to_bits(), "drift at {i}");

                let tune = 1.0 + 0.006 * d;
                // Loud enough to reach the soft clip now and then.
                let x = if i < 4_800 { 2.0 * noise.next_bipolar() } else { 0.0 };
                assert_eq!(moved.tick(x, tune).to_bits(), original.tick(x, tune).to_bits(), "loop at {i}");
            }
        }
    }
}
