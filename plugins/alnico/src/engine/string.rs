//! One string as a digital waveguide, in two polarisations.
//!
//! # Model
//! The extended Karplus–Strong string of Jaffe & Smith (1983), in the
//! single-delay-loop form of Karjalainen, Välimäki & Tolonen (1998):
//! the loop carries `u(t)`, the displacement wave passing the bridge,
//! once round per period. The losses of the whole string are lumped
//! into one one-pole lowpass `g(1 − p)/(1 − p z⁻¹)` fitted to the T60 of
//! the fundamental and of a high reference frequency; its stiffness
//! into a cascade of first-order allpasses (Van Duyne & Smith 1994)
//! whose coefficient is fitted to Fletcher's `f_k = k f₀ √(1 + B k²)`
//! (`stave::dsp::physical::string::Dispersion::fit`); the period's
//! remainder is a Lagrange-interpolated line, so the pitch can bend,
//! slide and vibrate sample by sample.
//!
//! **The pluck** is an initial condition, not an input: the triangle a
//! plectrum leaves at `β` of the length from the bridge, odd-extended
//! round the loop (d'Alembert: `u` is `−y₀` then `+y₀` reversed),
//! rounded by the contact's width (a zero-phase lowpass along the
//! shape), and added to the loop's next period. Its spectrum is the
//! plucked string's `sin(π k β)/k²`. A new pick on a ringing string
//! first stops most of what was there (the plectrum catches it).
//!
//! **The pickup** senses displacement where it sits: by d'Alembert,
//! `y(γ) ∝ u(t) − u(t − γ P)`, a comb with nulls on the partials that
//! have a node over the coil. A humbucker reads two such points.
//!
//! **Two polarisations**: the vertical one (towards the pole piece)
//! loses more to the bridge and decays faster than the horizontal, and
//! the two sit a fraction of a cent apart; the pickup sees mostly the
//! vertical. Together they give the two-stage decay and the slow
//! beating of a real string.

use stave::dsp::physical::string::Dispersion;

/// Ring length (power of two): a period of the lowest note (A0 on a
/// five-string tuned down) at 192 kHz, with room for the pickup taps.
pub const RING: usize = 8192;
const MASK: usize = RING - 1;

/// Allpass sections in the stiffness filter.
pub const SECTIONS: usize = 4;

/// The loss filter's phase lag (radians) at `w`.
fn loss_lag(p: f64, w: f64) -> f64 {
    (p * w.sin()).atan2(1.0 - p * w.cos())
}

/// A first-order allpass `(a + z⁻¹)/(1 + a z⁻¹)`'s phase lag at `w`.
fn allpass_lag(a: f64, w: f64) -> f64 {
    let (s, c) = w.sin_cos();
    -((-s).atan2(a + c) - (-a * s).atan2(1.0 + a * c))
}

/// How a string rings: the T60 (seconds) of its fundamental and of a
/// high reference frequency `f_hi` (Hz).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Damping {
    pub t_lo: f64,
    pub t_hi: f64,
    pub f_hi: f64,
}

impl Damping {
    fn scaled(self, k: f64) -> Self {
        Self {
            t_lo: self.t_lo * k,
            t_hi: self.t_hi * k,
            ..self
        }
    }
}

/// The one-pole loss filter that makes the fundamental `f0` decay in
/// `d.t_lo` and `d.f_hi` in `d.t_hi` seconds (T60), at a loop running
/// `f0` times a second: `(gain, pole)`.
pub fn fit_loss(f0: f64, fs: f64, d: Damping) -> (f64, f64) {
    let (t_lo, t_hi) = (d.t_lo, d.t_hi.min(d.t_lo * 0.98));
    let w0 = core::f64::consts::TAU * f0 / fs;
    let fh = d.f_hi.max(2.0 * f0).min(0.4 * fs);
    let wh = core::f64::consts::TAU * fh / fs;
    let m0 = 10f64.powf(-3.0 / (t_lo * f0));
    let mh = 10f64.powf(-3.0 / (t_hi * f0));
    let r2 = (mh / m0).powi(2);
    let c = (w0.cos() - r2 * wh.cos()) / (1.0 - r2);
    let p = if c > 1.0 {
        (c - (c * c - 1.0).sqrt()).clamp(0.0, 0.999)
    } else {
        0.0
    };
    let g = m0 * (1.0 - 2.0 * p * w0.cos() + p * p).sqrt() / (1.0 - p);
    (g.min(0.999_999), p)
}

