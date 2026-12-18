//! A cymbal: a thin plate's inharmonic modes plus the shimmer its
//! nonlinearity pours into the top octaves.
//!
//! **Modes.** A thin plate's modal density is flat in Hz, so modes crowd
//! upward; with a budget of `modes` we spread them log-wise with an
//! exponent (`density` < 1 leans toward the top) and jitter each by a
//! fixed seed: one seed is one physical cymbal, the same every session.
//! Higher modes die faster (T60 falls log-linearly from `t60` to
//! `t60_high`).
//!
//! **Shimmer (the cascade).** A struck cymbal is not linear: at large
//! amplitude, von Kármán coupling moves energy from the struck modes into
//! ever higher ones, the "wash" that swells for tens of milliseconds
//! after a crash (Chaigne, Touzé & Thomas, "Nonlinear vibrations and
//! chaos in gongs and cymbals", Acoust. Sci. & Tech. 2005). Modelled as
//! band-passed noise whose level chases `κ·E` (E the modal energy, so
//! amplitude squared) with the swell time as its attack: a soft tap is
//! nearly all pitched modes, a hard crash blooms into wash. Two noises,
//! one per mic, keep the wash wide.

use crate::prim::{coef, Contact, Mode, ModeBank, Noise, Svf};
use samplecore::{bipolar, stream, unit};

const N: usize = 48;
const CONTROL: u32 = 32;

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CymbalSpec {
    /// Lowest and highest mode, Hz (at tune 0).
    pub low: f32,
    pub high: f32,
    /// Modes used (≤ 48).
    pub modes: usize,
    /// Log-spacing exponent (< 1 crowds modes toward the top).
    pub density: f32,
    /// T60 of the lowest and the highest mode, s.
    pub t60: f32,
    pub t60_high: f32,
    /// Pickup weight falls as `(f/low)^−tilt`.
    pub tilt: f32,
    /// Stereo spread of the pickups, 0..=1.
    pub spread: f32,
    /// Shimmer level per unit modal energy (κ) and its cap.
    pub cascade: f32,
    pub cascade_max: f32,
    /// The shimmer band's centre, Hz, and Q.
    pub shimmer_hz: f32,
    pub shimmer_q: f32,
    /// The swell (attack) and fade (release) of the shimmer, s.
    pub swell: f32,
    pub fade: f32,
    /// One seed, one physical cymbal.
    pub seed: u32,
}

#[derive(Clone, Debug)]
pub struct Cymbal {
    spec: CymbalSpec,
    bank: ModeBank<N>,
    contact: Contact,
    drive: [f32; N],
    noise: [Noise; 2],
    band: [Svf; 2],
    shimmer: f32,
    target: f32,
    attack: f32,
    release: f32,
    brightness: f32,
    tune: f32,
    decay: f32,
    sample_rate: f32,
    clock: u32,
}

impl Cymbal {
    pub fn new(spec: CymbalSpec) -> Self {
        let mut c = Self {
            spec,
            bank: ModeBank::default(),
            contact: Contact::default(),
            drive: [0.0; N],
            noise: [Noise::new(spec.seed ^ 0x51AB), Noise::new(spec.seed ^ 0x7E11)],
            band: [Svf::default(); 2],
            shimmer: 0.0,
            target: 0.0,
            attack: 0.0,
            release: 0.0,
            brightness: 1.0,
            tune: 1.0,
            decay: 1.0,
            sample_rate: 48_000.0,
            clock: 0,
        };
        c.build();
        c
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.bank.prepare(sample_rate);
        self.attack = coef(self.spec.swell, sample_rate);
        self.release = coef(self.spec.fade, sample_rate);
        self.set_band();
        self.reset();
    }

    pub fn reset(&mut self) {
        self.bank.reset();
        self.bank.set_loss(1.0);
        self.contact.reset();
        for n in &mut self.noise {
            n.reset();
        }
        for b in &mut self.band {
            b.reset();
        }
        self.shimmer = 0.0;
        self.target = 0.0;
        self.clock = 0;
    }

    fn set_band(&mut self) {
        let hz = self.spec.shimmer_hz * self.tune * self.brightness.sqrt();
        for b in &mut self.band {
            b.set(hz, self.spec.shimmer_q, self.sample_rate);
        }
    }

    /// Tune (ratio), decay (T60 multiple) and brightness (shimmer band
    /// ratio). Rebuilds only on change.
    pub fn set_tuning(&mut self, tune: f32, decay: f32, brightness: f32) {
        let changed = (tune - self.tune).abs() > 1e-6 || (decay - self.decay).abs() > 1e-6;
        let bright = (brightness - self.brightness).abs() > 1e-6;
        self.tune = tune;
        self.decay = decay;
        self.brightness = brightness;
        if changed {
            self.build();
        }
        if changed || bright {
            self.set_band();
        }
    }

    pub fn modes(&self) -> &[Mode] {
        self.bank.modes()
    }

