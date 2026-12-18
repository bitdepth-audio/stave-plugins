//! Hi-hat: two coupled `Cymbal` plates (heavier bottom + lighter top) with
//! inter-plate sizzle collision, continuous CC4 pedal openness (`0 = tight`
//! through `1 = wide open`), pedal chick strike, choke group damping,
//! White-Box `SixOscMetal` CMOS circuit morph, Gray-Box Wiener–Hammerstein,
//! and Black-Box MLE `NeuralResidual`.

use crate::body::{Cymbal, CymbalSpec};
use crate::circuit::{SixOscMetal, SixOscSpec};
use crate::fitted;
use crate::gray::GrayStage;
use crate::learned::NeuralResidual;
use crate::piece::{apply_pan, hihat_art, scatter, Piece, Voicing};
use crate::prim::{contact, Noise, Svf, T60_LN};
use samplecore::Hit;

#[derive(Clone, Debug)]
pub struct HiHat {
    top: Cymbal,
    bottom: Cymbal,
    sizzle_noise: [Noise; 2],
    sizzle_hp: [Svf; 2],
    sizzle_env: f32,
    sizzle_mul: f32,
    circuit: SixOscMetal,
    gray: GrayStage,
    neural: NeuralResidual,
    voicing: Voicing,
    /// Continuous pedal openness: 0.0 (foot tight) ..= 1.0 (fully open).
    openness: f32,
    effective_open: f32,
    sample_rate: f32,
    clock: u32,
}

impl Default for HiHat {
    fn default() -> Self {
        Self::new()
    }
}

impl HiHat {
    pub fn new() -> Self {
        let wb_open = fitted::HIHAT_OPEN.white;
        let top = Cymbal::new(CymbalSpec {
            low: 680.0,
            high: 16_200.0,
            modes: 36,
            density: 0.52,
            t60: wb_open.t60_s.clamp(0.75, 2.2),
            t60_high: 0.42,
            tilt: -0.58, // Acoustic plate dipole cancellation rolls off lows, boosts 4-15 kHz
            spread: 0.36,
            cascade: 0.018,
            cascade_max: 1.10,
            shimmer_hz: 9_200.0,
            shimmer_q: 0.80,
            swell: 0.006,
            fade: 0.14,
            seed: 0x4A71,
        });
        // Heavier bottom cymbal sits ~14% higher in fundamental and rings slightly drier.
        let bottom = Cymbal::new(CymbalSpec {
            low: 780.0,
            high: 15_400.0,
            modes: 28,
            density: 0.55,
            t60: wb_open.t60_s.clamp(0.65, 1.8),
            t60_high: 0.34,
            tilt: -0.52,
            spread: 0.32,
            cascade: 0.014,
            cascade_max: 0.85,
            shimmer_hz: 8_400.0,
            shimmer_q: 0.90,
            swell: 0.005,
            fade: 0.11,
            seed: 0x4A72,
        });
        let circuit = SixOscMetal::new(SixOscSpec {
            pitch_scale: 1.0,
            band1_hz: 3_650.0,
            band1_q: 1.65,
            band2_hz: 8_200.0,
            band2_q: 1.25,
            fast_t60: 0.042,
            tail_t60: 0.58,
            tail_mix: 0.55,
        });
        Self {
            top,
            bottom,
            sizzle_noise: [Noise::new(0xC41C), Noise::new(0xC42D)],
            sizzle_hp: [Svf::default(); 2],
            sizzle_env: 0.0,
            sizzle_mul: 0.98,
            circuit,
            gray: GrayStage::new(fitted::HIHAT_CLOSED.gray),
            neural: NeuralResidual::new(fitted::HIHAT_CLOSED.black),
            voicing: Voicing::default(),
            openness: 0.08,
            effective_open: 0.08,
            sample_rate: 48_000.0,
            clock: 0,
        }
    }

    /// Set continuous hi-hat pedal openness (`0.0` = tight closed, `1.0` = fully open).
    /// Closing the pedal while an open hat is ringing damps both plates in real time!
    pub fn set_pedal_openness(&mut self, openness: f32) {
        self.openness = openness.clamp(0.0, 1.0);
        self.apply_openness(self.openness);
    }

    pub fn pedal_openness(&self) -> f32 {
        self.openness
    }

    fn apply_openness(&mut self, open: f32) {
        self.effective_open = open.clamp(0.0, 1.0);
        // Closed foot presses the plates together -> 18x modal damping loss; open -> 1x.
        let loss = 1.0 + 18.0 * (1.0 - self.effective_open).powi(2);
        self.top.set_loss(loss);
        self.bottom.set_loss(loss * 1.15);
        self.circuit.set_loss(loss * 0.75);
        let sizzle_t60 = 0.024 + 0.34 * self.effective_open * self.voicing.decay;
        self.sizzle_mul = (-T60_LN / (sizzle_t60 * self.sample_rate.max(8_000.0))).exp();
    }
}

