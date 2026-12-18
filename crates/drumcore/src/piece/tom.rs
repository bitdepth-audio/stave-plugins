//! Floor and rack toms (`TomSize::{Low, Mid, High}`): dual-head `Membrane`
//! (batter head + slightly detuned resonant bottom head producing natural
//! two-head beating and pitch bend) + `BridgedT` electronic tom morph +
//! Gray-Box Wiener–Hammerstein + Black-Box MLE `NeuralResidual`.

use crate::body::{Extra, Membrane, MembraneSpec};
use crate::circuit::{BridgedT, BridgedTSpec};
use crate::fitted::{self, FittedModel};
use crate::gray::GrayStage;
use crate::learned::NeuralResidual;
use crate::piece::{apply_pan, scatter, Piece, Voicing};
use crate::prim::contact;
use samplecore::Hit;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TomSize {
    Low,
    Mid,
    High,
}

impl TomSize {
    pub fn model(self) -> &'static FittedModel {
        match self {
            Self::Low => &fitted::TOM_LOW,
            Self::Mid => &fitted::TOM_MID,
            Self::High => &fitted::TOM_HIGH,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Tom {
    size: TomSize,
    head: Membrane,
    circuit: BridgedT,
    gray: GrayStage,
    neural: NeuralResidual,
    voicing: Voicing,
    sample_rate: f32,
    clock: u32,
}

impl Tom {
    pub fn new(size: TomSize) -> Self {
        let m = size.model();
        let wb = m.white;
        let stretch = match size {
            TomSize::Low => 0.89,
            TomSize::Mid => 0.91,
            TomSize::High => 0.93,
        };
        let head = Membrane::new(MembraneSpec {
            fundamental: wb.f0_hz,
            modes: 14,
            stretch,
            t60: wb.t60_s,
            damping: wb.damping,
            radiation: wb.radiation,
            tension: 0.55,
            glide_max: wb.glide_max.max(0.10),
            spread: 0.36,
            extras: [
                // Bottom resonant head tuned a few percent above batter -> warm beating sustain
                Some(Extra { ratio: 1.045, t60: 1.08, drive: 0.52, level: 0.58 }),
                // Shell fundamental air/wood mode
                Some(Extra { ratio: 1.82, t60: 0.42, drive: 0.25, level: 0.20 }),
                None,
                None,
            ],
        });
        let circuit = BridgedT::new(BridgedTSpec {
            hz: wb.f0_hz,
            t60: (wb.t60_s * 0.9).clamp(0.18, 0.75),
            sweep_ratio: 1.15,
            sweep_tau_s: 0.022,
            pulse_s: 0.0006,
            click: 0.16,
            drive: 1.28,
        });
        Self {
            size,
            head,
            circuit,
            gray: GrayStage::new(m.gray),
            neural: NeuralResidual::new(m.black),
            voicing: Voicing::default(),
            sample_rate: 48_000.0,
            clock: 0,
        }
    }

    #[inline]
    pub fn fundamental_hz(&self) -> f32 {
        self.size.model().white.f0_hz * self.voicing.tune
    }
}

impl Piece for Tom {
    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.head.prepare(sample_rate);
        self.circuit.prepare(sample_rate);
        self.gray.prepare(sample_rate);
        self.neural.prepare(sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        self.head.reset();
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
        let wb = self.size.model().white;
        let tau = contact::contact_time(wb.contact_tau_s.max(0.00055) * (1.25 - 0.5 * self.voicing.character), spd);
        let area = self.gray.velocity_gain(v) * f_jit * 1.08;
        let r = (0.18 + 0.45 * hit.position + r_jit).clamp(0.04, 0.78);
        self.head.strike(r, theta, area, tau);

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
        let cir = if cmix > 1e-4 { self.circuit.tick() * 0.90 } else { 0.0 };
        let wb_l = (1.0 - cmix) * (hl * 1.55) + cmix * cir;
        let wb_r = (1.0 - cmix) * (hr * 1.55) + cmix * cir;

        let (gb_l, gb_r) = self.gray.tick(wb_l, wb_r);
        let (nn_l, nn_r) = self.neural.tick();

        self.clock = (self.clock + 1) & 31;
        if self.clock == 0 && !self.head.awake() && !self.circuit.awake() && !self.neural.awake() {
            self.gray.settle();
        }
        apply_pan(gb_l + 0.22 * nn_l, gb_r + 0.22 * nn_r, self.voicing.pan, self.voicing.gain)
    }

    fn awake(&self) -> bool {
        self.head.awake() || self.circuit.awake() || self.neural.awake()
    }
}
