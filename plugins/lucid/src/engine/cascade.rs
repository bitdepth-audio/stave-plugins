//! `Cascade` — the forty bells in series on both channels, sharing one
//! set of gains (stereo-linked), with zero latency.
//!
//! Each control tick the bells' gains glide one step toward their
//! targets (the SPEED time constant, in dB), each bell's coefficients
//! are computed for the glided gain, and the per-sample coefficients are
//! interpolated linearly to them across the tick (Contour's band
//! engine): a moving curve never steps. With every gain at exactly
//! 0 dB the cascade steps aside and the input passes bit for bit.

use crate::bands::{centre, q, BANDS};

/// The control tick, in samples.
pub(super) const CONTROL: usize = 32;
/// Gains closer to 0 dB than this, with a 0 dB target, snap to it.
const SNAP_DB: f32 = 1e-4;

/// One bell's per-sample coefficients (Simper's a1..a3 and the
/// band-pass mix; the input mix is 1 and the low-pass mix 0 for a bell).
#[derive(Copy, Clone, Debug, Default, PartialEq)]
struct Coefs {
    a1: f32,
    a2: f32,
    a3: f32,
    m1: f32,
}

impl Coefs {
    fn bell(g: f32, q: f32, db: f32) -> Coefs {
        let a = (db * (core::f32::consts::LN_10 / 40.0)).exp();
        let k = 1.0 / (q * a);
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        // At 0 dB, a = 1 exactly and the band-pass mix is exactly 0.
        let m1 = if db == 0.0 { 0.0 } else { k * (a * a - 1.0) };
        Coefs { a1, a2, a3: g * a2, m1 }
    }

    fn step_to(&self, to: &Coefs, n: f32) -> Coefs {
        Coefs { a1: (to.a1 - self.a1) / n, a2: (to.a2 - self.a2) / n, a3: (to.a3 - self.a3) / n, m1: (to.m1 - self.m1) / n }
    }

    #[inline]
    fn advance(&mut self, by: &Coefs) {
        self.a1 += by.a1;
        self.a2 += by.a2;
        self.a3 += by.a3;
        self.m1 += by.m1;
    }
}

/// A TPT SVF's two integrator states.
#[derive(Copy, Clone, Debug, Default)]
struct Svf {
    ic1: f32,
    ic2: f32,
}

impl Svf {
    #[inline]
    fn bell(&mut self, c: &Coefs, v0: f32) -> f32 {
        let v3 = v0 - self.ic2;
        let v1 = c.a1 * self.ic1 + c.a2 * v3;
        let v2 = self.ic2 + c.a2 * self.ic1 + c.a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        v0 + c.m1 * v1
    }
}

pub(super) struct Cascade {
    /// Each bell's warped centre and Q.
    g: [f32; BANDS],
    q: [f32; BANDS],
    /// The bells' gains now and where they glide to (dB).
    gain: [f32; BANDS],
    target: [f32; BANDS],
    cur: [Coefs; BANDS],
    step: [Coefs; BANDS],
    state: [[Svf; 2]; BANDS],
    /// Every gain is exactly 0 dB: the cascade passes the input.
    flat: bool,
}

impl Cascade {
    pub(super) fn new() -> Cascade {
        Cascade {
            g: [0.0; BANDS],
            q: core::array::from_fn(|k| q(k) as f32),
            gain: [0.0; BANDS],
            target: [0.0; BANDS],
            cur: [Coefs::default(); BANDS],
            step: [Coefs::default(); BANDS],
            state: [[Svf::default(); 2]; BANDS],
            flat: true,
        }
    }

    pub(super) fn prepare(&mut self, sr: f32) {
        let sr = f64::from(sr);
        self.g = core::array::from_fn(|k| (core::f64::consts::PI * centre(k).min(0.49 * sr) / sr).tan() as f32);
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        self.gain = [0.0; BANDS];
        self.target = [0.0; BANDS];
        self.state = [[Svf::default(); 2]; BANDS];
        self.step = [Coefs::default(); BANDS];
        self.cur = core::array::from_fn(|k| Coefs::bell(self.g[k], self.q[k], 0.0));
        self.flat = true;
    }

    /// Where the bells glide to (dB).
    pub(super) fn aim(&mut self, target: &[f32; BANDS]) {
        self.target = *target;
    }

    /// The bells' gains now (dB).
    pub(super) fn gains(&self) -> &[f32; BANDS] {
        &self.gain
    }

    /// Once a control tick: glide by `glide` (the one-pole coefficient
    /// per tick) and aim the coefficients.
    pub(super) fn control(&mut self, glide: f32) {
        let mut flat = true;
        for k in 0..BANDS {
            let t = self.target[k];
            let mut g = self.gain[k] + (t - self.gain[k]) * glide;
            if t == 0.0 && g.abs() < SNAP_DB {
                g = 0.0;
            }
            self.gain[k] = g;
            flat &= g == 0.0;
        }
        if flat {
            if !self.flat {
                self.reset();
            }
            return;
        }
        if self.flat {
            // Leaving flat: the bells start from rest at 0 dB.
            self.state = [[Svf::default(); 2]; BANDS];
            self.cur = core::array::from_fn(|k| Coefs::bell(self.g[k], self.q[k], 0.0));
        }
        self.flat = false;
        let n = CONTROL as f32;
        for k in 0..BANDS {
            let to = Coefs::bell(self.g[k], self.q[k], self.gain[k]);
            self.step[k] = self.cur[k].step_to(&to, n);
        }
    }

    /// One frame through the bells.
    #[inline]
    pub(super) fn tick(&mut self, mut l: f32, mut r: f32) -> (f32, f32) {
        if self.flat {
            return (l, r);
        }
        for k in 0..BANDS {
            let c = &mut self.cur[k];
            c.advance(&self.step[k]);
            let [sl, sr] = &mut self.state[k];
            l = sl.bell(c, l);
            r = sr.bell(c, r);
        }
        (l, r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coefficients_match_the_shared_bell() {
        let sr = 48_000.0;
        let k = 17;
        let s = crate::bands::Stage::bell(centre(k), -5.0, q(k), sr);
        let g = (core::f64::consts::PI * centre(k) / sr).tan() as f32;
        let c = Coefs::bell(g, q(k) as f32, -5.0);
        assert!((f64::from(c.m1) - s.m1).abs() < 1e-5);
        assert!((f64::from(c.a1) - 1.0 / (1.0 + s.g * (s.g + s.k))).abs() < 1e-6);
    }
}
