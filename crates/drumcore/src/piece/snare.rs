//! Snare drum: batter + bottom resonant `Membrane`, physical `Wires` collision
//! bed (with bilateral head feedback), analogue `BridgedT` + Dual-Snap noise
//! circuit, head / rimshot / buzz articulations, Gray-Box Wiener–Hammerstein
//! stage, and Black-Box MLE `NeuralResidual`.

use crate::body::{Extra, Membrane, MembraneSpec, Wires, WiresSpec};
use crate::circuit::{BridgedT, BridgedTSpec};
use crate::fitted;
use crate::gray::GrayStage;
use crate::learned::NeuralResidual;
use crate::piece::{apply_pan, scatter, snare_art, Piece, Voicing};
use crate::prim::{contact, Mode, ModeBank, Noise, Svf, T60_LN};
use samplecore::Hit;

#[derive(Clone, Debug)]
pub struct Snare {
    head: Membrane,
    wires: Wires,
    rim_ring: ModeBank<4>,
    circuit_body: BridgedT,
    circuit_noise: [Noise; 2],
    circuit_bp: [Svf; 2],
    circuit_env: f32,
    circuit_mul: f32,
    gray: GrayStage,
    neural: NeuralResidual,
    voicing: Voicing,
    wire_fb: f32,
    symp_drive: f32,
    sample_rate: f32,
    clock: u32,
}

impl Default for Snare {
    fn default() -> Self {
        Self::new()
    }
}

impl Snare {
    pub fn new() -> Self {
        let wb = fitted::SNARE.white;
        let head = Membrane::new(MembraneSpec {
            fundamental: wb.f0_hz,
            modes: 16,
            stretch: 0.93,
            t60: wb.t60_s,
            damping: wb.damping,
            radiation: wb.radiation,
            tension: 0.32,
            glide_max: wb.glide_max.clamp(0.04, 0.22),
            spread: 0.45,
            extras: [
                // Snare-side resonant Mylar head + shell air coupling
                Some(Extra { ratio: 1.42, t60: 0.85, drive: 0.48, level: 0.42 }),
                // Wood/brass shell body resonance
                Some(Extra { ratio: 2.18, t60: 0.45, drive: 0.32, level: 0.25 }),
                None,
                None,
            ],
        });
        let wires = Wires::new(WiresSpec {
            clearance: 0.004,
            snap: 2.35,
            release_s: (wb.t60_s * 0.52).clamp(0.075, 0.22),
            band_hz: 3_650.0,
            band_q: 0.85,
            high_hz: 1_950.0,
            seed: 0x51A2,
        });
        let circuit_body = BridgedT::new(BridgedTSpec {
            hz: wb.f0_hz,
            t60: 0.14,
            sweep_ratio: 0.85,
            sweep_tau_s: 0.009,
            pulse_s: 0.00045,
            click: 0.28,
            drive: 1.35,
        });
        let mut s = Self {
            head,
            wires,
            rim_ring: ModeBank::default(),
            circuit_body,
            circuit_noise: [Noise::new(0x8081), Noise::new(0x9092)],
            circuit_bp: [Svf::default(); 2],
            circuit_env: 0.0,
            circuit_mul: 0.99,
            gray: GrayStage::new(fitted::SNARE.gray),
            neural: NeuralResidual::new(fitted::SNARE.black),
            voicing: Voicing::default(),
            wire_fb: 0.0,
            symp_drive: 0.0,
            sample_rate: 48_000.0,
            clock: 0,
        };
        s.build_rim();
        s
    }

    /// Current tuned fundamental frequency, Hz (used for modal sympathetic coupling).
    #[inline]
    pub fn fundamental_hz(&self) -> f32 {
        fitted::SNARE.white.f0_hz * self.voicing.tune
    }

    /// Push acoustic pressure from kick / toms against the snare's bottom resonant head.
    #[inline]
    pub fn push_sympathetic(&mut self, pressure: f32) {
        if self.voicing.character > 1e-3 && self.voicing.gain > 1e-4 && pressure.abs() > 2.5e-4 {
            self.symp_drive = pressure.clamp(-0.35, 0.35);
        }
    }

    fn build_rim(&mut self) {
        let f = fitted::SNARE.white.f0_hz * self.voicing.tune;
        let modes = [
            Mode { hz: f * 2.72, t60: 0.095, left: 0.36, right: 0.30 },
            Mode { hz: f * 4.18, t60: 0.065, left: 0.28, right: -0.26 },
            Mode { hz: f * 6.35, t60: 0.042, left: 0.20, right: 0.22 },
            Mode { hz: f * 9.10, t60: 0.025, left: 0.15, right: -0.14 },
        ];
        self.rim_ring.set_modes(&modes);
        self.rim_ring.set_drive(&[1.0, 0.85, 0.7, 0.5]);
    }
}

