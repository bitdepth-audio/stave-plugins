//! A body's modes as Mathews–Smith phasors: mode `k` is `z ← p_k z + d_k x`
//! with `p_k = r_k e^{jω_k}`, heard as `Im z` (an impulse rings
//! `r^n sin nω`: it starts at zero, so a strike never clicks). Two
//! pickups weight the modes differently (two mics on one body: width
//! from physics, not a stereo effect). The bank is linear: a re-strike
//! adds to what is ringing, as on a real drum.
//!
//! Frequencies move as a whole (`set_glide`, a tension change) and
//! losses scale as a whole (`set_loss`, a hand or a closing hi-hat) at
//! control rate; both rebuild the poles. A mode at or above 0.45·fs is
//! never run: it would alias (a 16 kHz cymbal mode at 44.1 kHz rings,
//! one at 25 kHz is dropped rather than folded to 19 kHz).

/// `ln(1000)`: a T60 of `t` seconds is a pole radius `e^{−T60_LN/(t·fs)}`.
pub const T60_LN: f32 = 6.907_755;

/// One mode, in the units a designer thinks in.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Mode {
    pub hz: f32,
    /// Seconds to fall 60 dB.
    pub t60: f32,
    /// Pickup weights, left and right.
    pub left: f32,
    pub right: f32,
}

impl Mode {
    pub const SILENT: Mode = Mode { hz: 0.0, t60: 0.0, left: 0.0, right: 0.0 };
}

/// Up to `N` modes. Structure of arrays, so the tick loop vectorises.
#[derive(Clone, Debug)]
pub struct ModeBank<const N: usize> {
    modes: [Mode; N],
    count: usize,
    drive: [f32; N],
    re: [f32; N],
    im: [f32; N],
    cr: [f32; N],
    ci: [f32; N],
    left: [f32; N],
    right: [f32; N],
    sample_rate: f32,
    glide: f32,
    loss: f32,
    awake: bool,
}

impl<const N: usize> Default for ModeBank<N> {
    fn default() -> Self {
        Self {
            modes: [Mode::SILENT; N],
            count: 0,
            drive: [0.0; N],
            re: [0.0; N],
            im: [0.0; N],
            cr: [0.0; N],
            ci: [0.0; N],
            left: [0.0; N],
            right: [0.0; N],
            sample_rate: 48_000.0,
            glide: 1.0,
            loss: 1.0,
            awake: false,
        }
    }
}

