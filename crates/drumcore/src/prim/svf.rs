//! The topology-preserving-transform state-variable filter (Zavalishin,
//! *The Art of VA Filter Design*, ch. 4): low, band and high pass from
//! one state pair, stable under any coefficient change.

#[derive(Copy, Clone, Debug, Default)]
pub struct Svf {
    g: f32,
    k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    s1: f32,
    s2: f32,
}

/// The three outputs of one tick.
#[derive(Copy, Clone, Debug, Default)]
pub struct Taps {
    pub low: f32,
    pub band: f32,
    pub high: f32,
}

impl Svf {
    /// Cutoff `hz` (clamped below Nyquist), resonance `q`.
    pub fn set(&mut self, hz: f32, q: f32, sample_rate: f32) {
        let f = hz.clamp(10.0, 0.49 * sample_rate);
        self.g = (core::f32::consts::PI * f / sample_rate).tan();
        self.k = 1.0 / q.max(0.05);
        self.a1 = 1.0 / (1.0 + self.g * (self.g + self.k));
        self.a2 = self.g * self.a1;
        self.a3 = self.g * self.a2;
    }

    pub fn reset(&mut self) {
        self.s1 = 0.0;
        self.s2 = 0.0;
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> Taps {
        let v3 = x - self.s2;
        let v1 = self.a1 * self.s1 + self.a2 * v3;
        let v2 = self.s2 + self.a2 * self.s1 + self.a3 * v3;
        self.s1 = 2.0 * v1 - self.s1;
        self.s2 = 2.0 * v2 - self.s2;
        Taps { low: v2, band: v1, high: x - self.k * v1 - v2 }
    }

    /// Zero tiny states (call at control rate on a quiet filter).
    pub fn settle(&mut self) {
        if self.s1.abs() < 1e-15 {
            self.s1 = 0.0;
        }
        if self.s2.abs() < 1e-15 {
            self.s2 = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gain(hz: f32, probe: f32, pick: fn(Taps) -> f32) -> f32 {
        let mut f = Svf::default();
        f.set(hz, 0.707, 48_000.0);
        let mut peak = 0.0f32;
        for n in 0..48_000 {
            let x = (core::f32::consts::TAU * probe * n as f32 / 48_000.0).sin();
            let y = pick(f.tick(x));
            if n > 24_000 {
                peak = peak.max(y.abs());
            }
        }
        peak
    }

    #[test]
    fn low_band_high_pass_where_they_should() {
        assert!(gain(1_000.0, 100.0, |t| t.low) > 0.95);
        assert!(gain(1_000.0, 10_000.0, |t| t.low) < 0.02);
        assert!(gain(1_000.0, 10_000.0, |t| t.high) > 0.95);
        assert!(gain(1_000.0, 100.0, |t| t.high) < 0.02);
        assert!(gain(1_000.0, 1_000.0, |t| t.band) > 0.69);
    }
}
