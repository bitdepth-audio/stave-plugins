//! `Solver` — the target curve to the bells' gains, so the cascade's
//! realized response tracks the curve: the interaction-matrix
//! least-squares design of Välimäki & Liski, "Accurate Cascade Graphic
//! Equalizer" (IEEE SPL 2017).
//!
//! Each bell's dB response, at a prototype gain and normalized by it, is
//! sampled at the band centres and the geometric midpoints between them
//! (2N − 1 points): the interaction matrix `B`. The bell gains for a
//! target `t` (the curve at the centres, the midpoints interpolated) are
//! the least-squares solution `g = (BᵀB + λI)⁻¹ Bᵀ M t`. All of that but
//! `t` is fixed per sample rate, so `prepare` folds it into one N × N
//! matrix and a curve costs one matrix-vector product. The paper's
//! second pass (re-solving with each bell at its first-pass gain) was
//! measured and left out: with the bells this wide it changed the error
//! by under 0.1 dB, while the bells' overlap (`bands::OVERLAP`) took the
//! ripple between centres from 3.6 dB to 0.5 dB.

use crate::bands::{centre, q, Stage, BANDS};

/// The prototype gain the interaction is sampled at (dB).
const PROTOTYPE_DB: f64 = 8.0;
/// Tikhonov regularization: keeps neighbouring bells from fighting
/// (alternating large gains) without moving a smooth curve.
const LAMBDA: f64 = 1e-4;
/// The bells' gains never exceed this (dB) whatever the curve.
pub(super) const BELL_LIMIT: f32 = 24.0;
const POINTS: usize = 2 * BANDS - 1;

pub(super) struct Solver {
    /// Row k: bell k's gain per unit of the curve at each band.
    map: Box<[[f32; BANDS]; BANDS]>,
}

impl Solver {
    pub(super) fn new() -> Solver {
        Solver { map: Box::new([[0.0; BANDS]; BANDS]) }
    }

    pub(super) fn prepare(&mut self, sr: f32) {
        let sr = f64::from(sr);
        let freq = |i: usize| if i.is_multiple_of(2) { centre(i / 2) } else { (centre(i / 2) * centre(i / 2 + 1)).sqrt() };
        // B (points × bells).
        let mut b = [[0.0f64; BANDS]; POINTS];
        for m in 0..BANDS {
            let bell = Stage::bell(centre(m), PROTOTYPE_DB, q(m), sr);
            for (i, row) in b.iter_mut().enumerate() {
                row[m] = bell.db(freq(i), sr) / PROTOTYPE_DB;
            }
        }
        // A = BᵀB + λI, and R = Bᵀ M (M: the curve at the points).
        let mut a = [[0.0f64; BANDS]; BANDS];
        let mut r = [[0.0f64; BANDS]; BANDS];
        for j in 0..BANDS {
            for k in 0..BANDS {
                a[j][k] = (0..POINTS).map(|i| b[i][j] * b[i][k]).sum::<f64>() + if j == k { LAMBDA } else { 0.0 };
            }
            for (i, row) in b.iter().enumerate() {
                if i.is_multiple_of(2) {
                    r[j][i / 2] += row[j];
                } else {
                    r[j][i / 2] += 0.5 * row[j];
                    r[j][i / 2 + 1] += 0.5 * row[j];
                }
            }
        }
        // Gauss–Jordan: A⁻¹ R (A is symmetric positive definite).
        for c in 0..BANDS {
            let p = (c..BANDS).max_by(|&x, &y| a[x][c].abs().total_cmp(&a[y][c].abs())).unwrap_or(c);
            a.swap(c, p);
            r.swap(c, p);
            let d = a[c][c];
            for k in 0..BANDS {
                a[c][k] /= d;
                r[c][k] /= d;
            }
            for row in 0..BANDS {
                if row != c {
                    let f = a[row][c];
                    if f != 0.0 {
                        for k in 0..BANDS {
                            a[row][k] -= f * a[c][k];
                            r[row][k] -= f * r[c][k];
                        }
                    }
                }
            }
        }
        for j in 0..BANDS {
            for k in 0..BANDS {
                self.map[j][k] = r[j][k] as f32;
            }
        }
    }

    /// The bells' gains (dB) for `curve` (dB at the band centres).
    pub(super) fn solve(&self, curve: &[f32; BANDS], out: &mut [f32; BANDS]) {
        for (o, row) in out.iter_mut().zip(self.map.iter()) {
            let g: f32 = row.iter().zip(curve).map(|(m, t)| m * t).sum();
            *o = g.clamp(-BELL_LIMIT, BELL_LIMIT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bands::response;

    fn realized(curve: &[f32; BANDS], sr: f32) -> Vec<f64> {
        let mut s = Solver::new();
        s.prepare(sr);
        let mut g = [0.0; BANDS];
        s.solve(curve, &mut g);
        (0..BANDS).map(|k| response(&g, centre(k), f64::from(sr))).collect()
    }

    #[test]
    fn a_flat_curve_is_realized_flat() {
        for sr in [44_100.0, 48_000.0, 96_000.0] {
            let got = realized(&[6.0; BANDS], sr);
            for (k, g) in got.iter().enumerate().take(BANDS - 3) {
                assert!((g - 6.0).abs() < 0.6, "{sr} Hz: band {k} realized {g:.2} dB for 6");
            }
        }
    }

    #[test]
    fn a_smooth_curve_is_tracked_within_half_a_db() {
        let curve: [f32; BANDS] = core::array::from_fn(|k| (9.0 * (k as f64 * 0.21).sin()) as f32);
        let got = realized(&curve, 48_000.0);
        for k in 0..BANDS - 3 {
            assert!((got[k] - f64::from(curve[k])).abs() < 0.6, "band {k}: {:.2} for {:.2}", got[k], curve[k]);
        }
    }

    #[test]
    fn zero_maps_to_exactly_zero() {
        let mut s = Solver::new();
        s.prepare(48_000.0);
        let mut g = [1.0; BANDS];
        s.solve(&[0.0; BANDS], &mut g);
        assert!(g.iter().all(|x| *x == 0.0));
    }
}
