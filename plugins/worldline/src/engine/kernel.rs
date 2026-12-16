//! `Kernel` — the band-limited read. A grain reads the history between
//! samples and, above rate 1, faster than it was written; a short
//! polynomial does the first badly (the top octave dulls) and the second
//! not at all (everything over Nyquist ÷ rate folds back down as
//! inharmonic grit). This is the textbook answer (Smith's band-limited
//! interpolation): a Kaiser-windowed sinc, its cutoff at the band the
//! read can carry, `PASS × Nyquist ÷ max(1, rate)`. Faster reads stretch
//! the kernel in time, so it costs more taps the higher the pitch.
//!
//! ```text
//!   rate ≤ 1:  cutoff PASS·Nyquist, ±ZEROS/PASS taps    (a fractional delay)
//!   rate r>1:  cutoff PASS·Nyquist/r, ±r·ZEROS/PASS taps (an anti-alias read)
//! ```
//!
//! Weights come from one table of the half kernel, interpolated, and the
//! read divides by their sum, so DC passes exactly at any phase.

/// Zero crossings of the sinc on each side, at rate ≤ 1.
const ZEROS: usize = 12;
/// Table entries per zero crossing.
const RES: usize = 256;
/// The kernel's cutoff as a fraction of the band the read can carry: its
/// transition then ends at Nyquist and nothing over it folds back.
const PASS: f32 = 0.86;
/// Kaiser shape: about 60 dB of stopband.
const BETA: f64 = 6.0;
/// The closest to NOW a read at rate ≤ 1 may sit: the kernel needs
/// `ZEROS / PASS` newer samples (checked below).
pub(super) const LATENCY: f64 = 16.0;

/// The zeroth-order modified Bessel function (power series).
fn bessel_i0(x: f64) -> f64 {
    let (mut sum, mut term, q) = (1.0, 1.0, x * x / 4.0);
    for k in 1..32 {
        term *= q / (k * k) as f64;
        sum += term;
        if term < sum * 1e-12 {
            break;
        }
    }
    sum
}

pub(super) struct Kernel {
    /// The half kernel, sinc × Kaiser, at `u = 0..=ZEROS` in RES steps.
    table: Vec<f32>,
    /// Source samples per unit of the table (`PASS / max(1, rate)`).
    scale: f32,
    /// How far either side the kernel reaches, in source samples.
    reach: f32,
}

impl Kernel {
    pub(super) fn new() -> Self {
        let norm = bessel_i0(BETA);
        let table = (0..=ZEROS * RES + 1)
            .map(|i| {
                let u = i as f64 / RES as f64;
                let x = core::f64::consts::PI * u;
                let sinc = if i == 0 { 1.0 } else { x.sin() / x };
                let r = (u / ZEROS as f64).min(1.0);
                (sinc * bessel_i0(BETA * (1.0 - r * r).sqrt()) / norm) as f32
            })
            .collect();
        let mut k = Self { table, scale: 1.0, reach: 1.0 };
        k.set_rate(1.0);
        k
    }

    /// Fit the kernel to this frame's read rate.
    #[inline]
    pub(super) fn set_rate(&mut self, rate: f32) {
        self.scale = PASS / rate.abs().max(1.0);
        self.reach = ZEROS as f32 / self.scale;
    }

    /// Source samples either side of the read the kernel spans.
    #[inline]
    pub(super) fn reach(&self) -> f32 {
        self.reach
    }

    /// The weight of a sample `t` source samples from the read point.
    #[inline]
    pub(super) fn weight(&self, t: f32) -> f32 {
        let u = t.abs() * self.scale * RES as f32;
        let i = u as usize;
        if i >= ZEROS * RES {
            return 0.0;
        }
        let f = u - i as f32;
        self.table[i] + f * (self.table[i + 1] - self.table[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latency_covers_the_kernel() {
        assert!(f64::from(Kernel::new().reach()) < LATENCY - 1.0);
    }

    #[test]
    fn the_kernel_is_one_at_its_centre_and_zero_past_its_reach() {
        let k = Kernel::new();
        assert!((k.weight(0.0) - 1.0).abs() < 1e-6);
        assert_eq!(k.weight(k.reach() + 0.01), 0.0);
    }
}
