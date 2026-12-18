//! A clamped circular membrane rings in modes `(m, n)` at frequencies
//! proportional to `j_mn`, the `n`-th zero of the Bessel function `J_m`
//! (Abramowitz & Stegun, table 9.5). Struck at radius `r` (a fraction of
//! the head's) and angle `θ` from the listener, mode `(m, n)` is driven
//! by its shape there: `J_m(j_mn r) cos mθ`. A centre hit drives only
//! the `m = 0` modes (the round, pitched "doom"); toward the edge the
//! `m ≥ 1` modes join (the ring and the overtones a drummer plays the
//! edge for).

/// The first sixteen membrane modes in rising order: `(m, j_mn)`.
pub const MEMBRANE: [(u32, f64); 16] = [
    (0, 2.4048255577),
    (1, 3.8317059702),
    (2, 5.1356223018),
    (0, 5.5200781103),
    (3, 6.3801618959),
    (1, 7.0155866698),
    (4, 7.5883424349),
    (2, 8.4172441404),
    (0, 8.6537279129),
    (5, 8.7714838159),
    (3, 9.7610231296),
    (6, 9.9361095242),
    (1, 10.1734681351),
    (4, 11.0647094885),
    (7, 11.0863700192),
    (2, 11.6198411721),
];

/// `J_m(x)` by its power series `Σ (−1)^k (x/2)^{2k+m} / (k! (k+m)!)`:
/// exact enough for `x ≤ 12` in f64 (the largest term is ~10⁴; 40 terms
/// leave a remainder far below f32 resolution). Allocation-free.
pub fn j(m: u32, x: f64) -> f64 {
    let h = 0.5 * x;
    // (x/2)^m / m!
    let mut term = 1.0;
    for i in 1..=m {
        term *= h / f64::from(i);
    }
    let mut sum = term;
    let h2 = h * h;
    for k in 1..40u32 {
        term *= -h2 / (f64::from(k) * f64::from(k + m));
        sum += term;
        if term.abs() < 1e-17 * sum.abs().max(1e-300) {
            break;
        }
    }
    sum
}

/// Mode `(m, j_mn)`'s drive when struck at radius `r` and angle `theta`.
pub fn shape(m: u32, zero: f64, r: f64, theta: f64) -> f64 {
    j(m, zero * r) * (f64::from(m) * theta).cos()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tabled_zeros_are_zeros() {
        for &(m, z) in &MEMBRANE {
            assert!(j(m, z).abs() < 1e-8, "J_{m}({z}) = {}", j(m, z));
        }
    }

    #[test]
    fn known_values() {
        assert!((j(0, 0.0) - 1.0).abs() < 1e-15);
        assert!((j(0, 1.0) - 0.7651976866).abs() < 1e-9);
        assert!((j(1, 1.0) - 0.4400505857).abs() < 1e-9);
        assert!((j(2, 5.0) - 0.0465651163).abs() < 1e-9);
    }

    #[test]
    fn a_centre_hit_drives_only_round_modes() {
        for &(m, z) in &MEMBRANE {
            let d = shape(m, z, 0.0, 0.3);
            if m == 0 {
                assert!((d - 1.0).abs() < 1e-12);
            } else {
                assert!(d.abs() < 1e-12);
            }
        }
    }
}