    fn build(&mut self) {
        let s = self.spec;
        let n = s.modes.min(N);
        let mut modes = [Mode::SILENT; N];
        let span = s.high / s.low;
        for (k, m) in modes.iter_mut().enumerate().take(n) {
            let jitter = 0.8 * (unit(stream(s.seed, k as u32)) - 0.5);
            let x = ((k as f32 + 0.5 + jitter) / n as f32).clamp(0.0, 1.0);
            let pos = x.powf(s.density);
            let hz = s.low * span.powf(pos);
            let t60 = s.t60 * (s.t60_high / s.t60).powf(pos);
            let w = (hz / s.low).powf(-s.tilt);
            let side = s.spread * bipolar(stream(s.seed ^ 0xC0FF, k as u32));
            *m = Mode { hz: hz * self.tune, t60: t60 * self.decay, left: w * (1.0 + side), right: w * (1.0 - side) };
        }
        self.bank.set_modes(&modes[..n]);
    }

    /// Strike with `area` of impulse over `contact_s`. `edge` leans the
    /// drive toward the low modes (an edge crash) when positive and to
    /// the high ones (a tip on the bow) when negative; `seed` and
    /// `variation` scatter the drive as a slightly different spot would.
    pub fn strike(&mut self, area: f32, contact_s: f32, edge: f32, seed: u32, variation: f32) {
        let s = self.spec;
        for (k, m) in self.bank.modes().iter().enumerate() {
            let lean = (m.hz / (s.low * self.tune)).powf(-0.35 * edge);
            let scatter = 1.0 + 0.6 * variation * bipolar(stream(seed, k as u32));
            self.drive[k] = lean * scatter;
        }
        self.bank.set_drive(&self.drive);
        self.contact.strike(contact_s, area, self.sample_rate);
    }

    /// Extra loss (1 = as designed): a hand, or a hi-hat's other plate.
    pub fn set_loss(&mut self, loss: f32) {
        self.bank.set_loss(loss);
    }

    pub fn loss(&self) -> f32 {
        self.bank.loss()
    }

    pub fn awake(&self) -> bool {
        self.bank.awake() || self.contact.active() || self.shimmer > 1e-7
    }

    pub fn energy(&self) -> f32 {
        self.bank.energy()
    }

    /// Add `x` to the contact force (another plate, a pedal's clap).
    #[inline]
    pub fn tick_with(&mut self, x: f32, shimmer_gain: f32) -> (f32, f32) {
        if self.clock == 0 {
            self.control();
        }
        self.clock = (self.clock + 1) % CONTROL;
        let f = self.contact.tick() + x;
        let (l, r) = self.bank.tick(f);
        let c = if self.target > self.shimmer { self.attack } else { self.release };
        self.shimmer += c * (self.target - self.shimmer);
        if self.shimmer < 1e-7 && self.target == 0.0 {
            self.shimmer = 0.0;
            return (l, r);
        }
        let g = self.shimmer * shimmer_gain;
        let sl = self.band[0].tick(self.noise[0].next()).band;
        let sr = self.band[1].tick(self.noise[1].next()).band;
        (l + g * sl, r + g * sr)
    }

    #[inline]
    pub fn tick(&mut self) -> (f32, f32) {
        self.tick_with(0.0, 1.0)
    }

    fn control(&mut self) {
        let e = self.bank.energy();
        self.target = (self.spec.cascade * e).min(self.spec.cascade_max);
        if self.target < 1e-7 {
            self.target = 0.0;
        }
        if !self.contact.active() {
            self.bank.settle(1e-14);
        }
        if self.shimmer == 0.0 {
            for b in &mut self.band {
                b.settle();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> CymbalSpec {
        CymbalSpec {
            low: 300.0,
            high: 14_000.0,
            modes: 40,
            density: 0.8,
            t60: 4.0,
            t60_high: 1.0,
            tilt: 0.3,
            spread: 0.4,
            cascade: 0.005,
            cascade_max: 1.0,
            shimmer_hz: 7_000.0,
            shimmer_q: 0.7,
            swell: 0.05,
            fade: 0.2,
            seed: 9,
        }
    }

    #[test]
    fn one_seed_is_one_cymbal() {
        let a = Cymbal::new(spec());
        let b = Cymbal::new(spec());
        assert_eq!(a.modes(), b.modes());
        let c = Cymbal::new(CymbalSpec { seed: 10, ..spec() });
        assert_ne!(a.modes(), c.modes());
    }

    #[test]
    fn hard_hits_bloom_more_shimmer_per_unit_ring() {
        let share = |area: f32| {
            let mut c = Cymbal::new(spec());
            c.prepare(48_000.0);
            c.strike(area, 0.0003, 0.0, 1, 0.0);
            for _ in 0..4_800 {
                c.tick();
            }
            c.shimmer / c.energy().sqrt()
        };
        assert!(share(1.0) > 3.0 * share(0.2));
    }
}