/// The stiffness allpass coefficient for a string at `f0` with
/// inharmonicity `b` (fitted on its first twelve partials).
pub fn fit_dispersion(f0: f64, fs: f64, b: f64) -> f32 {
    if b <= 0.0 {
        return 0.0;
    }
    let w0 = core::f64::consts::TAU * f0 / fs;
    // The fit treats the loss as phase-neutral (its lag is a fraction
    // of a sample at the partials that matter).
    let d = Dispersion::fit(w0, b, SECTIONS, 12, 4.0, |_| 0.0, |_| 0.0);
    d.coefficient as f32
}

/// A delay ring with Lagrange and linear reads.
struct Ring {
    buf: Vec<f32>,
    w: usize,
}

impl Ring {
    fn new() -> Self {
        Self {
            buf: vec![0.0; RING],
            w: 0,
        }
    }
    #[inline]
    fn push(&mut self, x: f32) {
        self.buf[self.w] = x;
        self.w = (self.w + 1) & MASK;
    }
    /// The sample written `d` pushes ago (`d ≥ 1`).
    #[inline]
    fn at(&self, d: usize) -> f32 {
        self.buf[(self.w.wrapping_sub(d)) & MASK]
    }
    /// Third-order Lagrange read `d` samples back (`d ≥ 2`).
    #[inline]
    fn lagrange(&self, d: f32) -> f32 {
        let i = d as usize;
        let f = d - i as f32;
        // Points at delays i−1, i, i+1, i+2; evaluate at i+f.
        let (xm1, x0, x1, x2) = (self.at(i - 1), self.at(i), self.at(i + 1), self.at(i + 2));
        let fm1 = f + 1.0;
        let f1 = f - 1.0;
        let f2 = f - 2.0;
        -xm1 * f * f1 * f2 / 6.0 + x0 * fm1 * f1 * f2 / 2.0 - x1 * fm1 * f * f2 / 2.0
            + x2 * fm1 * f * f1 / 6.0
    }
    /// Linear read `d` samples back (`d ≥ 1`).
    #[inline]
    fn linear(&self, d: f32) -> f32 {
        let i = d as usize;
        let f = d - i as f32;
        let a = self.at(i);
        a + f * (self.at(i + 1) - a)
    }
    fn clear(&mut self) {
        self.buf.fill(0.0);
    }
}

/// One polarisation's loop.
struct Loop {
    ring: Ring,
    /// Loss filter: `y = b0 x + p y₁`.
    b0: f32,
    p: f32,
    z: f32,
    /// Stiffness allpass coefficient and states.
    a: f32,
    ap: [f32; SECTIONS],
    /// The loop's filter phase delay at the fundamental (samples): the
    /// line is the period less this.
    filter_delay: f32,
    /// This polarisation's pitch relative to the note (its detune).
    ratio: f32,
    /// Period (samples) the line was last set for.
    period: f32,
    stop_from: f32,
    stop_to: f32,
    stop_left: u32,
    stop_len: u32,
    pending_shape: Vec<f32>,
    pending_len: usize,
}

impl Loop {
    fn new() -> Self {
        Self {
            ring: Ring::new(),
            b0: 0.0,
            p: 0.0,
            z: 0.0,
            a: 0.0,
            ap: [0.0; SECTIONS],
            filter_delay: 0.0,
            ratio: 1.0,
            period: 100.0,
            stop_from: 1.0,
            stop_to: 1.0,
            stop_left: 0,
            stop_len: 0,
            pending_shape: vec![0.0; RING],
            pending_len: 0,
        }
    }

    fn clear(&mut self) {
        self.ring.clear();
        self.z = 0.0;
        self.ap = [0.0; SECTIONS];
        self.stop_from = 1.0;
        self.stop_to = 1.0;
        self.stop_left = 0;
        self.stop_len = 0;
        self.pending_shape.fill(0.0);
        self.pending_len = 0;
    }

