//! Ride cymbal: heavy bronze `Cymbal` plate + dedicated spun-bell `ModeBank<6>`
//! ping cluster (bow, bell, and edge crash-ride articulations) + `SixOscMetal`
//! circuit morph + Gray-Box Wiener–Hammerstein + Black-Box MLE `NeuralResidual`.

use crate::body::{Cymbal, CymbalSpec};
use crate::circuit::{SixOscMetal, SixOscSpec};
use crate::fitted;
use crate::gray::GrayStage;
use crate::learned::NeuralResidual;
use crate::piece::{apply_pan, ride_art, scatter, Piece, Voicing};
use crate::prim::{contact, Mode, ModeBank};
use samplecore::Hit;

const BELL_RATIOS: [f32; 6] = [1.0, 1.54, 2.29, 3.11, 4.07, 5.26];

#[derive(Clone, Debug)]
pub struct Ride {
    plate: Cymbal,
    bell: ModeBank<6>,
    circuit: SixOscMetal,
    gray: GrayStage,
    neural: NeuralResidual,
    voicing: Voicing,
    sample_rate: f32,
    clock: u32,
}

impl Default for Ride {
    fn default() -> Self {
        Self::new()
    }
}

impl Ride {
    pub fn new() -> Self {
        let wb = fitted::RIDE.white;
        let plate = Cymbal::new(CymbalSpec {
            low: wb.f0_hz.clamp(380.0, 560.0),
            high: 14_800.0,
            modes: 44,
            density: 0.56,
            t60: wb.t60_s.clamp(1.6, 3.8),
            t60_high: 0.82,
            tilt: -0.45,
            spread: 0.44,
            cascade: 0.008,
            cascade_max: 0.75,
            shimmer_hz: 7_600.0,
            shimmer_q: 0.80,
            swell: 0.028,
            fade: 0.28,
            seed: 0x21DE,
        });
        let circuit = SixOscMetal::new(SixOscSpec {
            pitch_scale: 0.88,
            band1_hz: 2_950.0,
            band1_q: 2.1,
            band2_hz: 6_900.0,
            band2_q: 1.4,
            fast_t60: 0.08,
            tail_t60: 1.45,
            tail_mix: 0.75,
        });
        let mut r = Self {
            plate,
            bell: ModeBank::default(),
            circuit,
            gray: GrayStage::new(fitted::RIDE.gray),
            neural: NeuralResidual::new(fitted::RIDE.black),
            voicing: Voicing::default(),
            sample_rate: 48_000.0,
            clock: 0,
        };
        r.build_bell();
        r
    }

    fn build_bell(&mut self) {
        let f_bell = 1_180.0 * self.voicing.tune;
        let d = self.voicing.decay;
        let mut modes = [Mode::SILENT; 6];
        for (k, &ratio) in BELL_RATIOS.iter().enumerate() {
            let w = ratio.powf(-0.55);
            modes[k] = Mode {
                hz: f_bell * ratio,
                t60: (1.55 * d) / ratio.powf(0.45),
                left: w * 0.95,
                right: w * 1.05,
            };
        }
        self.bell.set_modes(&modes);
        self.bell.set_drive(&[1.0, 0.82, 0.68, 0.52, 0.40, 0.28]);
    }
}

impl Piece for Ride {
    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.plate.prepare(sample_rate);
        self.bell.prepare(sample_rate);
        self.circuit.prepare(sample_rate);
        self.gray.prepare(sample_rate);
        self.neural.prepare(sample_rate);
        self.build_bell();
        self.reset();
    }

    fn reset(&mut self) {
        self.plate.reset();
        self.bell.reset();
        self.circuit.reset();
        self.gray.reset();
        self.neural.reset();
        self.clock = 0;
    }

    fn set_voicing(&mut self, v: Voicing) {
        let changed = (v.tune - self.voicing.tune).abs() > 1e-5 || (v.decay - self.voicing.decay).abs() > 1e-5;
        self.voicing = v;
        self.plate.set_tuning(v.tune, v.decay, 0.75 + 0.6 * v.character);
        self.plate.set_loss(1.0);
        if changed {
            self.build_bell();
        }
        self.circuit.set_tuning(v.tune, v.decay);
        self.circuit.set_loss(1.0);
        self.gray.set_punch(v.gray_punch);
        self.neural.set_amount(v.black_neural);
    }

    fn strike(&mut self, hit: Hit) {
        let v = hit.velocity.clamp(0.01, 1.0);
        let (_r_jit, _theta, rr_a, rr_b, f_jit) = scatter(hit.seed, self.voicing.variation);
        let spd = contact::speed(v) * f_jit;
        let area = self.gray.velocity_gain(v) * f_jit * 0.92;

        self.plate.set_loss(1.0);
        self.bell.set_loss(1.0);
        let (edge, tau_s, bell_gain) = match hit.articulation {
            ride_art::BELL => (-0.65, 0.00009, 0.55 + 0.35 * self.voicing.character),
            ride_art::EDGE => (0.35, 0.00016, 0.08),
            _ => (-0.30 + 0.35 * hit.position, 0.00011, 0.16 + 0.20 * self.voicing.character),
        };
        let tau = contact::contact_time(tau_s, spd);
        self.plate.strike(area, tau, edge, hit.seed, self.voicing.variation);
        let _ = self.bell.tick(area * bell_gain * 0.22);

        if self.voicing.circuit_mix > 1e-4 {
            self.circuit.set_loss(1.0);
            self.circuit.strike(area);
        }
        self.gray.on_strike(v);
        self.neural.strike([
            v,
            if hit.articulation == ride_art::BELL { 0.0 } else { 0.45 + 0.5 * hit.position },
            self.voicing.tune.max(0.25).log2(),
            self.voicing.circuit_mix,
            rr_a,
            rr_b,
        ]);
    }

    fn choke(&mut self) {
        self.plate.set_loss(22.0);
        self.bell.set_loss(22.0);
        self.circuit.set_loss(22.0);
    }

    #[inline]
    fn tick(&mut self) -> (f32, f32) {
        if !self.awake() {
            return (0.0, 0.0);
        }
        let cmix = self.voicing.circuit_mix.clamp(0.0, 1.0);
        let (mut pl, mut pr) = (0.0, 0.0);
        if cmix < 0.999 {
            let (cl, cr) = self.plate.tick();
            let (bl, br) = self.bell.tick(0.0);
            pl = cl * 0.18 + bl * 0.45;
            pr = cr * 0.18 + br * 0.45;
        }
        let cir = if cmix > 1e-4 { self.circuit.tick() * 0.85 } else { 0.0 };
        let wb_l = (1.0 - cmix) * pl + cmix * cir;
        let wb_r = (1.0 - cmix) * pr + cmix * cir;

        let (gb_l, gb_r) = self.gray.tick(wb_l, wb_r);
        let (nn_l, nn_r) = self.neural.tick();

        self.clock = (self.clock + 1) & 31;
        if self.clock == 0 {
            self.bell.settle(1e-13);
            if !self.plate.awake() && !self.bell.awake() && !self.circuit.awake() && !self.neural.awake() {
                self.gray.settle();
            }
        }
        apply_pan(gb_l + 0.20 * nn_l, gb_r + 0.20 * nn_r, self.voicing.pan, self.voicing.gain)
    }

    fn awake(&self) -> bool {
        self.plate.awake() || self.bell.awake() || self.circuit.awake() || self.neural.awake()
    }
}
