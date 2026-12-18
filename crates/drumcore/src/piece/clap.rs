//! Handclap / ensemble snap: White-Box physical cupped-palm Helmholtz air
//! cavity resonator (`ModeBank<6>`) driven by staggered multi-hand `Contact`
//! impulses + White-Box `BurstClap` RC burst circuit + Gray-Box
//! Wiener–Hammerstein + Black-Box MLE `NeuralResidual`.

use crate::circuit::{BurstClap, BurstClapSpec};
use crate::fitted;
use crate::gray::GrayStage;
use crate::learned::NeuralResidual;
use crate::piece::{apply_pan, scatter, Piece, Voicing};
use crate::prim::{Contact, Mode, ModeBank};
use samplecore::{bipolar, stream, Hit};

#[derive(Clone, Debug)]
pub struct Clap {
    palms: ModeBank<6>,
    contacts: [Contact; 3],
    delays: [u32; 3],
    pending_amp: f32,
    pending_tau: f32,
    age: u32,
    fired: [bool; 3],
    circuit: BurstClap,
    gray: GrayStage,
    neural: NeuralResidual,
    voicing: Voicing,
    sample_rate: f32,
    clock: u32,
}

impl Default for Clap {
    fn default() -> Self {
        Self::new()
    }
}

impl Clap {
    pub fn new() -> Self {
        let wb = fitted::CLAP.white;
        let circuit = BurstClap::new(BurstClapSpec {
            spacing_s: 0.0105,
            burst_t60: 0.015,
            tail_t60: wb.t60_s.clamp(0.10, 0.35),
            tail_level: 0.30,
            band_hz: wb.f0_hz.clamp(950.0, 1_450.0),
            band_q: 1.85,
            crack_hz: 2_850.0,
            seed: 0xC1A7,
        });
        let mut c = Self {
            palms: ModeBank::default(),
            contacts: [Contact::default(); 3],
            delays: [0; 3],
            pending_amp: 0.0,
            pending_tau: 0.00035,
            age: 0,
            fired: [true; 3],
            circuit,
            gray: GrayStage::new(fitted::CLAP.gray),
            neural: NeuralResidual::new(fitted::CLAP.black),
            voicing: Voicing::default(),
            sample_rate: 48_000.0,
            clock: 0,
        };
        c.build_palms();
        c
    }

    fn build_palms(&mut self) {
        let f0 = fitted::CLAP.white.f0_hz.clamp(900.0, 1_500.0) * self.voicing.tune;
        let d = self.voicing.decay;
        // Cupped-hand Helmholtz air cavity (~1.1 kHz) + flesh/finger slap resonances
        let modes = [
            Mode { hz: f0 * 0.76, t60: 0.028 * d, left: 0.55, right: 0.45 },
            Mode { hz: f0, t60: 0.036 * d, left: 0.85, right: 0.80 },
            Mode { hz: f0 * 1.38, t60: 0.025 * d, left: 0.60, right: -0.58 },
            Mode { hz: f0 * 2.12, t60: 0.018 * d, left: 0.45, right: 0.50 },
            Mode { hz: f0 * 3.05, t60: 0.013 * d, left: 0.32, right: -0.34 },
            Mode { hz: f0 * 4.40, t60: 0.009 * d, left: 0.22, right: 0.20 },
        ];
        self.palms.set_modes(&modes);
        self.palms.set_drive(&[0.7, 1.0, 0.85, 0.75, 0.6, 0.45]);
    }
}

impl Piece for Clap {
    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.palms.prepare(sample_rate);
        self.circuit.prepare(sample_rate);
        self.gray.prepare(sample_rate);
        self.neural.prepare(sample_rate);
        self.build_palms();
        self.reset();
    }

    fn reset(&mut self) {
        self.palms.reset();
        for ct in &mut self.contacts {
            ct.reset();
        }
        self.fired = [true; 3];
        self.age = 0;
        self.circuit.reset();
        self.gray.reset();
        self.neural.reset();
        self.clock = 0;
    }

    fn set_voicing(&mut self, v: Voicing) {
        let changed = (v.tune - self.voicing.tune).abs() > 1e-5 || (v.decay - self.voicing.decay).abs() > 1e-5;
        self.voicing = v;
        if changed {
            self.build_palms();
        }
        self.circuit.set_tuning(v.tune, v.decay);
        self.gray.set_punch(v.gray_punch);
        self.neural.set_amount(v.black_neural);
    }

    fn strike(&mut self, hit: Hit) {
        let v = hit.velocity.clamp(0.01, 1.0);
        let (_r_jit, _theta, rr_a, rr_b, f_jit) = scatter(hit.seed, self.voicing.variation);
        let area = self.gray.velocity_gain(v) * f_jit;
        let spread = 0.55 + 1.05 * self.voicing.character;

        // Three staggered physical hand slaps (0 ms, ~7-12 ms, ~15-24 ms)
        let step = 0.0085 * spread * self.sample_rate;
        self.delays = [
            0,
            (step * (1.0 + 0.25 * bipolar(stream(hit.seed, 11)))).max(16.0) as u32,
            (2.0 * step * (1.0 + 0.25 * bipolar(stream(hit.seed, 22)))).max(32.0) as u32,
        ];
        self.pending_amp = area;
        self.pending_tau = 0.00032;
        self.age = 0;
        self.fired = [false; 3];

        // In clap, even acoustic mode uses some filtered air burst from BurstClap for diffuse palm air
        self.circuit.strike(area, hit.seed, spread);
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
        for i in 0..3 {
            if !self.fired[i] && self.age >= self.delays[i] {
                let w = [0.82, 0.95, 1.0][i];
                self.contacts[i].strike(self.pending_tau, self.pending_amp * w, self.sample_rate);
                self.fired[i] = true;
            }
        }
        self.age = self.age.saturating_add(1);

        let f = self.contacts[0].tick() + self.contacts[1].tick() + self.contacts[2].tick();
        let (pl, pr) = self.palms.tick(f);
        let (cl, cr) = self.circuit.tick();

        let cmix = (0.35 + 0.65 * self.voicing.circuit_mix).clamp(0.0, 1.0);
        let wb_l = (1.0 - cmix) * (pl * 1.8) + cmix * cl;
        let wb_r = (1.0 - cmix) * (pr * 1.8) + cmix * cr;

        let (gb_l, gb_r) = self.gray.tick(wb_l, wb_r);
        let (nn_l, nn_r) = self.neural.tick();

        self.clock = (self.clock + 1) & 31;
        if self.clock == 0 {
            if self.fired == [true; 3] && !self.contacts.iter().any(Contact::active) {
                self.palms.settle(1e-13);
            }
            if !self.palms.awake() && !self.circuit.awake() && !self.neural.awake() {
                self.gray.settle();
            }
        }
        apply_pan(gb_l + 0.28 * nn_l, gb_r + 0.28 * nn_r, self.voicing.pan, self.voicing.gain)
    }

    fn awake(&self) -> bool {
        self.fired != [true; 3]
            || self.contacts.iter().any(Contact::active)
            || self.palms.awake()
            || self.circuit.awake()
            || self.neural.awake()
    }
}