    /// Set the loss filter for `t_lo`/`t_hi` at `f0`, and re-derive the
    /// filters' phase delay at the fundamental.
    fn set_loss(&mut self, f0: f64, fs: f64, d: Damping) {
        let (g, p) = fit_loss(f0, fs, d);
        self.b0 = (g * (1.0 - p)) as f32;
        self.p = p as f32;
        self.update_delay(f0, fs);
    }

    fn update_delay(&mut self, f0: f64, fs: f64) {
        let w0 = core::f64::consts::TAU * f0 / fs;
        let lag =
            loss_lag(f64::from(self.p), w0) + SECTIONS as f64 * allpass_lag(f64::from(self.a), w0);
        self.filter_delay = (lag / w0) as f32;
    }

    #[inline]
    fn line(&self, period: f32) -> f32 {
        (period - self.filter_delay).max(2.0)
    }

    /// One sample round the loop at `period` samples.
    #[inline]
    fn tick(&mut self, period: f32) -> f32 {
        self.period = period;
        let x = self.ring.lagrange(self.line(period));
        let mut v = self.b0 * x + self.p * self.z;
        self.z = v;
        let a = self.a;
        for s in &mut self.ap {
            let y = a * v + *s;
            *s = v - a * y;
            v = y;
        }
        if self.stop_left > 0 {
            let done = self.stop_len - self.stop_left + 1;
            let x = done as f32 / self.stop_len as f32;
            let raised_cosine = 0.5 - 0.5 * (core::f32::consts::PI * x).cos();
            let gain = self.stop_from + (self.stop_to - self.stop_from) * raised_cosine;
            let previous_x = (done - 1) as f32 / self.stop_len as f32;
            let previous_cosine = 0.5 - 0.5 * (core::f32::consts::PI * previous_x).cos();
            let previous_gain = self.stop_from + (self.stop_to - self.stop_from) * previous_cosine;
            let state_gain = gain / previous_gain;
            v *= gain;
            self.z *= state_gain;
            for state in &mut self.ap {
                *state *= state_gain;
            }
            self.stop_left -= 1;
            if self.stop_left == 0 && self.pending_len > 0 {
                self.excite_now();
            }
        }
        self.ring.push(v);
        v
    }

    /// Displacement at `gamma` of the length from the bridge: the comb
    /// `u(t) − u(t − γP)`.
    #[inline]
    fn sense(&self, gamma: f32) -> f32 {
        self.ring.at(1) - self.ring.linear(1.0 + gamma * self.period)
    }

    /// Scale what the next period will play (a pick or a palm stopping
    /// the string).
    fn stop(&mut self, keep: f32, samples: u32) {
        self.stop_from = 1.0;
        self.stop_to = keep;
        self.stop_len = samples.max(1);
        self.stop_left = self.stop_len;
    }

    /// Add `shape` (one period, oldest first) to what the next period
    /// plays.
    fn excite(&mut self, shape: &[f32]) {
        let n = shape.len().min(RING - 1);
        if self.stop_left > 0 {
            for (dst, &x) in self.pending_shape[..n].iter_mut().zip(&shape[..n]) {
                *dst += x;
            }
            self.pending_len = self.pending_len.max(n);
            return;
        }
        self.excite_now_with(shape, n);
    }

    fn excite_now(&mut self) {
        let n = self.pending_len;
        let pending = core::mem::take(&mut self.pending_shape);
        self.pending_len = 0;
        self.excite_now_with(&pending[..n], n);
        self.pending_shape = pending;
        self.pending_shape.fill(0.0);
    }

    fn excite_now_with(&mut self, shape: &[f32], n: usize) {
        for (j, &x) in shape[..n].iter().enumerate() {
            let i = self.ring.w.wrapping_sub(n - j) & MASK;
            self.ring.buf[i] += x;
        }
    }
}

/// How a string is set: everything that depends on the note.
#[derive(Copy, Clone, Debug)]
pub struct Setting {
    /// The note's fundamental, Hz.
    pub hz: f64,
    /// Stiffness allpass coefficient (from [`fit_dispersion`]).
    pub dispersion: f32,
    /// How it rings.
    pub damping: Damping,
    /// The horizontal polarisation's detune (cents) and its share of
    /// the decay (×T60).
    pub detune_cents: f32,
}

