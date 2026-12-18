//! Cross-stick / rim click / woodblock: Euler–Bernoulli free-bar & shell-hoop
//! modal resonator (`ModeBank<10>`) struck by a hard maple stick `Contact`,
//! morphable with a dual-pitched `BridgedT` analogue rim/cowbell circuit, plus
//! Gray-Box Wiener–Hammerstein and Black-Box MLE `NeuralResidual`.

use crate::circuit::{BridgedT, BridgedTSpec};
use crate::fitted;
use crate::gray::GrayStage;
use crate::learned::NeuralResidual;
use crate::piece::{apply_pan, scatter, Piece, Voicing};
use crate::prim::{contact, Contact, Mode, ModeBank};
use samplecore::Hit;

/// Euler–Bernoulli free-bar + die-cast hoop modal frequency ratios.
const RATIOS: [f32; 10] = [1.0, 1.48, 2.14, 2.756, 3.42, 4.18, 5.404, 6.72, 8.15, 9.82];

#[derive(Clone, Debug)]
pub struct Sidestick {
    bar: ModeBank<10>,
    contact: Contact,
    circuit_lo: BridgedT,
    circuit_hi: BridgedT,
    gray: GrayStage,
    neural: NeuralResidual,
    voicing: Voicing,
    sample_rate: f32,
    clock: u32,
}

impl Default for Sidestick {
    fn default() -> Self {
        Self::new()
    }
}

impl Sidestick {
    pub fn new() -> Self {
        let wb = fitted::SIDESTICK.white;
        let circuit_lo = BridgedT::new(BridgedTSpec {
            hz: 540.0,
            t60: 0.055,
            sweep_ratio: 0.12,
            sweep_tau_s: 0.003,
            pulse_s: 0.00035,
            click: 0.35,
            drive: 1.55,
        });
        let circuit_hi = BridgedT::new(BridgedTSpec {
            hz: 805.0,
            t60: 0.045,
            sweep_ratio: 0.10,
            sweep_tau_s: 0.003,
            pulse_s: 0.00030,
            click: 0.25,
            drive: 1.45,
        });
        let mut s = Self {
            bar: ModeBank::default(),
            contact: Contact::default(),
            circuit_lo,
            circuit_hi,
            gray: GrayStage::new(fitted::SIDESTICK.gray),
            neural: NeuralResidual::new(fitted::SIDESTICK.black),
            voicing: Voicing::default(),
            sample_rate: 48_000.0,
            clock: 0,
        };
        let _ = wb;
        s.rebuild();
        s
    }

    fn rebuild(&mut self) {
        let wb = fitted::SIDESTICK.white;
        let f0 = wb.f0_hz.clamp(310.0, 680.0) * self.voicing.tune;
        let t0 = (wb.t60_s * 0.45).clamp(0.035, 0.16) * self.voicing.decay;
        let mut modes = [Mode::SILENT; 10];
        for (k, &r) in RATIOS.iter().enumerate() {
            let w = r.powf(-0.65);
            let side = if k % 2 == 0 { 1.08 } else { 0.92 };
            modes[k] = Mode {
                hz: f0 * r,
                t60: t0 / r.powf(0.82),
                left: w * side,
                right: w * (2.0 - side),
            };
        }
        self.bar.set_modes(&modes);
    }
}

impl Piece for Sidestick {
    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.bar.prepare(sample_rate);
        self.circuit_lo.prepare(sample_rate);
        self.circuit_hi.prepare(sample_rate);
        self.gray.prepare(sample_rate);
        self.neural.prepare(sample_rate);
        self.rebuild();
        self.reset();
    }

    fn reset(&mut self) {
        self.bar.reset();
        self.contact.reset();
        self.circuit_lo.reset();
        self.circuit_hi.reset();
        self.gray.reset();
        self.neural.reset();
        self.clock = 0;
    }

    fn set_voicing(&mut self, v: Voicing) {
        let changed = (v.tune - self.voicing.tune).abs() > 1e-5 || (v.decay - self.voicing.decay).abs() > 1e-5;
        self.voicing = v;
        if changed {
            self.rebuild();
        }
        self.circuit_lo.set_tuning(v.tune, v.decay);
        self.circuit_hi.set_tuning(v.tune * (0.95 + 0.25 * v.character), v.decay);
        self.gray.set_punch(v.gray_punch);
        self.neural.set_amount(v.black_neural);
    }

    fn strike(&mut self, hit: Hit) {
        let v = hit.velocity.clamp(0.01, 1.0);
        let (r_jit, _theta, rr_a, rr_b, f_jit) = scatter(hit.seed, self.voicing.variation);
        let spd = contact::speed(v) * f_jit;
        // Hard wood-on-rim impact is crisp (~0.25 ms)
        let tau = contact::contact_time(0.00026 * (1.3 - 0.5 * self.voicing.character), spd);
        let area = self.gray.velocity_gain(v) * f_jit * 0.95;

        let pos = (0.35 + 0.4 * hit.position + r_jit).clamp(0.08, 0.90);
        let mut drive = [0.0f32; 10];
        for (k, d) in drive.iter_mut().enumerate() {
            *d = ((k as f32 + 1.0) * core::f32::consts::PI * pos).sin().abs().max(0.18);
        }
        self.bar.set_drive(&drive);
        self.contact.strike(tau, area, self.sample_rate);

        if self.voicing.circuit_mix > 1e-4 {
            self.circuit_lo.strike(area);
            self.circuit_hi.strike(area * (0.55 + 0.45 * self.voicing.character));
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
        let (mut pl, mut pr) = (0.0, 0.0);
        if cmix < 0.999 {
            let f = self.contact.tick();
            let (bl, br) = self.bar.tick(f);
            pl = bl * 1.6;
            pr = br * 1.6;
        }
        let cir = if cmix > 1e-4 {
            (0.62 * self.circuit_lo.tick() + 0.48 * self.circuit_hi.tick()) * 0.85
        } else {
            0.0
        };
        let wb_l = (1.0 - cmix) * pl + cmix * cir;
        let wb_r = (1.0 - cmix) * pr + cmix * cir;

        let (gb_l, gb_r) = self.gray.tick(wb_l, wb_r);
        let (nn_l, nn_r) = self.neural.tick();

        self.clock = (self.clock + 1) & 31;
        if self.clock == 0 {
            if !self.contact.active() {
                self.bar.settle(1e-13);
            }
            if !self.bar.awake() && !self.circuit_lo.awake() && !self.neural.awake() {
                self.gray.settle();
            }
        }
        apply_pan(gb_l + 0.25 * nn_l, gb_r + 0.25 * nn_r, self.voicing.pan, self.voicing.gain)
    }

    fn awake(&self) -> bool {
        self.bar.awake()
            || self.contact.active()
            || self.circuit_lo.awake()
            || self.circuit_hi.awake()
            || self.neural.awake()
    }
}
