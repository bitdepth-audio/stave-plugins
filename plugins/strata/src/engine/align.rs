//! Delay lines that keep the plugin's latency constant and the dry
//! path phase-aligned with the wet one.
//!
//! The wet path's delay depends on the QUALITY settings (the resampler
//! filters plus half a sample per ADAA order per nonlinearity, at the
//! inner rate) and is fractional. The host is told one constant latency
//! (the slowest setting's, rounded up); the wet is padded by whole
//! samples up to it, and the dry is delayed by the wet's exact total
//! through a windowed-sinc fractional delay, so MIX blends two signals
//! that line up to a small fraction of a sample at every setting.

/// Taps of the fractional-delay sinc (its own centre delay is `TAPS/2`).
pub const TAPS: usize = 32;
const LEN: usize = 1024;

pub struct Delay {
    buf: [f32; LEN],
    w: usize,
    /// Whole-sample part read directly (wet padding), or the sinc's base.
    int: usize,
    kernel: [f32; TAPS],
    frac: bool,
}

impl Default for Delay {
    fn default() -> Self {
        Delay { buf: [0.0; LEN], w: 0, int: 0, kernel: [0.0; TAPS], frac: false }
    }
}

/// Kaiser window, β = 8 (≈ −80 dB sidelobes).
fn kaiser(n: f64, len: f64) -> f64 {
    fn i0(x: f64) -> f64 {
        let mut s = 1.0;
        let mut t = 1.0;
        for k in 1..40 {
            t *= (x / (2.0 * k as f64)).powi(2);
            s += t;
        }
        s
    }
    let r = 2.0 * n / len - 1.0;
    if r.abs() > 1.0 {
        return 0.0;
    }
    let beta = 8.0;
    i0(beta * (1.0 - r * r).sqrt()) / i0(beta)
}

impl Delay {
    /// A whole-sample delay.
    pub fn set_samples(&mut self, n: usize) {
        self.int = n.min(LEN - 1);
        self.frac = false;
    }

    /// A delay of `d` samples (fractional). Needs `d ≥ TAPS/2`; shorter
    /// delays round to whole samples.
    pub fn set_exact(&mut self, d: f64) {
        let half = (TAPS / 2) as f64;
        if d < half {
            self.set_samples(d.round().max(0.0) as usize);
            return;
        }
        let base = (d - half).floor();
        let mu = d - base; // in [half, half + 1)
        self.int = base as usize;
        let mut sum = 0.0;
        let mut k = [0.0f64; TAPS];
        for (i, slot) in k.iter_mut().enumerate() {
            let t = i as f64 - mu;
            let sinc = if t.abs() < 1e-12 { 1.0 } else { (core::f64::consts::PI * t).sin() / (core::f64::consts::PI * t) };
            *slot = sinc * kaiser(i as f64 - mu + half, 2.0 * half);
            sum += *slot;
        }
        for (dst, src) in self.kernel.iter_mut().zip(k.iter()) {
            *dst = (*src / sum) as f32;
        }
        self.frac = true;
    }

    pub fn reset(&mut self) {
        self.buf = [0.0; LEN];
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        self.buf[self.w] = x;
        let y = if self.frac {
            let mut acc = 0.0f32;
            for (i, &h) in self.kernel.iter().enumerate() {
                acc += h * self.buf[(self.w + LEN * 2 - self.int - i) % LEN];
            }
            acc
        } else {
            self.buf[(self.w + LEN - self.int) % LEN]
        };
        self.w = (self.w + 1) % LEN;
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_delay_is_exact() {
        let mut d = Delay::default();
        d.set_samples(7);
        let out: Vec<f32> = (0..20).map(|i| d.tick(if i == 0 { 1.0 } else { 0.0 })).collect();
        assert_eq!(out[7], 1.0);
        assert_eq!(out.iter().filter(|v| **v != 0.0).count(), 1);
    }

    #[test]
    fn fractional_delay_has_the_asked_group_delay() {
        for want in [16.0, 20.25, 37.5, 81.9] {
            let mut d = Delay::default();
            d.set_exact(want);
            // Centroid of the impulse response = group delay at DC.
            let h: Vec<f64> = (0..200).map(|i| f64::from(d.tick(if i == 0 { 1.0 } else { 0.0 }))).collect();
            let s: f64 = h.iter().sum();
            let c: f64 = h.iter().enumerate().map(|(i, v)| i as f64 * v).sum::<f64>() / s;
            assert!((s - 1.0).abs() < 1e-5 && (c - want).abs() < 2e-3, "{want}: sum {s} centroid {c}");
        }
    }
}
