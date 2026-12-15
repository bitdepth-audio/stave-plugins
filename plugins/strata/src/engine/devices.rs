//! The two kinds of nonlinearity a fuzz is made of, as transfers with
//! exact slopes (what [`AdaaTable`] tabulates).
//!
//! **Transistor stage** — a common-emitter stage seen from its operating
//! point: linear (slope 1) in the middle, saturating toward the
//! collector-emitter floor on one side (`a`, the saturation rail) and
//! toward cutoff on the other (`c`). The knee family is
//! `g_k(z) = z / (1 + z^k)^(1/k)`: `k ≈ 2` is germanium's soft, leaky
//! knee, `k ≈ 6` a hard silicon one. Unequal rails make the stage
//! asymmetric before any bias is applied; pushing the operating point
//! past `−c` (a starved supply, a charged coupling cap) lands it on the
//! flat cutoff tail, where small signals produce almost nothing — the
//! gate and sputter of a dying fuzz, from the curve itself.
//!
//! **Diode pair** — a series resistor into anti-parallel junctions,
//! solved exactly: `x = v + i(v)` with
//! `i(v) = A₊(e^{v/m₊} − 1) − A₋(e^{−v/m₋} − 1)` and `A = e^{−Vk/m}`,
//! so one unit of current (one volt across the resistor) flows at the
//! knee voltage `Vk`; `m` is the junction's `n·V_T` (softness). Unequal
//! junctions (LED one way, silicon the other) clip asymmetrically.

use super::table::AdaaTable;

/// A transistor stage's shape.
#[derive(Clone, Copy, Debug)]
pub struct Transistor {
    /// Saturation rail (positive side), normalized.
    pub a: f64,
    /// Cutoff rail (negative side), normalized.
    pub c: f64,
    /// Knee hardness.
    pub k: f64,
}

/// `g_k` and its slope, for `z ≥ 0`.
#[inline]
fn knee(z: f64, k: f64) -> (f64, f64) {
    let zk = z.powf(k);
    let base = 1.0 + zk;
    let y = z * base.powf(-1.0 / k);
    let dy = base.powf(-1.0 / k - 1.0);
    (y, dy)
}

impl Transistor {
    pub fn eval(&self, u: f64) -> (f64, f64) {
        if u >= 0.0 {
            let (y, d) = knee(u / self.a, self.k);
            (self.a * y, d)
        } else {
            let (y, d) = knee(-u / self.c, self.k);
            (-self.c * y, d)
        }
    }

    /// The stage tabulated for ADAA. Past ±12 rails the curve is flat to
    /// well under 1e-6 of a rail (k ≥ 1.6), and the table's line tails
    /// carry on from there.
    pub fn table(&self) -> AdaaTable {
        AdaaTable::build(-12.0, 12.0, 1537, 0.0, |u| self.eval(u))
    }
}

/// One junction direction of a clipper.
#[derive(Clone, Copy, Debug)]
pub struct Junction {
    /// Knee voltage (V).
    pub vk: f64,
    /// Softness, n·V_T (V).
    pub m: f64,
}

pub const SILICON: Junction = Junction { vk: 0.62, m: 0.045 };
/// A red LED: a high knee, and soft for its height (n ≈ 2 plus bulk
/// resistance).
pub const LED: Junction = Junction { vk: 1.72, m: 0.085 };

/// An anti-parallel pair: `pos` conducts on positive swings.
#[derive(Clone, Copy, Debug)]
pub struct Diodes {
    pub pos: Junction,
    pub neg: Junction,
}

impl Diodes {
    pub const fn pair(j: Junction) -> Self {
        Diodes { pos: j, neg: j }
    }

    /// `i(v)` and `i'(v)`.
    #[inline]
    fn current(&self, v: f64) -> (f64, f64) {
        let (p, n) = (self.pos, self.neg);
        // Exponents are clamped: past +60 the clipper is pinned anyway and
        // the solve only needs a finite, monotone continuation.
        let ep = ((v - p.vk) / p.m).min(60.0).exp();
        let en = ((-v - n.vk) / n.m).min(60.0).exp();
        let ap = (-p.vk / p.m).exp();
        let an = (-n.vk / n.m).exp();
        (ep - ap - (en - an), ep / p.m + en / n.m)
    }

    /// Solve `x = v + i(v)` for `v`, Newton from a warm start. Returns
    /// `(v, dv/dx)`.
    pub fn solve(&self, x: f64, warm: f64) -> (f64, f64) {
        let mut v = warm;
        for _ in 0..80 {
            let (i, di) = self.current(v);
            let r = v + i - x;
            let step = r / (1.0 + di);
            // Damp: never step more than a few softness units at once.
            let lim = 4.0 * self.pos.m.min(self.neg.m) + 0.25 * (x - v).abs();
            v -= step.clamp(-lim, lim);
            if step.abs() < 1e-14 * (1.0 + v.abs()) {
                break;
            }
        }
        let (_, di) = self.current(v);
        (v, 1.0 / (1.0 + di))
    }

    /// The clipper tabulated for ADAA, over ±`span` volts of input.
    pub fn table(&self, span: f64) -> AdaaTable {
        // Solve outward from 0 in both directions so each node starts
        // from its neighbour.
        let n = 3073;
        let h = 2.0 * span / (n - 1) as f64;
        let mut vals = vec![(0.0, 1.0); n];
        let mid = (n - 1) / 2;
        let mut warm = 0.0;
        for k in mid..n {
            let x = -span + k as f64 * h;
            vals[k] = self.solve(x, warm);
            warm = vals[k].0;
        }
        warm = 0.0;
        for k in (0..mid).rev() {
            let x = -span + k as f64 * h;
            vals[k] = self.solve(x, warm);
            warm = vals[k].0;
        }
        let mut it = vals.into_iter();
        AdaaTable::build(-span, span, n, 0.0, move |_| it.next().unwrap_or((0.0, 0.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transistor_is_unity_at_rest_and_bounded() {
        let t = Transistor { a: 1.0, c: 0.7, k: 3.0 };
        let (y, d) = t.eval(0.0);
        assert!(y.abs() < 1e-15 && (d - 1.0).abs() < 1e-12);
        assert!(t.eval(100.0).0 <= 1.0 && t.eval(-100.0).0 >= -0.7);
        // Slopes match a finite difference on both sides.
        for u in [-2.0, -0.5, 0.3, 1.7] {
            let e = 1e-6;
            let fd = (t.eval(u + e).0 - t.eval(u - e).0) / (2.0 * e);
            assert!((fd - t.eval(u).1).abs() < 1e-6);
        }
    }

    #[test]
    fn diode_solve_satisfies_its_equation() {
        let d = Diodes { pos: LED, neg: SILICON };
        let mut warm = 0.0;
        for i in 0..400 {
            let x = -12.0 + 24.0 * i as f64 / 399.0;
            let (v, _) = d.solve(x, warm);
            warm = v;
            let (cur, _) = d.current(v);
            assert!((v + cur - x).abs() < 1e-9, "x {x}: v {v}");
        }
        // LED side clips higher than the silicon side.
        assert!(d.solve(10.0, 0.0).0 > 1.6 && d.solve(-10.0, 0.0).0 > -0.85);
    }

    #[test]
    fn diode_table_is_small_signal_linear() {
        let t = Diodes::pair(SILICON).table(20.0);
        assert!((t.f(0.05) - 0.05).abs() < 1e-3);
        assert!(t.f(10.0) > 0.6 && t.f(10.0) < 1.0);
    }
}