impl Piece for Snare {
    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.head.prepare(sample_rate);
        self.wires.prepare(sample_rate);
        self.rim_ring.prepare(sample_rate);
        self.circuit_body.prepare(sample_rate);
        for bp in &mut self.circuit_bp {
            bp.set(2_900.0, 0.75, sample_rate);
        }
        self.circuit_mul = (-T60_LN / (0.16 * sample_rate)).exp();
        self.gray.prepare(sample_rate);
        self.neural.prepare(sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        self.head.reset();
        self.wires.reset();
        self.rim_ring.reset();
        self.circuit_body.reset();
        for n in &mut self.circuit_noise {
            n.reset();
        }
        for bp in &mut self.circuit_bp {
            bp.reset();
        }
        self.circuit_env = 0.0;
        self.wire_fb = 1.0;
        self.symp_drive = 0.0;
        self.gray.reset();
        self.neural.reset();
        self.clock = 0;
    }

    fn set_voicing(&mut self, v: Voicing) {
        let tune_changed = (v.tune - self.voicing.tune).abs() > 1e-5;
        self.voicing = v;
        self.head.set_tuning(v.tune, v.decay);
        // `character` adjusts snare wire snap/engage (0 = snares off, 1 = crisp tight wires)
        self.wires.set_voicing(v.character * 1.45, v.decay);
        self.circuit_body.set_tuning(v.tune, v.decay);
        self.circuit_mul = (-T60_LN / ((0.16 * v.decay).max(0.025) * self.sample_rate.max(8_000.0))).exp();
        if tune_changed {
            self.build_rim();
        }
        self.gray.set_punch(v.gray_punch);
        self.neural.set_amount(v.black_neural);
    }

    fn strike(&mut self, hit: Hit) {
        let v = hit.velocity.clamp(0.01, 1.0);
        let (r_jit, theta, rr_a, rr_b, f_jit) = scatter(hit.seed, self.voicing.variation);
        let spd = contact::speed(v) * f_jit;
        let area = self.gray.velocity_gain(v) * f_jit;

        let (base_r, tau_scale, rim_drive) = match hit.articulation {
            snare_art::RIMSHOT => (0.64, 0.65, 0.65),
            snare_art::BUZZ => (0.38, 1.85, 0.05),
            _ => (0.24, 1.0, 0.08),
        };
        let r = (base_r + 0.42 * hit.position + r_jit).clamp(0.04, 0.88);
        let tau = contact::contact_time(fitted::SNARE.white.contact_tau_s.max(0.00038) * tau_scale, spd);
        self.head.strike(r, theta, area, tau);
        self.wires.excite(area * (if hit.articulation == snare_art::BUZZ { 1.45 } else { 0.85 }));
        let _ = self.rim_ring.tick(area * rim_drive * 0.28);

        if self.voicing.circuit_mix > 1e-4 {
            self.circuit_body.strike(area);
            self.circuit_env = (self.circuit_env * 0.35 + area * (0.45 + 0.75 * self.voicing.character)).min(1.6);
        }
        self.gray.on_strike(v);
        self.neural.strike([
            v,
            (hit.position + if hit.articulation == snare_art::RIMSHOT { 0.45 } else { 0.0 }).min(1.0),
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
        let (mut phys_l, mut phys_r) = (0.0, 0.0);
        let symp = self.symp_drive;
        self.symp_drive = 0.0;
        if cmix < 0.999 {
            self.head.set_loss(self.wire_fb);
            let (hl, hr) = if self.head.awake() { self.head.tick() } else { (0.0, 0.0) };
            let ((wl, wr), loss) = self.wires.tick(0.5 * (hl + hr) + symp);
            self.wire_fb = loss;
            let (rl, rr) = if self.rim_ring.awake() { self.rim_ring.tick(0.0) } else { (0.0, 0.0) };
            phys_l = hl * 1.45 + wl * 0.78 + rl;
            phys_r = hr * 1.45 + wr * 0.78 + rr;
        }

        let (mut cir_l, mut cir_r) = (0.0, 0.0);
        if cmix > 1e-4 {
            let body = self.circuit_body.tick();
            let snap_l = self.circuit_bp[0].tick(self.circuit_noise[0].next()).band * self.circuit_env;
            let snap_r = self.circuit_bp[1].tick(self.circuit_noise[1].next()).band * self.circuit_env;
            self.circuit_env *= self.circuit_mul;
            if self.circuit_env < 1e-6 {
                self.circuit_env = 0.0;
            }
            cir_l = body * 0.72 + snap_l * 0.85;
            cir_r = body * 0.72 + snap_r * 0.85;
        }

        let wb_l = (1.0 - cmix) * phys_l + cmix * cir_l;
        let wb_r = (1.0 - cmix) * phys_r + cmix * cir_r;

        let (gb_l, gb_r) = self.gray.tick(wb_l, wb_r);
        let (nn_l, nn_r) = self.neural.tick();

        self.clock = (self.clock + 1) & 31;
        if self.clock == 0 {
            self.rim_ring.settle(1e-13);
            if !self.head.awake() && !self.wires.awake() && !self.neural.awake() && self.circuit_env == 0.0 {
                self.gray.settle();
            }
        }
        apply_pan(gb_l + 0.28 * nn_l, gb_r + 0.28 * nn_r, self.voicing.pan, self.voicing.gain)
    }

    fn awake(&self) -> bool {
        self.head.awake()
            || self.wires.awake()
            || self.symp_drive.abs() > 2.5e-4
            || self.rim_ring.awake()
            || self.circuit_body.awake()
            || self.circuit_env > 1e-6
            || self.neural.awake()
    }
}
