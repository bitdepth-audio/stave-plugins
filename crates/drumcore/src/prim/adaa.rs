//! tanh with first-order antiderivative antialiasing (Parker, Zavalishin
//! & Le Bivic, DAFx 2016): `y = (F(x) − F(x₁)) / (x − x₁)` with
//! `F = ln cosh`, the exact antiderivative, so there is no table and no
//! interpolation error to amplify (the crackle Stave's LUT 2nd order
//! once had; first order with a closed form is the robust choice).
//! Near-equal samples fall back to `tanh` at the midpoint. Computed in
//! f64: `F` differences of nearby samples lose too much in f32.

#[derive(Copy, Clone, Debug, Default)]
pub struct Tanh1 {
    x1: f64,
    f1: f64,
}

/// `ln cosh x`, overflow-free: `|x| + ln(1 + e^{−2|x|}) − ln 2`.
fn ln_cosh(x: f64) -> f64 {
    let a = x.abs();
    a + (-2.0 * a).exp().ln_1p() - core::f64::consts::LN_2
}

impl Tanh1 {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let x = f64::from(x);
        let f = ln_cosh(x);
        let dx = x - self.x1;
        let y = if dx.abs() < 1e-5 { (0.5 * (x + self.x1)).tanh() } else { (f - self.f1) / dx };
        self.x1 = x;
        self.f1 = f;
        y as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_signals_follow_tanh() {
        let mut s = Tanh1::default();
        let mut worst = 0.0f32;
        for n in 0..4_800 {
            let x = 3.0 * (core::f32::consts::TAU * 50.0 * n as f32 / 48_000.0).sin();
            let y = s.tick(x);
            // ADAA delays by half a sample: compare against the midpoint.
            let xm = 3.0 * (core::f32::consts::TAU * 50.0 * (n as f32 - 0.5) / 48_000.0).sin();
            if n > 0 {
                worst = worst.max((y - xm.tanh()).abs());
            }
        }
        assert!(worst < 1e-3, "{worst}");
    }

    #[test]
    fn silence_stays_silent_and_finite() {
        let mut s = Tanh1::default();
        for _ in 0..100 {
            assert_eq!(s.tick(0.0), 0.0);
        }
        assert!(s.tick(1e6).is_finite());
    }
}
