//! `AdaaTable` — a tabulated transfer whose antiderivatives are the
//! EXACT integrals of its own interpolant.
//!
//! Why not the framework's `Curve`: `Curve` interpolates `f` with
//! Catmull-Rom but integrates the samples with the trapezoid rule, so
//! `g1` is not the antiderivative of the `f` it evaluates. First-order
//! ADAA divides that mismatch by Δx once; second order divides it twice
//! and the mismatch becomes an audible noise floor (the triode crackle,
//! stave memory 2026). Here `f` is a cubic Hermite through exact values
//! AND exact slopes of the source, and `F1`, `F2` are its piecewise
//! polynomial integrals, accumulated node to node. The difference
//! quotients are then mathematically consistent at every order; the only
//! error left is floating-point cancellation, which `adaa.rs` bounds.
//!
//! Past the domain `f` continues as the line through its end value with
//! its end slope, and `F1`/`F2` as that line's integrals, so any input
//! (a fuzz drives its stages hundreds of rails deep) stays exact.

/// Hermite segments over `[x_min, x_max]`, each `c0 + c1·t + c2·t² + c3·t³`
/// with `t ∈ [0, 1)` across one step `h`.
pub struct AdaaTable {
    x_min: f64,
    x_max: f64,
    h: f64,
    inv_h: f64,
    /// Per segment: c0..c3, then F1 and F2 at its left node.
    seg: Box<[[f64; 6]]>,
    /// End values, slopes and antiderivatives for the linear tails.
    left: Tail,
    right: Tail,
}

#[derive(Clone, Copy, Default)]
struct Tail {
    f: f64,
    d: f64,
    g1: f64,
    g2: f64,
}

/// `∫₀^τ p(t) dt` for `p = c0 + c1 t + c2 t² + c3 t³`.
#[inline(always)]
fn p1(c: &[f64; 6], t: f64) -> f64 {
    t * (c[0] + t * (c[1] * 0.5 + t * (c[2] * (1.0 / 3.0) + t * c[3] * 0.25)))
}

/// `∫₀^τ ∫₀^s p(t) dt ds`.
#[inline(always)]
fn p2(c: &[f64; 6], t: f64) -> f64 {
    t * t * (c[0] * 0.5 + t * (c[1] * (1.0 / 6.0) + t * (c[2] * (1.0 / 12.0) + t * c[3] * 0.05)))
}

impl AdaaTable {
    /// Tabulate `source(x) -> (f(x), f'(x))` at `n` nodes over the domain.
    /// Both antiderivatives are referenced to 0 at `ref_x` (where the
    /// signal rests), which keeps their magnitudes, and so the
    /// cancellation in every quotient, small. Construction-time only:
    /// it allocates.
    pub fn build(x_min: f64, x_max: f64, n: usize, ref_x: f64, mut source: impl FnMut(f64) -> (f64, f64)) -> Self {
        assert!(n >= 4 && x_max > x_min);
        let h = (x_max - x_min) / (n - 1) as f64;
        let nodes: Vec<(f64, f64)> = (0..n).map(|k| source(x_min + k as f64 * h)).collect();
        let mut seg = vec![[0.0f64; 6]; n - 1].into_boxed_slice();
        for k in 0..n - 1 {
            let (f0, d0) = nodes[k];
            let (f1, d1) = nodes[k + 1];
            let (m0, m1) = (d0 * h, d1 * h);
            seg[k][0] = f0;
            seg[k][1] = m0;
            seg[k][2] = -3.0 * f0 - 2.0 * m0 + 3.0 * f1 - m1;
            seg[k][3] = 2.0 * f0 + m0 - 2.0 * f1 + m1;
        }
        let mut t = AdaaTable {
            x_min,
            x_max,
            h,
            inv_h: 1.0 / h,
            seg,
            left: Tail { f: nodes[0].0, d: nodes[0].1, ..Tail::default() },
            right: Tail { f: nodes[n - 1].0, d: nodes[n - 1].1, ..Tail::default() },
        };
        // F1 node to node, then shift so F1(ref) = 0; F2 is integrated
        // from the SHIFTED F1 (so it stays its antiderivative), then shifted.
        t.integrate_g1(0.0);
        let s1 = t.f1(ref_x);
        t.integrate_g1(-s1);
        t.integrate_g2(0.0);
        let s2 = t.f2(ref_x);
        t.integrate_g2(-s2);
        t
    }

    fn integrate_g1(&mut self, start: f64) {
        let h = self.h;
        let mut g = start;
        for c in self.seg.iter_mut() {
            c[4] = g;
            g += h * p1(c, 1.0);
        }
        self.left.g1 = start;
        self.right.g1 = g;
    }

