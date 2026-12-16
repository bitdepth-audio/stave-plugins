//! `Magnet` — the ball. A mass on a spring chases the input over a floor
//! of magnets, wells every `d` of amplitude:
//!
//! ```text
//!   ÿ = ω²(x − y) − 2ζω·ẏ − ω²·h·g(2πy/d)      h = S·d/2π
//!        spring      damping    the wells       g(u) ∝ sin u / (1 + a(1 − cos u))
//!
//!   y ┤        ┌──╮      ╭── the ball sits in a well while the spring
//!     ┤     ┌──┘  ╰╮   ╭─╯   pulls less than h of amplitude, then slips
//!     ┤  ┌──┘       ╰──╯     to the next one and rings (WOBBLE)
//!     └──────────────────── t
//! ```
//!
//! With S = 0 it is a resonant two-pole low-pass at PULL. As S grows the
//! ball sticks: it holds while the input wanders less than the hold `h`,
//! then tears free and slips, so a slow wave comes out a staircase and a
//! quiet tail sticks at zero. The wells are NARROW (`g`, scaled to peak
//! at 1, is steep at a well's floor, peaks a twelfth of the way out and
//! fades to nothing at the crest): a plain sine well only softens a quiet
//! note by `1/(1+S)` and a square one is mere friction (the ball slides,
//! an offset behind); a narrow well holds the ball near its floor (−25 dB
//! at full strength) and, once it tears free, drops it into the next.
//! The magnet's force scales with ω² like the spring's, so how sticky it
//! is does not depend on PULL.
//!
//! S stays under 4.5: a ball at rest with no input sits where
//! `−u = S·g(u)`; g is only strong near a well, so a root besides zero
//! needs S near 2π less the peak's offset (≈ 5.8), and a held offset
//! would outlive the note. Under it silence always brings the ball home,
//! and zero input on a ball at rest is exactly zero.
//!
//! Integration: semi-implicit Euler, the damping implicit (stable at any
//! WOBBLE), run eight times oversampled. The stiffest point is a well's
//! floor, ω²(1 + S·g′(0)); ω is held under the step's stability bound there,
//! so a strong magnet lowers the top of PULL rather than blowing up.

use core::f64::consts::TAU;

use stave::prelude::*;

/// The strongest magnet (see the module note).
pub(super) const MAX_STRENGTH: f64 = 4.5;
/// How narrow the wells are (`a` in the module note).
const NARROW: f64 = 8.0;

/// The wells' force at phase `u` of a well, unscaled.
#[inline]
fn well(u: f64) -> f64 {
    let (sin, cos) = u.sin_cos();
    sin / (1.0 + NARROW * (1.0 - cos))
}

/// The unscaled force's peak and its slope at a well's floor.
fn well_shape() -> (f64, f64) {
    let peak = (1..2_000).map(|i| well(i as f64 * core::f64::consts::PI / 2_000.0)).fold(0.0, f64::max);
    (peak, 1.0 / peak)
}
/// The highest ω·√(stiffness)·dt the integrator is given (it is stable to 2).
const STABLE: f64 = 1.5;
/// The ball's swing passes untouched to KNEE and bends softly toward
/// CEILING above it, so a ringing slip at the top of WOBBLE stays a
/// sound and not a blast.
const KNEE: f32 = 1.0;
const CEILING: f32 = 1.5;

/// Identity under KNEE; above it a tanh shoulder into CEILING, its
/// slope 1 where it starts.
#[inline]
fn limit(x: f32) -> f32 {
    let a = x.abs();
    if a <= KNEE {
        return x;
    }
    let room = CEILING - KNEE;
    (KNEE + room * ((a - KNEE) / room).tanh()).copysign(x)
}

#[derive(Clone)]
pub(super) struct Magnet {
    dt: f64,
    /// ω², the damping 2ζω, the hold `S·d/2π ÷ peak`, the wells' 2π/d.
    w2: f64,
    damp: f64,
    hold: f64,
    k: f64,
    y: f64,
    v: f64,
    /// `well`'s peak, and the scaled force's slope at a floor.
    peak: f64,
    floor: f64,
}

impl Magnet {
    pub(super) fn new() -> Self {
        let (peak, floor) = well_shape();
        Self { dt: 1.0 / 192_000.0, w2: 0.0, damp: 0.0, hold: 0.0, k: 1.0, y: 0.0, v: 0.0, peak, floor }
    }

    /// The spring at `pull` Hz with quality `q`, magnets of `strength`
    /// (0..MAX_STRENGTH) every `spacing` of amplitude.
    pub(super) fn set(&mut self, pull: f64, q: f64, strength: f64, spacing: f64) {
        let strength = strength.clamp(0.0, MAX_STRENGTH);
        let stiffest = 1.0 + strength * self.floor;
        let w = (TAU * pull).min(STABLE / (self.dt * stiffest.sqrt()));
        let spacing = spacing.max(1e-6);
        self.w2 = w * w;
        self.damp = w / q.max(0.1);
        self.k = TAU / spacing;
        self.hold = strength / self.k / self.peak;
    }

    /// Where the ball is.
    pub(super) fn position(&self) -> f64 {
        self.y
    }
}

impl Stage for Magnet {
    fn prepare(&mut self, sample_rate: f32) {
        self.dt = 1.0 / f64::from(sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        self.y = 0.0;
        self.v = 0.0;
    }

    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let force = self.w2 * ((f64::from(x) - self.y) - self.hold * well(self.k * self.y));
        self.v = (self.v + self.dt * force) / (1.0 + self.dt * self.damp);
        self.y += self.dt * self.v;
        if !self.y.is_finite() {
            self.reset();
        }
        limit(self.y as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ball(strength: f64, spacing: f64) -> Magnet {
        let mut m = Magnet::new();
        m.prepare(192_000.0);
        m.set(4_000.0, 0.7, strength, spacing);
        m
    }

    #[test]
    fn without_magnets_the_ball_settles_on_the_input() {
        let mut m = ball(0.0, 0.1);
        let y = (0..20_000).map(|_| m.tick(0.3)).last().unwrap();
        assert!((y - 0.3).abs() < 1e-4, "{y}");
    }

    #[test]
    fn a_magnet_holds_the_ball_inside_its_hold() {
        // Hold S·d/2π = 4.5·0.1/2π ≈ 0.072: a pull of 0.03 stays in the
        // well at zero (to −25 dB), a pull of 0.09 tears free and drops
        // into the next.
        let mut m = ball(MAX_STRENGTH, 0.1);
        let held = (0..20_000).map(|_| m.tick(0.03)).last().unwrap();
        assert!(held.abs() < 0.03 / 15.0, "held at {held}");
        let mut m = ball(MAX_STRENGTH, 0.1);
        let freed = (0..20_000).map(|_| m.tick(0.09)).last().unwrap();
        assert!(freed > 0.085, "stayed at {freed}");
    }

    #[test]
    fn silence_brings_the_ball_home_at_full_strength() {
        let mut m = ball(MAX_STRENGTH, 0.1);
        for _ in 0..20_000 {
            m.tick(0.37);
        }
        let y = (0..40_000).map(|_| m.tick(0.0)).last().unwrap();
        assert!(y.abs() < 1e-6, "the ball stayed at {y}");
    }
}
