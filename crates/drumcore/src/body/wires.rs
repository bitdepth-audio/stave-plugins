//! Snare wires against a moving resonant head: unilateral collision physics
//! plus the stranded wire bed's rattle and dispersive coil ring.
//!
//! When the bottom head displaces downward past the wire tension gap
//! (`clearance`), the wire bed slaps back with a Hertz-like unilateral force
//! `max(0, -head - clearance)^1.5` (Bilbao, *Numerical Sound Synthesis*,
//! ch. 11; Avanzini et al. 2012). That slap both pushes back on the head and
//! excites the wire bed's high-frequency rattle and metallic coil modes.

use crate::prim::{Follower, Mode, ModeBank, Noise, Svf, Tanh1, T60_LN};

const COIL_MODES: usize = 4;

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct WiresSpec {
    /// Wire tension gap before rattle engages (0 = tight against head).
    pub clearance: f32,
    /// Collision stiffness / rattle drive.
    pub snap: f32,
    /// Wire rattle sustain release time, s.
    pub release_s: f32,
    /// Centre frequency of the main wire sizzle band, Hz.
    pub band_hz: f32,
    /// Resonance Q of the wire sizzle band.
    pub band_q: f32,
    /// High-pass cutoff keeping low mud out of the wire bed, Hz.
    pub high_hz: f32,
    /// Deterministic noise seed.
    pub seed: u32,
}

#[derive(Clone, Debug)]
pub struct Wires {
    spec: WiresSpec,
    coils: ModeBank<COIL_MODES>,
    follower: Follower,
    noise: [Noise; 2],
    band: [Svf; 2],
    hp: [Svf; 2],
    clip: Tanh1,
    amount: f32,
    decay: f32,
    sample_rate: f32,
    clock: u32,
}

impl Wires {
    pub fn new(spec: WiresSpec) -> Self {
        let mut w = Self {
            spec,
            coils: ModeBank::default(),
            follower: Follower::default(),
            noise: [Noise::new(spec.seed ^ 0x5A1E), Noise::new(spec.seed ^ 0x9B3D)],
            band: [Svf::default(); 2],
            hp: [Svf::default(); 2],
            clip: Tanh1::default(),
            amount: 1.0,
            decay: 1.0,
            sample_rate: 48_000.0,
            clock: 0,
        };
        w.build_coils();
        w
    }

    fn build_coils(&mut self) {
        let modes = [
            Mode { hz: 980.0, t60: 0.045 * self.decay, left: 0.16, right: 0.13 },
            Mode { hz: 1_870.0, t60: 0.038 * self.decay, left: 0.14, right: -0.15 },
            Mode { hz: 3_240.0, t60: 0.030 * self.decay, left: 0.11, right: 0.12 },
            Mode { hz: 5_410.0, t60: 0.022 * self.decay, left: 0.08, right: -0.09 },
        ];
        self.coils.set_modes(&modes);
        self.coils.set_drive(&[1.0, 0.85, 0.7, 0.55]);
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.coils.prepare(sample_rate);
        self.update_filters();
        self.reset();
    }

    fn update_filters(&mut self) {
        let tau_rel = (self.spec.release_s * self.decay).max(0.012) / T60_LN;
        self.follower.set(0.0004, tau_rel, self.sample_rate);
        for b in &mut self.band {
            b.set(self.spec.band_hz, self.spec.band_q, self.sample_rate);
        }
        for h in &mut self.hp {
            h.set(self.spec.high_hz, 0.707, self.sample_rate);
        }
    }

    pub fn set_voicing(&mut self, amount: f32, decay: f32) {
        let amount = amount.clamp(0.0, 2.0);
        let decay = decay.clamp(0.15, 3.0);
        if (decay - self.decay).abs() > 1e-4 {
            self.decay = decay;
            self.build_coils();
            self.update_filters();
        }
        self.amount = amount;
    }