impl Piece for HiHat {
    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.top.prepare(sample_rate);
        self.bottom.prepare(sample_rate);
        for hp in &mut self.sizzle_hp {
            hp.set(6_400.0, 0.8, sample_rate);
        }
        self.circuit.prepare(sample_rate);
        self.gray.prepare(sample_rate);
        self.neural.prepare(sample_rate);
        self.apply_openness(self.openness);
        self.reset();
    }

    fn reset(&mut self) {
        self.top.reset();
        self.bottom.reset();
        for n in &mut self.sizzle_noise {
            n.reset();
        }
        for hp in &mut self.sizzle_hp {
            hp.reset();
        }
        self.sizzle_env = 0.0;
        self.circuit.reset();
        self.gray.reset();
        self.neural.reset();
        self.clock = 0;
    }

    fn set_voicing(&mut self, v: Voicing) {
        self.voicing = v;
        let bright = 0.75 + 0.65 * v.character;
        self.top.set_tuning(v.tune, v.decay, bright);
        self.bottom.set_tuning(v.tune, v.decay, bright);
        self.circuit.set_tuning(v.tune, v.decay);
        self.apply_openness(self.effective_open);
        self.gray.set_punch(v.gray_punch);
        self.neural.set_amount(v.black_neural);
    }

    fn strike(&mut self, hit: Hit) {
        let v = hit.velocity.clamp(0.01, 1.0);
        let (_r_jit, _theta, rr_a, rr_b, f_jit) = scatter(hit.seed, self.voicing.variation);
        let spd = contact::speed(v) * f_jit;

        let (art_open, edge, tau_base) = match hit.articulation {
            hihat_art::TIGHT => (0.01, -0.5, 0.00009),
            hihat_art::CLOSED => (self.openness.min(0.12), -0.35, 0.00010),
            hihat_art::HALF => (0.45, -0.10, 0.00012),
            hihat_art::OPEN => (0.95, 0.05, 0.00013),
            hihat_art::PEDAL => (0.03, 0.25, 0.00016),
            hihat_art::SHANK => (self.openness.max(0.20), 0.15, 0.00014),
            _ => (self.openness, -0.2, 0.00011),
        };
        self.apply_openness(art_open);

        let tau = contact::contact_time(tau_base, spd);
        let area = self.gray.velocity_gain(v) * f_jit * 0.95;
        self.top.strike(area, tau, edge + 0.4 * hit.position, hit.seed, self.voicing.variation);
        self.bottom.strike(
            area * (if hit.articulation == hihat_art::PEDAL { 0.85 } else { 0.42 }),
            tau * 1.15,
            edge,
            hit.seed ^ 0x99,
            self.voicing.variation,
        );
        // Semi-open hats sizzle as the top and bottom edges chatter against each other.
        let chatter = 1.0 - (2.0 * self.effective_open - 0.85).abs().min(1.0) * 0.5;
        self.sizzle_env = (self.sizzle_env * 0.35 + area * (0.35 + 0.55 * self.voicing.character) * chatter).min(1.4);

        if self.voicing.circuit_mix > 1e-4 {
            self.circuit.strike(area);
        }
        self.gray.on_strike(v);
        self.neural.strike([
            v,
            self.effective_open,
            self.voicing.tune.max(0.25).log2(),
            self.voicing.circuit_mix,
            rr_a,
            rr_b,
        ]);
    }

    fn choke(&mut self) {
        self.apply_openness(0.0);
        self.sizzle_env *= 0.15;
    }

    #[inline]
    fn tick(&mut self) -> (f32, f32) {
        if !self.awake() {
            return (0.0, 0.0);
        }
        let cmix = self.voicing.circuit_mix.clamp(0.0, 1.0);
        let (mut pl, mut pr) = (0.0, 0.0);
        if cmix < 0.999 {
            let shimmer_g = 0.45 + 0.75 * self.effective_open;
            let (tl, tr) = self.top.tick_with(0.0, shimmer_g);
            let (bl, br) = self.bottom.tick_with(0.0, shimmer_g * 0.7);
            let sz_l = self.sizzle_hp[0].tick(self.sizzle_noise[0].next()).high * self.sizzle_env;
            let sz_r = self.sizzle_hp[1].tick(self.sizzle_noise[1].next()).high * self.sizzle_env;
            self.sizzle_env *= self.sizzle_mul;
            if self.sizzle_env < 1e-6 {
                self.sizzle_env = 0.0;
            }
            pl = (tl + 0.65 * bl) * 0.85 + 0.48 * sz_l;
            pr = (tr + 0.65 * br) * 0.85 + 0.48 * sz_r;
        }
        let cir = if cmix > 1e-4 { self.circuit.tick() * 0.85 } else { 0.0 };
        let wb_l = (1.0 - cmix) * pl + cmix * cir;
        let wb_r = (1.0 - cmix) * pr + cmix * cir;

        let (gb_l, gb_r) = self.gray.tick(wb_l, wb_r);
        let (nn_l, nn_r) = self.neural.tick();

        self.clock = (self.clock + 1) & 31;
        if self.clock == 0 && !self.top.awake() && !self.bottom.awake() && !self.circuit.awake() && !self.neural.awake() {
            for hp in &mut self.sizzle_hp {
                hp.settle();
            }
            self.gray.settle();
        }
        apply_pan(gb_l + 0.25 * nn_l, gb_r + 0.25 * nn_r, self.voicing.pan, self.voicing.gain)
    }

    fn awake(&self) -> bool {
        self.top.awake()
            || self.bottom.awake()
            || self.sizzle_env > 1e-6
            || self.circuit.awake()
            || self.neural.awake()
    }
}