impl<const N: usize> ModeBank<N> {
    pub fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.rebuild();
        self.reset();
    }

    pub fn reset(&mut self) {
        self.re = [0.0; N];
        self.im = [0.0; N];
        self.awake = false;
        if self.glide != 1.0 || self.loss != 1.0 {
            self.glide = 1.0;
            self.loss = 1.0;
            self.rebuild();
        }
    }

    /// Replace the modes (at most `N`; the rest are dropped). Keeps what
    /// is ringing: a retune mid-ring bends it, as a tension change would.
    pub fn set_modes(&mut self, modes: &[Mode]) {
        self.count = modes.len().min(N);
        self.modes[..self.count].copy_from_slice(&modes[..self.count]);
        for k in self.count..N {
            self.modes[k] = Mode::SILENT;
            self.re[k] = 0.0;
            self.im[k] = 0.0;
        }
        self.rebuild();
    }

    pub fn modes(&self) -> &[Mode] {
        &self.modes[..self.count]
    }

    /// Mode `k`'s pickup weights (a strike-dependent pickup, or a mic
    /// moved).
    pub fn set_pickup(&mut self, k: usize, left: f32, right: f32) {
        if k < self.count {
            self.modes[k].left = left;
            self.modes[k].right = right;
            let live = self.cr[k] != 0.0 || self.ci[k] != 0.0;
            self.left[k] = if live { left } else { 0.0 };
            self.right[k] = if live { right } else { 0.0 };
        }
    }

    /// How strongly the next input drives each mode (a strike's
    /// position on the body).
    pub fn set_drive(&mut self, drive: &[f32]) {
        for k in 0..self.count {
            self.drive[k] = drive.get(k).copied().unwrap_or(0.0);
        }
    }

    /// Every frequency times `ratio` (≥ 0): a tension change.
    pub fn set_glide(&mut self, ratio: f32) {
        if (ratio - self.glide).abs() > 1e-6 * self.glide.max(1e-3) {
            self.glide = ratio;
            self.rebuild();
        }
    }

    /// Every loss rate times `loss` (≥ 0): 1 rings as designed, 10
    /// decays ten times faster.
    pub fn set_loss(&mut self, loss: f32) {
        if (loss - self.loss).abs() > 1e-6 * self.loss.max(1e-3) {
            self.loss = loss;
            self.rebuild();
        }
    }

    pub fn loss(&self) -> f32 {
        self.loss
    }

    fn rebuild(&mut self) {
        let fs = self.sample_rate;
        let top = 0.45 * fs;
        for k in 0..N {
            let m = self.modes[k];
            let hz = m.hz * self.glide;
            if k >= self.count || hz <= 0.0 || hz >= top || m.t60 <= 0.0 {
                self.cr[k] = 0.0;
                self.ci[k] = 0.0;
                self.left[k] = 0.0;
                self.right[k] = 0.0;
                continue;
            }
            let r = (-T60_LN * self.loss / (m.t60 * fs)).exp();
            let (s, c) = (core::f32::consts::TAU * hz / fs).sin_cos();
            self.cr[k] = r * c;
            self.ci[k] = r * s;
            self.left[k] = m.left;
            self.right[k] = m.right;
        }
    }

    /// One sample in (the contact force), the two pickups out.
    #[inline]
    pub fn tick(&mut self, x: f32) -> (f32, f32) {
        if x != 0.0 {
            self.awake = true;
        }
        if !self.awake {
            return (0.0, 0.0);
        }
        let (mut l, mut r) = (0.0, 0.0);
        for k in 0..N {
            let (re, im) = (self.re[k], self.im[k]);
            let nre = re * self.cr[k] - im * self.ci[k] + self.drive[k] * x;
            let nim = re * self.ci[k] + im * self.cr[k];
            self.re[k] = nre;
            self.im[k] = nim;
            l += nim * self.left[k];
            r += nim * self.right[k];
        }
        (l, r)
    }

    /// The ringing energy, Σ|z|² (scaled by `weight` per mode when given).
    pub fn energy(&self) -> f32 {
        let mut e = 0.0;
        for k in 0..self.count {
            e += self.re[k] * self.re[k] + self.im[k] * self.im[k];
        }
        e
    }

    /// Mode `k`'s amplitude |z|.
    pub fn amplitude(&self, k: usize) -> f32 {
        if k < N {
            (self.re[k] * self.re[k] + self.im[k] * self.im[k]).sqrt()
        } else {
            0.0
        }
    }

    pub fn awake(&self) -> bool {
        self.awake
    }

    /// Fall asleep when the ring is below `floor` (energy): the state is
    /// zeroed, so no denormal ever forms. Call at control rate.
    pub fn settle(&mut self, floor: f32) {
        if self.awake && self.energy() < floor {
            self.reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bank(hz: f32, t60: f32) -> ModeBank<4> {
        let mut b = ModeBank::<4>::default();
        b.set_modes(&[Mode { hz, t60, left: 1.0, right: 1.0 }]);
        b.set_drive(&[1.0]);
        b.prepare(48_000.0);
        b
    }

    #[test]
    fn an_impulse_rings_at_its_frequency_and_decays_by_its_t60() {
        let mut b = bank(1_000.0, 0.5);
        let mut y = vec![b.tick(1.0).0];
        for _ in 0..48_000 {
            y.push(b.tick(0.0).0);
        }
        assert_eq!(y[0], 0.0, "sine phase: a strike starts at zero");
        // Zero crossings over the first 0.1 s: 2 per cycle.
        let crossings = y[..4_800].windows(2).filter(|w| w[0].signum() != w[1].signum()).count();
        assert!((195..=205).contains(&crossings), "{crossings}");
        let peak = |a: usize, b: usize| y[a..b].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let drop = 20.0 * (peak(24_000, 24_100) / peak(0, 100)).log10();
        assert!((drop - -60.0).abs() < 1.5, "60 dB down at T60: {drop}");
    }

    #[test]
    fn a_mode_past_the_alias_guard_is_never_run() {
        let mut b = bank(23_000.0, 1.0);
        b.prepare(44_100.0);
        let mut e = 0.0;
        b.tick(1.0);
        for _ in 0..100 {
            e += b.tick(0.0).0.abs();
        }
        assert_eq!(e, 0.0);
    }

    #[test]
    fn a_quiet_bank_falls_asleep_with_zeroed_state() {
        let mut b = bank(200.0, 0.05);
        b.tick(1.0);
        for _ in 0..48_000 {
            b.tick(0.0);
        }
        b.settle(1e-12);
        assert!(!b.awake());
        assert_eq!(b.energy(), 0.0);
    }

    #[test]
    fn glide_moves_the_pitch() {
        let mut b = bank(500.0, 10.0);
        b.set_glide(2.0);
        let mut y = vec![b.tick(1.0).0];
        for _ in 0..4_800 {
            y.push(b.tick(0.0).0);
        }
        let crossings = y.windows(2).filter(|w| w[0].signum() != w[1].signum()).count();
        assert!((195..=205).contains(&crossings), "1 kHz over 0.1 s (2 crossings/cycle): {crossings}");
    }
}
