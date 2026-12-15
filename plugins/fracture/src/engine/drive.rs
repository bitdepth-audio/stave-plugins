//! The wavefolder. A tanh bounds the signal, then a sine folds it: at
//! low DRIVE the sine's first quarter is a warm saturation, and as DRIVE
//! rises the sine is pushed past its peak and the loud parts fold back
//! on themselves (at most one and a half folds: the tanh bounds the
//! sine's argument, so the harmonics stay finite). The folded signal is
//! blended in from the clean one, so DRIVE 0 is exactly the input and
//! the knob is continuous from there. Its small-signal gain is
//! compensated by its square root, so turning DRIVE up thickens and
//! compresses without leaping in level.

use core::f32::consts::FRAC_PI_2;

/// DRIVE's span of input gain into the tanh.
const GAIN: f32 = 4.0;
/// DRIVE's span of how far past its peak the sine is pushed.
const FOLD: f32 = 2.0;

#[inline]
pub fn fold(x: f32, drive: f32) -> f32 {
    if drive <= 0.0 {
        return x;
    }
    let g = 1.0 + GAIN * drive;
    let reach = FRAC_PI_2 * (1.0 + FOLD * drive);
    let folded = (reach * (g * x).tanh()).sin() / (reach * g).sqrt();
    x + drive.sqrt() * (folded - x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_drive_is_the_input() {
        for x in [-1.5f32, -0.3, 0.0, 0.7, 2.0] {
            assert_eq!(fold(x, 0.0), x);
        }
    }

    #[test]
    fn the_fold_is_bounded() {
        for i in -400..=400 {
            let x = i as f32 * 0.01;
            for d in [0.1, 0.5, 1.0] {
                assert!(fold(x, d).abs() <= x.abs().max(1.0) + 1e-6, "fold({x}, {d})");
            }
        }
    }
}
