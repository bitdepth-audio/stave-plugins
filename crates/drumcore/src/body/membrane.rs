//! A drumhead: the clamped circular membrane's modes (prim/bessel.rs),
//! struck by a [`Contact`] at a radius and angle, heard by two mics a
//! little apart around the drum, and bent in pitch by its own amplitude.
//!
//! **Tension modulation.** A head displaced by `A` is stretched, so its
//! tension and pitch rise with `A²` (Kirchhoff–Carrier; Avanzini &
//! Marogna, "Efficient synthesis of tension modulation in strings and
//! membranes", DAFx 2010): a hard hit starts sharp and falls to pitch as
//! it decays. The glide here is `κ · E` (E the displacement energy,
//! low modes weighted), updated at control rate, so it follows the ring
//! itself — re-strikes and soft hits bend exactly as much as they ring.
//!
//! **Air loading and a second head.** A real head's modes are compressed
//! toward its fundamental by the air it moves (`stretch` < 1 on the
//! ideal Bessel ratios), and a resonant head rings beside the batter
//! (an `extra` mode near the fundamental: the beating and sustain of a
//! tom). Shell modes are extras too.

use crate::prim::bessel::{self, MEMBRANE};
use crate::prim::{Contact, Mode, ModeBank};

/// Membrane modes plus up to four extras.
const N: usize = 20;
const HEAD: usize = 16;
/// Control-rate period, samples.
pub(crate) const CONTROL: u32 = 32;

/// A mode beside the head's own: a resonant head, the shell, the air.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Extra {
    /// Frequency as a ratio of the head's fundamental.
    pub ratio: f32,
    /// T60 as a multiple of the fundamental's.
    pub t60: f32,
    /// Drive per unit strike.
    pub drive: f32,
    /// Pickup weight.
    pub level: f32,
}

/// What kind of head, how tuned and how damped.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct MembraneSpec {
    /// The (0, 1) mode at tune 0, Hz.
    pub fundamental: f32,
    /// Membrane modes used (≤ 16).
    pub modes: usize,
    /// Exponent on the ideal Bessel ratios (< 1: air loading).
    pub stretch: f32,
    /// The fundamental's T60, s.
    pub t60: f32,
    /// Higher modes die faster: `T60_k = t60 / ratio_k^damping`.
    pub damping: f32,
    /// Pickup weight falls as `ratio_k^−radiation` (higher modes radiate
    /// less, and the mic is off axis).
    pub radiation: f32,
    /// Tension-modulation coefficient κ (pitch rise per unit energy).
    pub tension: f32,
    /// Most the pitch may rise (ratio − 1).
    pub glide_max: f32,
    /// The two mics' angular spread around the drum, radians.
    pub spread: f32,
    pub extras: [Option<Extra>; 4],
}

#[derive(Clone, Debug)]
pub struct Membrane {
    spec: MembraneSpec,
    bank: ModeBank<N>,
    contact: Contact,
    /// Ideal ratio of each head mode (after stretch), for weighting.
    ratio: [f32; N],
    drive: [f32; N],
    tune: f32,
    decay: f32,
    sample_rate: f32,
    clock: u32,
    glide: f32,
}

impl Membrane {
    pub fn new(spec: MembraneSpec) -> Self {
        let mut m = Self {
            spec,
            bank: ModeBank::default(),
            contact: Contact::default(),
            ratio: [0.0; N],
            drive: [0.0; N],
            tune: 1.0,
            decay: 1.0,
            sample_rate: 48_000.0,
            clock: 0,
            glide: 1.0,
        };
        m.build();
        m
    }

    pub fn spec(&self) -> &MembraneSpec {
        &self.spec
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.bank.prepare(sample_rate);
        self.reset();
    }

    pub fn reset(&mut self) {
        self.bank.reset();
        self.bank.set_glide(1.0);
        self.bank.set_loss(1.0);
        self.contact.reset();
        self.glide = 1.0;
        self.clock = 0;
    }

    /// Tune (frequency ratio) and decay (T60 multiple). Rebuilds the
    /// modes only when they changed.
    pub fn set_tuning(&mut self, tune: f32, decay: f32) {
        if (tune - self.tune).abs() > 1e-6 || (decay - self.decay).abs() > 1e-6 {
            self.tune = tune;
            self.decay = decay;
            self.build();
        }
    }

    /// The modes as they are designed now (before glide): the face's
    /// picture of the drum, and the tests' expectations.
    pub fn modes(&self) -> &[Mode] {
        self.bank.modes()
    }