    fn integrate_g2(&mut self, start: f64) {
        let h = self.h;
        let mut g = start;
        for c in self.seg.iter_mut() {
            c[5] = g;
            g += c[4] * h + h * h * p2(c, 1.0);
        }
        self.left.g2 = start;
        self.right.g2 = g;
    }

    /// Segment index and position, or which tail.
    #[inline(always)]
    fn locate(&self, x: f64) -> Loc {
        if x <= self.x_min {
            return Loc::Left(x - self.x_min);
        }
        if x >= self.x_max {
            return Loc::Right(x - self.x_max);
        }
        let u = (x - self.x_min) * self.inv_h;
        let k = (u as usize).min(self.seg.len() - 1);
        Loc::In(k, u - k as f64)
    }

    /// The transfer.
    #[inline]
    pub fn f(&self, x: f64) -> f64 {
        match self.locate(x) {
            Loc::In(k, t) => {
                let c = &self.seg[k];
                c[0] + t * (c[1] + t * (c[2] + t * c[3]))
            }
            Loc::Left(u) => self.left.f + self.left.d * u,
            Loc::Right(u) => self.right.f + self.right.d * u,
        }
    }

    /// The transfer's slope (of the interpolant).
    #[inline]
    pub fn slope(&self, x: f64) -> f64 {
        match self.locate(x) {
            Loc::In(k, t) => {
                let c = &self.seg[k];
                (c[1] + t * (2.0 * c[2] + t * 3.0 * c[3])) * self.inv_h
            }
            Loc::Left(_) => self.left.d,
            Loc::Right(_) => self.right.d,
        }
    }

    /// First antiderivative (exact for the interpolant).
    #[inline]
    pub fn f1(&self, x: f64) -> f64 {
        match self.locate(x) {
            Loc::In(k, t) => {
                let c = &self.seg[k];
                c[4] + self.h * p1(c, t)
            }
            Loc::Left(u) => tail_g1(&self.left, u),
            Loc::Right(u) => tail_g1(&self.right, u),
        }
    }

    /// Second antiderivative (exact for the interpolant).
    #[inline]
    pub fn f2(&self, x: f64) -> f64 {
        match self.locate(x) {
            Loc::In(k, t) => {
                let c = &self.seg[k];
                c[5] + c[4] * self.h * t + self.h * self.h * p2(c, t)
            }
            Loc::Left(u) => tail_g2(&self.left, u),
            Loc::Right(u) => tail_g2(&self.right, u),
        }
    }
}

enum Loc {
    In(usize, f64),
    Left(f64),
    Right(f64),
}

#[inline(always)]
fn tail_g1(e: &Tail, u: f64) -> f64 {
    e.g1 + u * (e.f + 0.5 * e.d * u)
}

#[inline(always)]
fn tail_g2(e: &Tail, u: f64) -> f64 {
    e.g2 + u * (e.g1 + u * (0.5 * e.f + e.d * u * (1.0 / 6.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tanh_table() -> AdaaTable {
        AdaaTable::build(-6.0, 6.0, 512, 0.0, |x| {
            let t = x.tanh();
            (t, 1.0 - t * t)
        })
    }

    #[test]
    fn antiderivatives_are_consistent_with_the_interpolant() {
        let t = tanh_table();
        // Numerically differentiate F1 and F2 everywhere, tails included.
        let e = 1e-5;
        for i in 0..4000 {
            let x = -9.0 + 18.0 * i as f64 / 3999.0;
            let df1 = (t.f1(x + e) - t.f1(x - e)) / (2.0 * e);
            let df2 = (t.f2(x + e) - t.f2(x - e)) / (2.0 * e);
            assert!((df1 - t.f(x)).abs() < 1e-7, "F1' != f at {x}: {df1} vs {}", t.f(x));
            assert!((df2 - t.f1(x)).abs() < 1e-7, "F2' != F1 at {x}");
        }
    }

    #[test]
    fn interpolant_tracks_the_source() {
        let t = tanh_table();
        for i in 0..1000 {
            let x = -6.0 + 12.0 * i as f64 / 999.0;
            assert!((t.f(x) - x.tanh()).abs() < 1e-7);
            // F1 of tanh is ln cosh.
            assert!((t.f1(x) - x.cosh().ln()).abs() < 1e-7);
        }
    }

    #[test]
    fn references_to_zero_at_rest() {
        let t = AdaaTable::build(-4.0, 4.0, 256, 0.7, |x| (x.sin(), x.cos()));
        assert!(t.f1(0.7).abs() < 1e-12 && t.f2(0.7).abs() < 1e-12);
    }
}
