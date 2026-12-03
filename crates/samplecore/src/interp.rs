//! The interpolator every voice reads samples through. Catmull-Rom
//! (cubic Hermite) until the measured choice lands
//! (docs/sampler/design.md §5).

/// The value between `x0` and `x1` at `t` in [0, 1), from the four
/// neighbours `xm, x0, x1, x2`.
#[inline]
pub fn cubic(xm: f32, x0: f32, x1: f32, x2: f32, t: f32) -> f32 {
    let c1 = 0.5 * (x1 - xm);
    let c2 = xm - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
    let c3 = 0.5 * (x2 - xm) + 1.5 * (x0 - x1);
    ((c3 * t + c2) * t + c1) * t + x0
}