    pub fn reset(&mut self) {
        self.coils.reset();
        self.follower.reset();
        for n in &mut self.noise {
            n.reset();
        }
        for b in &mut self.band {
            b.reset();
        }
        for h in &mut self.hp {
            h.reset();
        }
        self.clip.reset();
        self.clock = 0;
    }

    pub fn awake(&self) -> bool {
        self.amount > 1e-5 && (self.follower.value() > 1e-6 || self.coils.awake())
    }

    /// Excite the wires directly on an initial strike (snare snap before the
    /// bottom head builds full excursion).
    pub fn excite(&mut self, impulse: f32) {
        if self.amount <= 1e-5 {
            return;
        }
        let _ = self.follower.tick(impulse.abs() * self.spec.snap * 0.45);
    }

    /// Step one sample given `head_signal` (the bottom head's velocity/motion).
    /// Returns stereo wire sound `(left, right)` and feedback force on the head.
    #[inline]
    pub fn tick(&mut self, head_signal: f32) -> ((f32, f32), f32) {
        if self.amount <= 1e-5 {
            return ((0.0, 0.0), 1.0);
        }
        let penetration = (-head_signal - self.spec.clearance).max(0.0);
        let slap = if penetration > 0.0 {
            let p = penetration * self.spec.snap;
            self.clip.tick(p * p.sqrt())
        } else {
            0.0
        };
        // Sympathetic micro-buzz even on gentle positive half-cycles.
        let drive = slap + 0.12 * head_signal.abs() * self.spec.snap;
        let env = self.follower.tick(drive);

        self.clock = (self.clock + 1) & 31;
        if self.clock == 0 && env < 1e-6 {
            self.follower.settle(1e-6);
            self.coils.settle(1e-13);
            for b in &mut self.band {
                b.settle();
            }
            for h in &mut self.hp {
                h.settle();
            }
        }

        if env <= 1e-7 && !self.coils.awake() {
            return ((0.0, 0.0), 1.0);
        }

        let (cl, cr) = self.coils.tick(slap * 0.08);
        let nl = self.noise[0].next();
        let nr = self.noise[1].next();
        let bl = self.band[0].tick(nl);
        let br = self.band[1].tick(nr);
        let hl = self.hp[0].tick(nl).high;
        let hr = self.hp[1].tick(nr).high;
        let gain = env * self.amount;
        let l = gain * (0.68 * bl.band + 0.32 * hl) + self.amount * cl;
        let r = gain * (0.68 * br.band + 0.32 * hr) + self.amount * cr;
        // Passive wire-bed damping factor (>= 1.0) applied to the resonant head on contact.
        let head_loss = 1.0 + 0.45 * self.amount * slap;
        ((l, r), head_loss)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> WiresSpec {
        WiresSpec {
            clearance: 0.01,
            snap: 1.8,
            release_s: 0.12,
            band_hz: 3_400.0,
            band_q: 0.85,
            high_hz: 1_800.0,
            seed: 42,
        }
    }

    #[test]
    fn thrown_off_wires_stay_silent() {
        let mut w = Wires::new(spec());
        w.prepare(48_000.0);
        w.set_voicing(0.0, 1.0);
        for _ in 0..256 {
            let ((l, r), loss) = w.tick(-0.8);
            assert_eq!((l, r, loss), (0.0, 0.0, 1.0));
        }
        assert!(!w.awake());
    }

    #[test]
    fn head_excursion_triggers_rattle_and_sleeps_cleanly() {
        let mut w = Wires::new(spec());
        w.prepare(48_000.0);
        let mut peak = 0.0f32;
        for n in 0..1_200 {
            let head = -0.5 * (-n as f32 / 300.0).exp() * (0.08 * n as f32).sin();
            let ((l, r), _) = w.tick(head);
            peak = peak.max(l.abs()).max(r.abs());
        }
        assert!(peak > 0.05, "wires rattled: {peak}");
        for _ in 0..72_000 {
            w.tick(0.0);
        }
        assert!(!w.awake());
    }
}
