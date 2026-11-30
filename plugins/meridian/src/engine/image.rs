//! `Settings` and `Coeffs` — the stereo image as numbers. A setting of
//! the face becomes fourteen coefficients the per-sample loop glides
//! between, so every move (even a law or a swap) is a crossfade:
//!
//! ```text
//!   l r ─ pre (swap, polarity) ─ a c ─ M/S: S high-passed (bm), × sg
//!       ─ pan matrix m ─ far channel delayed ─ × out ─ mono check
//! ```
//!
//! The face reads the same function for its gain matrix.

/// What the face asks for, in plain units.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Settings {
    /// −1..1.
    pub pan: f64,
    /// 0..2.
    pub width: f64,
    /// 0 = 0 dB, 1 = −3 dB, 2 = −4.5 dB, 3 = −6 dB.
    pub law: u32,
    /// false = STEREO PAN, true = BALANCE.
    pub balance: bool,
    /// ms.
    pub time_pan: f64,
    /// The side's high-pass is in.
    pub mono_bass: bool,
    pub swap: bool,
    pub flip_l: bool,
    pub flip_r: bool,
    /// Output gain (linear).
    pub out: f64,
    pub mono_check: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            pan: 0.0,
            width: 1.0,
            law: 1,
            balance: false,
            time_pan: 0.0,
            mono_bass: false,
            swap: false,
            flip_l: false,
            flip_r: false,
            out: 1.0,
            mono_check: false,
        }
    }
}

/// The coefficients, by slot.
pub const PRE: usize = 0; // 4: a = l·pre0 + r·pre1, c = l·pre2 + r·pre3
pub const BASS: usize = 4; // the side's high-pass mix
pub const SIDE: usize = 5; // the side's gain
pub const MATRIX: usize = 6; // 4: L = a·m0 + c·m1, R = a·m2 + c·m3
pub const DELAY_L: usize = 10; // samples
pub const DELAY_R: usize = 11;
pub const OUT: usize = 12;
pub const MONO: usize = 13;
pub const N: usize = 14;

pub type Coeffs = [f64; N];

/// The coefficients that leave the signal untouched.
pub const IDENTITY: Coeffs = [1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0];

/// The (left, right) gains of a point source at `p` (−1..1) under `law`.
/// Hard to a side is exactly (1, 0) or (0, 1) on every law.
pub fn pan_gains(p: f64, law: u32) -> (f64, f64) {
    if p <= -1.0 {
        return (1.0, 0.0);
    }
    if p >= 1.0 {
        return (0.0, 1.0);
    }
    let th = (p + 1.0) * core::f64::consts::FRAC_PI_4;
    let (c, s) = (th.cos(), th.sin());
    let (ll, lr) = ((1.0 - p) / 2.0, (1.0 + p) / 2.0);
    match law {
        0 => ((c * core::f64::consts::SQRT_2).min(1.0), (s * core::f64::consts::SQRT_2).min(1.0)),
        2 => ((c * ll).sqrt(), (s * lr).sqrt()),
        3 => (ll, lr),
        _ => (c, s),
    }
}

/// The coefficients for `s` at `sample_rate`.
pub fn target(s: &Settings, sample_rate: f64) -> Coeffs {
    let (pl, pr) = (if s.flip_l { -1.0 } else { 1.0 }, if s.flip_r { -1.0 } else { 1.0 });
    let pre = if s.swap { [0.0, pr, pl, 0.0] } else { [pl, 0.0, 0.0, pr] };
    let (side, m) = if s.balance {
        let gl = if s.pan > 0.0 { pan_gains(2.0 * s.pan - 1.0, s.law).0 } else { 1.0 };
        let gr = if s.pan < 0.0 { pan_gains(-2.0 * s.pan - 1.0, s.law).0 } else { 1.0 };
        (s.width, [gl, 0.0, 0.0, gr])
    } else {
        let w = s.width.min(1.0);
        let a = pan_gains((s.pan - w).clamp(-1.0, 1.0), s.law);
        let b = pan_gains((s.pan + w).clamp(-1.0, 1.0), s.law);
        (s.width.max(1.0), [a.0, b.0, a.1, b.1])
    };
    let d = s.pan.abs() * s.time_pan * sample_rate / 1000.0;
    [
        pre[0],
        pre[1],
        pre[2],
        pre[3],
        if s.mono_bass { 1.0 } else { 0.0 },
        side,
        m[0],
        m[1],
        m[2],
        m[3],
        if s.pan > 0.0 { d } else { 0.0 },
        if s.pan < 0.0 { d } else { 0.0 },
        s.out,
        if s.mono_check { 1.0 } else { 0.0 },
    ]
}

/// The broadband gain from each input to each output, `[[L→L, R→L],
/// [L→R, R→R]]` (the side's high-pass and the delays left out).
pub fn gain_matrix(c: &Coeffs) -> [[f64; 2]; 2] {
    let sg = c[SIDE];
    let pre = [[c[PRE], c[PRE + 1]], [c[PRE + 2], c[PRE + 3]]];
    let w = [[(1.0 + sg) / 2.0, (1.0 - sg) / 2.0], [(1.0 - sg) / 2.0, (1.0 + sg) / 2.0]];
    let m = [[c[MATRIX], c[MATRIX + 1]], [c[MATRIX + 2], c[MATRIX + 3]]];
    let mul = |a: [[f64; 2]; 2], b: [[f64; 2]; 2]| {
        [
            [a[0][0] * b[0][0] + a[0][1] * b[1][0], a[0][0] * b[0][1] + a[0][1] * b[1][1]],
            [a[1][0] * b[0][0] + a[1][1] * b[1][0], a[1][0] * b[0][1] + a[1][1] * b[1][1]],
        ]
    };
    let t = mul(m, mul(w, pre));
    let mono = c[MONO];
    let mix = |x: f64, y: f64| x + ((x + y) / 2.0 - x) * mono;
    let g = c[OUT];
    [
        [mix(t[0][0], t[1][0]) * g, mix(t[0][1], t[1][1]) * g],
        [mix(t[1][0], t[0][0]) * g, mix(t[1][1], t[0][1]) * g],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_the_identity() {
        assert_eq!(target(&Settings::default(), 48_000.0), IDENTITY);
    }

    #[test]
    fn hard_sides_are_unity_on_every_law() {
        for law in 0..4 {
            assert_eq!(pan_gains(-1.0, law), (1.0, 0.0));
            assert_eq!(pan_gains(1.0, law), (0.0, 1.0));
        }
    }

    #[test]
    fn the_matrix_of_the_identity_is_the_identity() {
        assert_eq!(gain_matrix(&IDENTITY), [[1.0, 0.0], [0.0, 1.0]]);
    }

    #[test]
    fn hard_left_balance_shuts_the_right() {
        let c = target(&Settings { pan: -1.0, balance: true, ..Settings::default() }, 48_000.0);
        assert_eq!((c[MATRIX], c[MATRIX + 3]), (1.0, 0.0));
    }
}
