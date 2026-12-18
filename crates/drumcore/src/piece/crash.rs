//! Crash cymbal: thin 18" plate (`Cymbal`) with strong von Kármán nonlinear
//! energy cascade blooming into wide stereo wash, hand-grab `choke()`,
//! `SixOscMetal` circuit crash morph, Gray-Box Wiener–Hammerstein, and
//! Black-Box MLE `NeuralResidual`.

use crate::body::{Cymbal, CymbalSpec};
use crate::circuit::{SixOscMetal, SixOscSpec};
use crate::fitted;
use crate::gray::GrayStage;
use crate::learned::NeuralResidual;
use crate::piece::{apply_pan, crash_art, scatter, Piece, Voicing};
use crate::prim::contact;
use samplecore::Hit;

#[derive(Clone, Debug)]
pub struct Crash {
    plate: Cymbal,
    circuit: SixOscMetal,
    gray: GrayStage,
    neural: NeuralResidual,
    voicing: Voicing,
    sample_rate: f32,
    clock: u32,
}

impl Default for Crash {
    fn default() -> Self {
        Self::new()
    }
}

impl Crash {
    pub fn new() -> Self {
        let wb = fitted::CRASH.white;
        let plate = Cymbal::new(CymbalSpec {
            low: wb.f0_hz.clamp(340.0, 520.0),
            high: 15_800.0,
            modes: 48,
            density: 0.54,
            t60: wb.t60_s.clamp(1.5, 3.6),
            t60_high: 0.72,
            tilt: -0.36,
            spread: 0.58,
            cascade: 0.022,
            cascade_max: 1.25,
            shimmer_hz: 7_800.0,
            shimmer_q: 0.72,
            swell: 0.035,
            fade: 0.34,
            seed: 0xC2A5,
        });
        let circuit = SixOscMetal::new(SixOscSpec {
            pitch_scale: 0.94,
            band1_hz: 3_200.0,
            band1_q: 1.4,
            band2_hz: 7_500.0,
            band2_q: 1.1,
            fast_t60: 0.09,
            tail_t60: 1.55,
            tail_mix: 0.82,
        });
        Self {
            plate,
            circuit,
            gray: GrayStage::new(fitted::CRASH.gray),
            neural: NeuralResidual::new(fitted::CRASH.black),
            voicing: Voicing::default(),
            sample_rate: 48_000.0,
            clock: 0,
        }
    }
}

impl Piece for Crash {
    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.plate.prepare(sample_rate);
        self.circuit.prepare(sample_rate);
        self.gray.prepare(sample_rate);
        self.neural.prepare(sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        self.plate.reset();
        self.circuit.reset();
        self.gray.reset();
        self.neural.reset();
        self.clock = 0;
    }

    fn set_voicing(&mut self, v: Voicing) {
        self.voicing = v;
        self.plate.set_tuning(v.tune, v.decay, 0.75 + 0.65 * v.character);
        self.plate.set_loss(1.0);
        self.circuit.set_tuning(v.tune, v.decay);
        self.circuit.set_loss(1.0);
        self.gray.set_punch(v.gray_punch);
        self.neural.set_amount(v.black_neural);
    }

    fn strike(&mut self, hit: Hit) {
        let v = hit.velocity.clamp(0.01, 1.0);
        let (_r_jit, _theta, rr_a, rr_b, f_jit) = scatter(hit.seed, self.voicing.variation);
        let spd = contact::speed(v) * f_jit;
        let area = self.gray.velocity_gain(v) * f_jit;

        self.plate.set_loss(1.0);
        let (edge, tau_s) = match hit.articulation {
            crash_art::BOW => (-0.25, 0.00011),
            _ => (0.25, 0.00015),
        };
        let tau = contact::contact_time(tau_s, spd);
        self.plate.strike(area, tau, edge - 0.3 * hit.position, hit.seed, self.voicing.variation);

        if self.voicing.circuit_mix > 1e-4 {
            self.circuit.set_loss(1.0);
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

    fn choke(&mut self) {
        self.plate.set_loss(24.0);
        self.circuit.set_loss(24.0);
    }

    #[inline]
    fn tick(&mut self) -> (f32, f32) {
        if !self.awake() {
            return (0.0, 0.0);
        }
        let cmix = self.voicing.circuit_mix.clamp(0.0, 1.0);
        let (pl, pr) = if cmix < 0.999 {
            let (l, r) = self.plate.tick_with(0.0, 0.8 + 0.6 * self.voicing.character);
            (l * 0.22, r * 0.22)
        } else {
            (0.0, 0.0)
        };
        let cir = if cmix > 1e-4 { self.circuit.tick() * 0.88 } else { 0.0 };
        let wb_l = (1.0 - cmix) * pl + cmix * cir;
        let wb_r = (1.0 - cmix) * pr + cmix * cir;

        let (gb_l, gb_r) = self.gray.tick(wb_l, wb_r);
        let (nn_l, nn_r) = self.neural.tick();

        self.clock = (self.clock + 1) & 31;
        if self.clock == 0 && !self.plate.awake() && !self.circuit.awake() && !self.neural.awake() {
            self.gray.settle();
        }
        apply_pan(gb_l + 0.22 * nn_l, gb_r + 0.22 * nn_r, self.voicing.pan, self.voicing.gain)
    }

    fn awake(&self) -> bool {
        self.plate.awake() || self.circuit.awake() || self.neural.awake()
    }
}
