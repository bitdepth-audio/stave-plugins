//! Kick drum: White-Box physical batter + resonant/air-port `Membrane` & felt/plastic
//! beater `Contact` + White-Box `BridgedT` sub-bass circuit + Gray-Box
//! Wiener–Hammerstein compression/radiation + Black-Box MLE `NeuralResidual`.

use crate::body::{Extra, Membrane, MembraneSpec};
use crate::circuit::{BridgedT, BridgedTSpec};
use crate::fitted;
use crate::gray::GrayStage;
use crate::learned::NeuralResidual;
use crate::piece::{apply_pan, scatter, Piece, Voicing};
use crate::prim::{contact, Contact, Svf};
use samplecore::Hit;

#[derive(Clone, Debug)]
pub struct Kick {
    head: Membrane,
    click_contact: Contact,
    click_bp: Svf,
    circuit: BridgedT,
    gray: GrayStage,
    neural: NeuralResidual,
    voicing: Voicing,
    click_gain: f32,
    sample_rate: f32,
    clock: u32,
}

impl Default for Kick {
    fn default() -> Self {
        Self::new()
    }
}

impl Kick {
    pub fn new() -> Self {
        let wb = fitted::KICK.white;
        let head = Membrane::new(MembraneSpec {
            fundamental: wb.f0_hz,
            modes: 12,
            stretch: 0.84, // Heavy air-loading of 22" bass drum shell
            t60: wb.t60_s,
            damping: wb.damping,
            radiation: wb.radiation,
            tension: 0.85,
            glide_max: wb.glide_max.max(0.18),
            spread: 0.22,
            extras: [
                // Ported resonant front head & Helmholtz air cavity mode
                Some(Extra { ratio: 0.94, t60: 1.15, drive: 0.55, level: 0.65 }),
                // Maple shell hoop resonance
                Some(Extra { ratio: 2.35, t60: 0.28, drive: 0.30, level: 0.22 }),
                None,
                None,
            ],
        });
        let circuit = BridgedT::new(BridgedTSpec {
            hz: wb.f0_hz * 0.96,
            t60: (wb.t60_s * 1.25).clamp(0.28, 0.85),
            sweep_ratio: 2.4,
            sweep_tau_s: 0.016,
            pulse_s: 0.00075,
            click: 0.22,
            drive: 1.45,
        });
        Self {
            head,
            click_contact: Contact::default(),
            click_bp: Svf::default(),
            circuit,
            gray: GrayStage::new(fitted::KICK.gray),
            neural: NeuralResidual::new(fitted::KICK.black),
            voicing: Voicing::default(),
            click_gain: 0.25,
            sample_rate: 48_000.0,
            clock: 0,
        }
    }

    #[inline]
    pub fn fundamental_hz(&self) -> f32 {
        fitted::KICK.white.f0_hz * self.voicing.tune
    }
}

impl Piece for Kick {
    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.head.prepare(sample_rate);
        self.click_bp.set(3_100.0, 1.25, sample_rate);
        self.circuit.prepare(sample_rate);
        self.gray.prepare(sample_rate);
        self.neural.prepare(sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        self.head.reset();
        self.click_contact.reset();
        self.click_bp.reset();
        self.circuit.reset();
        self.gray.reset();
        self.neural.reset();
        self.clock = 0;
    }

    fn set_voicing(&mut self, v: Voicing) {
        self.voicing = v;
        self.head.set_tuning(v.tune, v.decay);
        self.circuit.set_tuning(v.tune, v.decay);
        self.gray.set_punch(v.gray_punch);
        self.neural.set_amount(v.black_neural);
    }

    fn strike(&mut self, hit: Hit) {
        let v = hit.velocity.clamp(0.01, 1.0);
        let (r_jit, theta, rr_a, rr_b, f_jit) = scatter(hit.seed, self.voicing.variation);
        let spd = contact::speed(v) * f_jit;
        let tau = contact::contact_time(fitted::KICK.white.contact_tau_s.max(0.0009), spd);
        let area = self.gray.velocity_gain(v) * f_jit * 1.15;
        // Centre beater strike (radius ~0.12) drives deep axisymmetric (0, n) modes.
        let r = (0.12 + 0.35 * hit.position + r_jit).clamp(0.03, 0.65);
        self.head.strike(r, theta, area, tau);

        // Beater slap transient (character = felt 0 -> wood/plastic beater 1)
        let beater_sharp = 0.00028 + 0.00045 * (1.0 - self.voicing.character);
        self.click_contact.strike(beater_sharp, area * (0.25 + 0.75 * self.voicing.character), self.sample_rate);
        self.click_gain = 0.14 + 0.34 * self.voicing.character;

        if self.voicing.circuit_mix > 1e-4 {
            self.circuit.strike(area);
        }
        self.gray.on_strike(v);
        self.neural.strike([
            v,
            hit.position,
            self.voicing.tune.max(0.25).log2(),
            self.voicing.circuit_mix,
            rr_a,
            rr_b,
        ]);
    }

    #[inline]
    fn tick(&mut self) -> (f32, f32) {
        if !self.awake() {
            return (0.0, 0.0);
        }
        let cmix = self.voicing.circuit_mix.clamp(0.0, 1.0);
        let (hl, hr) = if cmix < 0.999 { self.head.tick() } else { (0.0, 0.0) };
        let beater = if self.click_contact.active() {
            self.click_bp.tick(self.click_contact.tick()).band * self.click_gain
        } else {
            0.0
        };
        let phys_l = hl * 1.65 + beater;
        let phys_r = hr * 1.65 + beater;

        let cir = if cmix > 1e-4 { self.circuit.tick() * 0.92 } else { 0.0 };
        let wb_l = (1.0 - cmix) * phys_l + cmix * cir;
        let wb_r = (1.0 - cmix) * phys_r + cmix * cir;

        let (gb_l, gb_r) = self.gray.tick(wb_l, wb_r);
        let (nn_l, nn_r) = self.neural.tick();

        self.clock = (self.clock + 1) & 31;
        if self.clock == 0 && !self.head.awake() && !self.circuit.awake() && !self.neural.awake() {
            self.click_bp.settle();
            self.gray.settle();
        }
        apply_pan(gb_l + 0.24 * nn_l, gb_r + 0.24 * nn_r, self.voicing.pan, self.voicing.gain)
    }

    fn awake(&self) -> bool {
        self.head.awake() || self.click_contact.active() || self.circuit.awake() || self.neural.awake()
    }
}