    fn build(&mut self) {
        let s = self.spec;
        let mut modes = [Mode::SILENT; N];
        let f0 = s.fundamental * self.tune;
        let t0 = s.t60 * self.decay;
        let j01 = MEMBRANE[0].1;
        for k in 0..s.modes.min(HEAD) {
            let (m, z) = MEMBRANE[k];
            let ratio = ((z / j01) as f32).powf(s.stretch);
            self.ratio[k] = ratio;
            let w = ratio.powf(-s.radiation);
            // Two mics `spread` apart around the drum hear mode (m, n)
            // with a relative phase of m·spread.
            let r = w * (m as f32 * s.spread).cos();
            modes[k] = Mode { hz: f0 * ratio, t60: t0 / ratio.powf(s.damping), left: w, right: r };
        }
        for (i, e) in s.extras.iter().enumerate() {
            let k = HEAD + i;
            match e {
                Some(e) => {
                    self.ratio[k] = e.ratio;
                    modes[k] = Mode { hz: f0 * e.ratio, t60: t0 * e.t60, left: e.level, right: e.level };
                }
                None => modes[k] = Mode::SILENT,
            }
        }
        self.bank.set_modes(&modes);
    }

    /// Strike at radius `r` (0 centre ..=1 rim) and angle `theta`, with
    /// `area` of impulse over a contact of `contact_s` seconds.
    pub fn strike(&mut self, r: f32, theta: f32, area: f32, contact_s: f32) {
        let s = self.spec;
        for k in 0..HEAD {
            self.drive[k] = if k < s.modes {
                let (m, z) = MEMBRANE[k];
                bessel::shape(m, z, f64::from(r.clamp(0.0, 0.98)), f64::from(theta)) as f32
            } else {
                0.0
            };
        }
        for (i, e) in s.extras.iter().enumerate() {
            self.drive[HEAD + i] = e.map_or(0.0, |e| e.drive);
        }
        self.bank.set_drive(&self.drive);
        self.contact.strike(contact_s, area, self.sample_rate);
    }

    /// Drive the head directly with `x` through the current drive
    /// weights (a sympathetic push, a beater still pressing).
    #[inline]
    pub fn tick_with(&mut self, x: f32) -> (f32, f32) {
        if self.clock == 0 {
            self.control();
        }
        self.clock = (self.clock + 1) % CONTROL;
        let f = self.contact.tick() + x;
        self.bank.tick(f)
    }

    #[inline]
    pub fn tick(&mut self) -> (f32, f32) {
        self.tick_with(0.0)
    }

    fn control(&mut self) {
        if !self.bank.awake() {
            return;
        }
        // Displacement energy: amplitude over ratio (low modes move the
        // head most), squared.
        let mut e = 0.0;
        for k in 0..self.spec.modes.min(HEAD) {
            let a = self.bank.amplitude(k) / self.ratio[k].max(1e-3);
            e += a * a;
        }
        self.glide = 1.0 + (self.spec.tension * e).min(self.spec.glide_max);
        self.bank.set_glide(self.glide);
        if !self.contact.active() {
            self.bank.settle(1e-14);
        }
    }

    /// Extra loss (1 = as designed): a hand on the head.
    pub fn set_loss(&mut self, loss: f32) {
        self.bank.set_loss(loss);
    }

    pub fn awake(&self) -> bool {
        self.bank.awake() || self.contact.active()
    }

    /// The pitch ratio the tension glide holds now.
    pub fn glide(&self) -> f32 {
        self.glide
    }

    /// The fundamental's amplitude (what the snare wires ride on).
    pub fn displacement(&self) -> f32 {
        self.bank.amplitude(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head() -> Membrane {
        Membrane::new(MembraneSpec {
            fundamental: 100.0,
            modes: 10,
            stretch: 1.0,
            t60: 1.0,
            damping: 1.0,
            radiation: 0.5,
            tension: 0.5,
            glide_max: 0.4,
            spread: 0.6,
            extras: [None; 4],
        })
    }

    #[test]
    fn the_ideal_ratios_are_bessel_zeros() {
        let m = head();
        let f: Vec<f32> = m.modes().iter().map(|m| m.hz).collect();
        assert!((f[0] - 100.0).abs() < 1e-3);
        assert!((f[1] / f[0] - 1.593).abs() < 1e-3);
        assert!((f[2] / f[0] - 2.136).abs() < 1e-3);
    }

    #[test]
    fn a_hard_hit_starts_sharp_and_settles() {
        let mut m = head();
        m.prepare(48_000.0);
        m.strike(0.2, 0.0, 1.0, 0.001);
        let mut max_glide = 1.0f32;
        for _ in 0..480 {
            m.tick();
            max_glide = max_glide.max(m.glide());
        }
        for _ in 0..48_000 {
            m.tick();
        }
        assert!(max_glide > 1.01, "{max_glide}");
        assert!(m.glide() < 1.001, "{}", m.glide());
    }

    #[test]
    fn edge_hits_ring_more_overtones_than_centre_hits() {
        let overtone_share = |r: f32| {
            let mut m = head();
            m.prepare(48_000.0);
            m.strike(r, 0.0, 0.1, 0.0005);
            for _ in 0..2_000 {
                m.tick();
            }
            let low = m.bank.amplitude(0);
            let high: f32 = (1..10).map(|k| m.bank.amplitude(k)).sum();
            high / low
        };
        assert!(overtone_share(0.7) > 2.0 * overtone_share(0.05));
    }
}