/// A pluck: where, how hard, how wide the contact, at what angle.
#[derive(Copy, Clone, Debug)]
pub struct Pluck {
    /// Fraction of the length from the bridge.
    pub beta: f32,
    pub amplitude: f32,
    /// Contact smoothing, samples (the lowpass length along the shape).
    pub width: f32,
    /// Angle from vertical (radians): the share between polarisations.
    pub angle: f32,
    /// What survives of the old vibration (1: nothing stops it).
    pub keep: f32,
    /// Plectrum contact time in samples for stopping a ringing string.
    pub catch_samples: u32,
    /// Scrape noise on a wound string, relative to the amplitude.
    pub scrape: f32,
}

/// A string: two polarisations and the shape scratch.
pub struct WaveString {
    v: Loop,
    h: Loop,
    shape: Vec<f32>,
    fs: f64,
    /// Ratio of the vertical polarisation's T60 to the nominal (it loses
    /// more to the bridge), and the horizontal's.
    pub hz: f64,
    seed: u32,
    seed0: u32,
}

/// The vertical polarisation decays this much faster than nominal, the
/// horizontal this much slower.
const V_DECAY: f64 = 0.8;
const H_DECAY: f64 = 1.3;
/// The pickup's sensitivity to the horizontal polarisation (the
/// string's eigen-polarisations are tilted from the pole's axis).
const H_SENSE: f32 = 0.4;

impl WaveString {
    pub fn new(seed: u32) -> Self {
        Self {
            v: Loop::new(),
            h: Loop::new(),
            shape: vec![0.0; RING],
            fs: 48_000.0,
            hz: 110.0,
            seed: seed | 1,
            seed0: seed | 1,
        }
    }

    pub fn prepare(&mut self, fs: f64) {
        self.fs = fs;
        self.clear();
    }

    pub fn clear(&mut self) {
        self.v.clear();
        self.h.clear();
    }

    /// Silent, and back to its first pick's randomness.
    pub fn reset(&mut self) {
        self.clear();
        self.seed = self.seed0;
    }

    /// Retune and re-voice (a new fret, a new pick or a damping change).
    pub fn set(&mut self, s: &Setting) {
        self.hz = s.hz;
        self.v.a = s.dispersion;
        self.h.a = s.dispersion;
        self.v.ratio = 1.0;
        self.h.ratio = (f64::from(s.detune_cents) / 1200.0).exp2() as f32;
        let fs = self.fs;
        self.v.set_loss(s.hz, fs, s.damping.scaled(V_DECAY));
        self.h.set_loss(
            s.hz * f64::from(self.h.ratio),
            fs,
            s.damping.scaled(H_DECAY),
        );
        let period = (fs / s.hz) as f32;
        self.v.period = period;
        self.h.period = period / self.h.ratio;
    }

    /// Change only the damping (mute, release) at the current pitch.
    pub fn set_damping(&mut self, d: Damping) {
        let fs = self.fs;
        let hz = self.hz;
        self.v.set_loss(hz, fs, d.scaled(V_DECAY));
        self.h
            .set_loss(hz * f64::from(self.h.ratio), fs, d.scaled(H_DECAY));
    }

