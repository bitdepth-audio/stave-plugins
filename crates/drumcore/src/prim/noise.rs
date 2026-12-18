//! Seeded white noise: xorshift32, uniform in [−1, 1). A piece seeds its
//! noise once at construction, so the same performance renders the same.

#[derive(Copy, Clone, Debug)]
pub struct Noise {
    state: u32,
    seed: u32,
}

impl Noise {
    pub fn new(seed: u32) -> Self {
        let s = seed | 1;
        Self { state: s, seed: s }
    }

    pub fn reset(&mut self) {
        self.state = self.seed;
    }

    #[inline]
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> f32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        (x >> 8) as f32 * (2.0 / (1u32 << 24) as f32) - 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_noise_is_zero_mean_and_bounded() {
        let mut n = Noise::new(7);
        let (mut sum, mut sq) = (0.0f64, 0.0f64);
        for _ in 0..100_000 {
            let v = n.next();
            assert!((-1.0..1.0).contains(&v));
            sum += f64::from(v);
            sq += f64::from(v * v);
        }
        assert!((sum / 1e5).abs() < 0.01);
        assert!((sq / 1e5 - 1.0 / 3.0).abs() < 0.01);
    }
}
