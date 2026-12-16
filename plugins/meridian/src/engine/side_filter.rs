//! `SideFilter` — MONO BELOW's high-pass on the side: three RBJ
//! high-pass biquads at the Butterworth Qs, a 6th-order Butterworth
//! (−3 dB at the cutoff, −36 dB an octave under it, 36 dB an octave), so
//! the lows go truly mono and the image above is kept.

/// The pole-pair Qs of a 6th-order Butterworth.
const QS: [f64; 3] = [0.517_638_090_205_041_5, core::f64::consts::FRAC_1_SQRT_2, 1.931_851_652_578_136_6];

#[derive(Copy, Clone, Default)]
struct Section {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Section {
    fn design(&mut self, w0: f64, q: f64) {
        let (c, al) = (w0.cos(), w0.sin() / (2.0 * q));
        let a0 = 1.0 + al;
        self.b0 = (1.0 + c) / 2.0 / a0;
        self.b1 = -(1.0 + c) / a0;
        self.b2 = self.b0;
        self.a1 = -2.0 * c / a0;
        self.a2 = (1.0 - al) / a0;
    }

    /// Transposed direct form II.
    #[inline]
    fn tick(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

pub(super) struct SideFilter {
    sections: [Section; 3],
    sample_rate: f64,
    hz: f64,
}

impl SideFilter {
    pub(super) fn new() -> Self {
        Self { sections: [Section::default(); 3], sample_rate: 48_000.0, hz: 0.0 }
    }

    pub(super) fn prepare(&mut self, sample_rate: f64) {
        self.sample_rate = sample_rate;
        self.hz = 0.0;
        self.tune(20.0);
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        for s in &mut self.sections {
            s.z1 = 0.0;
            s.z2 = 0.0;
        }
    }

    /// Move the cutoff (kept under 0.45 × the sample rate).
    pub(super) fn tune(&mut self, hz: f64) {
        let hz = hz.min(0.45 * self.sample_rate);
        if hz == self.hz {
            return;
        }
        self.hz = hz;
        let w0 = core::f64::consts::TAU * hz / self.sample_rate;
        for (s, q) in self.sections.iter_mut().zip(QS) {
            s.design(w0, q);
        }
    }

    #[inline]
    pub(super) fn tick(&mut self, x: f64) -> f64 {
        let [a, b, c] = &mut self.sections;
        c.tick(b.tick(a.tick(x)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gain_db(hz: f64, cutoff: f64) -> f64 {
        let fs = 48_000.0;
        let mut f = SideFilter::new();
        f.prepare(fs);
        f.tune(cutoff);
        let n = 48_000;
        let mut acc = 0.0;
        for i in 0..n {
            let y = f.tick((core::f64::consts::TAU * hz * i as f64 / fs).sin());
            if i >= n / 2 {
                acc += y * y;
            }
        }
        10.0 * (acc / (n / 2) as f64 / 0.5).log10()
    }

    #[test]
    fn three_db_down_at_the_cutoff_and_steep_under_it() {
        assert!((gain_db(200.0, 200.0) + 3.0).abs() < 0.2);
        assert!(gain_db(100.0, 200.0) < -34.0);
        assert!(gain_db(800.0, 200.0) > -0.05);
    }
}