    fn noise(&mut self) -> f32 {
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Pluck the string (after [`set`](Self::set) put it at its pitch).
    pub fn pluck(&mut self, k: &Pluck) {
        let (sin, cos) = k.angle.sin_cos();
        for (which, share) in [(0, cos), (1, sin)] {
            let period = if which == 0 {
                self.v.period
            } else {
                self.h.period
            };
            let lp = if which == 0 { &self.v } else { &self.h };
            let n = (lp.line(period) as usize).clamp(4, RING - 2);
            let beta = k.beta.clamp(0.01, 0.5);
            let p = n as f32;
            // u over one period: −y₀(2φ) then +y₀(2 − 2φ).
            for j in 0..n {
                let phi = j as f32 / p;
                let (x, sign) = if phi < 0.5 {
                    (2.0 * phi, -1.0)
                } else {
                    (2.0 - 2.0 * phi, 1.0)
                };
                let y0 = if x < beta {
                    x / beta
                } else {
                    (1.0 - x) / (1.0 - beta)
                };
                self.shape[j] = sign * y0;
            }
            // Scrape: a burst of noise where the pick leaves a wound
            // string (a few hundred µs), riding on the shape's edge.
            if k.scrape > 0.0 {
                let len = ((0.0004 * self.fs) as usize).min(n / 2).max(1);
                let at = ((beta * 0.5) * p) as usize;
                for i in 0..len {
                    let env = 1.0 - i as f32 / len as f32;
                    let r = self.noise();
                    let idx = (at + i) % n;
                    self.shape[idx] += k.scrape * env * r;
                }
            }
            // The contact's width: a zero-phase one-pole along the
            // (periodic) shape — forward twice round, then backward.
            if k.width > 0.5 {
                let a = (-1.0 / k.width).exp();
                let b = 1.0 - a;
                // Warm each pass round the period once, then write.
                let mut z = 0.0f32;
                for j in 0..n {
                    z = b * self.shape[j] + a * z;
                }
                for j in 0..n {
                    z = b * self.shape[j] + a * z;
                    self.shape[j] = z;
                }
                let mut z2 = 0.0f32;
                for j in (0..n).rev() {
                    z2 = b * self.shape[j] + a * z2;
                }
                for j in (0..n).rev() {
                    z2 = b * self.shape[j] + a * z2;
                    self.shape[j] = z2;
                }
            }
            let amp = k.amplitude * share;
            for x in &mut self.shape[..n] {
                *x *= amp;
            }
            let lp = if which == 0 { &mut self.v } else { &mut self.h };
            if k.keep < 1.0 {
                lp.stop(k.keep, k.catch_samples);
            }
            lp.excite(&self.shape[..n]);
        }
    }

    /// One sample at `ratio` × the set pitch: the displacements the
    /// pickup's coils see at `gamma` (up to two coils).
    #[inline]
    pub fn tick(&mut self, ratio: f32, gammas: &[f32; 2], coils: usize) -> [f32; 2] {
        let base = (self.fs / self.hz) as f32 / ratio;
        self.v.tick(base);
        self.h.tick(base / self.h.ratio);
        self.sense(gammas, coils)
    }

    /// The displacements the coils see now.
    #[inline]
    pub fn sense(&self, gammas: &[f32; 2], coils: usize) -> [f32; 2] {
        let mut out = [0.0f32; 2];
        for c in 0..coils {
            out[c] = self.v.sense(gammas[c]) + H_SENSE * self.h.sense(gammas[c]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopping_a_ring_ramps_over_the_pick_catch() {
        let mut lp = Loop::new();
        lp.b0 = 1.0;
        lp.ring.buf.fill(1.0);
        lp.period = 16.0;
        for _ in 0..16 {
            lp.tick(16.0);
        }
        lp.stop(0.06, 72);
        let first = lp.tick(16.0);
        assert!(
            (first - 1.0).abs() < 0.01,
            "first catch sample jumped to {first}"
        );
        let mut last = first;
        for _ in 1..72 {
            last = lp.tick(16.0);
        }
        assert!(last.abs() < 0.1, "catch did not reach its stopped level: {last}");
    }

    #[test]
    fn the_loss_fit_hits_both_t60s() {
        let fs = 48_000.0;
        let f0 = 110.0;
        let (g, p) = fit_loss(
            f0,
            fs,
            Damping {
                t_lo: 6.0,
                t_hi: 1.0,
                f_hi: 2_000.0,
            },
        );
        let mag = |f: f64| {
            let w = core::f64::consts::TAU * f / fs;
            g * (1.0 - p) / (1.0 - 2.0 * p * w.cos() + p * p).sqrt()
        };
        let t60 = |f: f64| -60.0 / (20.0 * mag(f).log10() * f0);
        assert!((t60(110.0) - 6.0).abs() < 0.01, "{}", t60(110.0));
        assert!((t60(2_000.0) - 1.0).abs() < 0.01, "{}", t60(2_000.0));
    }
}
