//! Multi-mic studio capture & bleed matrix (`docs/drums/design.md`, "Mics and
//! bleed"): each piece renders to close, overhead, and room busses, plus
//! causal time-of-flight bleed into adjacent close mics (e.g. kick and cymbals
//! bleeding into snare wires/bottom mic, snare bleeding into tom & hat mics).
//!
//! Zero-allocation on the audio thread: delay lines allocate only in `prepare`.

use crate::piece::PieceId;
use crate::prim::{Delay, Svf};

/// Studio mixer settings for the multi-mic stage.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct MicMix {
    /// Close-mic bus level (`1.0` = 0 dB).
    pub close: f32,
    /// Stereo overhead pair level (`0.0..=2.0`).
    pub overhead: f32,
    /// Stereo room mics level (`0.0..=2.0`).
    pub room: f32,
    /// Room size / decay (`0.0` = tight booth 0.22 s .. `1.0` = live hall 2.1 s).
    pub room_size: f32,
    /// Inter-mic close bleed amount (`0.0` = isolated studio pads, `1.0` = live kit bleed).
    pub bleed: f32,
    /// Overhead polarity (`false` = normal, `true` = inverted).
    pub oh_invert: bool,
}

impl Default for MicMix {
    fn default() -> Self {
        Self {
            close: 1.0,
            overhead: 0.48,
            room: 0.24,
            room_size: 0.38,
            bleed: 0.35,
            oh_invert: false,
        }
    }
}

/// Physical overhead arrival delays (seconds) from each piece to `[OH_L, OH_R]`
/// (~1.4 m to 2.1 m path difference -> 3.5..6.0 ms).
const OH_DELAY_S: [(f32, f32); PieceId::COUNT] = [
    (0.0049, 0.0049), // Kick (equidistant below overheads)
    (0.0038, 0.0041), // Snare
    (0.0038, 0.0042), // Sidestick
    (0.0045, 0.0036), // Low Tom (drummer right)
    (0.0039, 0.0037), // Mid Tom
    (0.0035, 0.0041), // High Tom
    (0.0032, 0.0046), // Hi-Hat (left)
    (0.0047, 0.0031), // Ride (right)
    (0.0029, 0.0042), // Crash (high left)
    (0.0040, 0.0039), // Clap
];

/// Physical weight of each piece in the overhead pair (cymbals project more upward).
const OH_SEND: [f32; PieceId::COUNT] = [0.42, 0.68, 0.62, 0.58, 0.62, 0.64, 0.92, 0.96, 1.0, 0.72];

/// 4-line Householder FDN stereo studio room + early-reflection pre-delay.
#[derive(Clone, Debug, Default)]
struct StudioRoom {
    pre_l: Delay,
    pre_r: Delay,
    lines: [Delay; 4],
    damp: [f32; 4],
    fb: f32,
    damp_coef: f32,
    sample_rate: f32,
    active_energy: f32,
}

const FDN_TIMES_S: [f32; 4] = [0.0233, 0.0311, 0.0397, 0.0487];

impl StudioRoom {
    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8_000.0);
        self.pre_l.prepare(0.0115, 0.025, self.sample_rate);
        self.pre_r.prepare(0.0148, 0.025, self.sample_rate);
        for (i, d) in self.lines.iter_mut().enumerate() {
            d.prepare(FDN_TIMES_S[i], 0.065, self.sample_rate);
        }
        self.damp_coef = 1.0 - (-core::f32::consts::TAU * 4_600.0 / self.sample_rate).exp();
        self.set_size(0.38);
        self.reset();
    }

    fn set_size(&mut self, size: f32) {
        let t60 = 0.22 * (2.2 / 0.22_f32).powf(size.clamp(0.0, 1.0));
        // Mean delay is 0.0357 s -> per-loop feedback g = 10^(-3 * T_mean / T60)
        self.fb = (-6.907_755 * 0.0357 / t60).exp().min(0.965);
    }

    fn reset(&mut self) {
        self.pre_l.reset();
        self.pre_r.reset();
        for d in &mut self.lines {
            d.reset();
        }
        self.damp = [0.0; 4];
        self.active_energy = 0.0;
    }

    #[inline]
    fn tick(&mut self, in_l: f32, in_r: f32) -> (f32, f32) {
        let in_e = in_l.abs() + in_r.abs();
        if in_e < 1e-9 && self.active_energy < 1e-8 {
            return (0.0, 0.0);
        }
        let el = self.pre_l.tick(in_l);
        let er = self.pre_r.tick(in_r);

        let mut y = [0.0f32; 4];
        for i in 0..4 {
            let raw = self.lines[i].tick(self.damp[i]);
            y[i] = raw;
        }
        // Householder orthogonal mixing matrix H = I - (2/4) * 1 * 1^T
        let sum = 0.5 * (y[0] + y[1] + y[2] + y[3]);
        let inj = [el, er, 0.5 * (el + er), 0.5 * (el - er)];
        let mut e_acc = in_e;
        for i in 0..4 {
            let mixed = (y[i] - sum) * self.fb + 0.35 * inj[i];
            self.damp[i] += self.damp_coef * (mixed - self.damp[i]);
            if self.damp[i].abs() < 1e-14 {
                self.damp[i] = 0.0;
            }
            e_acc += self.damp[i].abs();
        }
        self.active_energy = 0.995 * self.active_energy + 0.005 * e_acc;
        if self.active_energy < 1e-8 && in_e < 1e-9 {
            self.active_energy = 0.0;
        }
        let out_l = 0.55 * (y[0] + y[2]) + 0.22 * el;
        let out_r = 0.55 * (y[1] - y[3]) + 0.22 * er;
        (out_l, out_r)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Mics {
    mix: MicMix,
    oh_l: Delay,
    oh_r: Delay,
    oh_hp: [Svf; 2],
    bleed_to_snare: Delay,
    bleed_to_toms: Delay,
    bleed_lp_snare: Svf,
    bleed_lp_toms: Svf,
    room: StudioRoom,
    room_size_cached: f32,
    active_tail: u32,
    tail_hold: u32,
}

impl Mics {
    pub fn new() -> Self {
        Self {
            mix: MicMix::default(),
            room_size_cached: -1.0,
            ..Self::default()
        }
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        // Group overhead arrival (~3.8 ms) + stereo ITD difference (~0.45 ms)
        self.oh_l.prepare(0.0037, 0.012, sample_rate);
        self.oh_r.prepare(0.0041, 0.012, sample_rate);
        for hp in &mut self.oh_hp {
            hp.set(165.0, 0.707, sample_rate);
        }
        // Physical inter-drum bleed propagation (~0.7 m = 2.0 ms, ~1.1 m = 3.2 ms)
        self.bleed_to_snare.prepare(0.0020, 0.008, sample_rate);
        self.bleed_to_toms.prepare(0.0032, 0.008, sample_rate);
        self.bleed_lp_snare.set(3_100.0, 0.75, sample_rate);
        self.bleed_lp_toms.set(1_450.0, 0.707, sample_rate);
        self.room.prepare(sample_rate);
        self.room_size_cached = -1.0;
        self.tail_hold = (0.06 * sample_rate) as u32;
        self.set_mix(self.mix);
        self.reset();
    }

    pub fn reset(&mut self) {
        self.oh_l.reset();
        self.oh_r.reset();
        for hp in &mut self.oh_hp {
            hp.reset();
        }
        self.bleed_to_snare.reset();
        self.bleed_to_toms.reset();
        self.bleed_lp_snare.reset();
        self.bleed_lp_toms.reset();
        self.room.reset();
        self.active_tail = 0;
    }

    pub fn set_mix(&mut self, mix: MicMix) {
        if (mix.room_size - self.room_size_cached).abs() > 1e-4 {
            self.room_size_cached = mix.room_size;
            self.room.set_size(mix.room_size);
        }
        self.mix = mix;
    }

    pub fn mix(&self) -> MicMix {
        self.mix
    }

    pub fn awake(&self) -> bool {
        self.active_tail > 0 || self.room.active_energy >= 1e-8
    }

    /// Mix one frame of the 10 individual piece stereo outputs through the
    /// close mics, inter-mic bleed matrix, stereo overheads, and room FDN.
    /// Returns `(out_l, out_r)` plus sympathetic bleed force into snare wires!
    #[inline]
    pub fn tick(&mut self, pieces: &[(f32, f32); PieceId::COUNT]) -> ((f32, f32), f32) {
        let mut close_l = 0.0f32;
        let mut close_r = 0.0f32;
        let mut oh_in_l = 0.0f32;
        let mut oh_in_r = 0.0f32;
        let mut sum_abs = 0.0f32;

        for (i, &(pl, pr)) in pieces.iter().enumerate() {
            close_l += pl;
            close_r += pr;
            sum_abs += pl.abs() + pr.abs();
            let w_oh = OH_SEND[i];
            // Skew slightly by physical arrival path difference
            let (dl, dr) = OH_DELAY_S[i];
            let skew = ((dr - dl) * 140.0).clamp(-0.25, 0.25);
            oh_in_l += pl * w_oh * (1.0 + skew);
            oh_in_r += pr * w_oh * (1.0 - skew);
        }

        if sum_abs > 1e-7 {
            self.active_tail = self.tail_hold;
        } else if self.active_tail > 0 {
            self.active_tail -= 1;
        }

        if !self.awake() && sum_abs <= 1e-9 {
            return ((0.0, 0.0), 0.0);
        }

        // Inter-mic bleed: Kick + Toms + Hats bleed into Snare close mic (and gently rattle snare wires!),
        // while Snare + Kick bleed into Tom close mics with off-axis HF rolloff.
        let kick_mono = 0.5 * (pieces[PieceId::Kick.index()].0 + pieces[PieceId::Kick.index()].1);
        let toms_mono = 0.5
            * (pieces[PieceId::TomLow.index()].0
                + pieces[PieceId::TomMid.index()].0
                + pieces[PieceId::TomHigh.index()].0);
        let snare_mono = 0.5 * (pieces[PieceId::Snare.index()].0 + pieces[PieceId::Snare.index()].1);
        let hats_mono = 0.5 * (pieces[PieceId::HiHat.index()].0 + pieces[PieceId::Crash.index()].0);

        let sn_bleed_raw = self.bleed_to_snare.tick(0.55 * kick_mono + 0.45 * toms_mono + 0.35 * hats_mono);
        let sn_bleed = self.bleed_lp_snare.tick(sn_bleed_raw).low * self.mix.bleed * 0.24;

        let tom_bleed_raw = self.bleed_to_toms.tick(0.60 * snare_mono + 0.40 * kick_mono);
        let tom_bleed = self.bleed_lp_toms.tick(tom_bleed_raw).low * self.mix.bleed * 0.20;

        let c_l = (close_l + sn_bleed + 0.8 * tom_bleed) * self.mix.close;
        let c_r = (close_r + sn_bleed + 1.1 * tom_bleed) * self.mix.close;

        // Stereo overheads
        let sign = if self.mix.oh_invert { -1.0 } else { 1.0 };
        let ohl = self.oh_hp[0].tick(self.oh_l.tick(oh_in_l)).high * self.mix.overhead * sign;
        let ohr = self.oh_hp[1].tick(self.oh_r.tick(oh_in_r)).high * self.mix.overhead * sign;

        // Stereo room FDN fed by acoustic energy of kit
        let (rm_l, rm_r) = if self.mix.room > 1e-4 {
            let (rl, rr) = self.room.tick(close_l * 0.55 + oh_in_l * 0.45, close_r * 0.55 + oh_in_r * 0.45);
            (rl * self.mix.room, rr * self.mix.room)
        } else {
            (0.0, 0.0)
        };

        // Sympathetic kick/tom pressure wave pushing the snare's bottom head!
        let sympathetic_snare = (0.35 * kick_mono + 0.25 * toms_mono) * self.mix.bleed * 0.08;
        ((c_l + ohl + rm_l, c_r + ohr + rm_r), sympathetic_snare)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bleed_delays_and_overheads_are_causal_and_sleep() {
        let mut mics = Mics::new();
        mics.prepare(48_000.0);
        let mut pieces = [(0.0f32, 0.0f32); PieceId::COUNT];
        pieces[PieceId::Kick.index()] = (0.8, 0.8);
        let ((y0_l, _), _) = mics.tick(&pieces);
        assert!(y0_l.abs() > 0.5, "close mic immediate");
        pieces[PieceId::Kick.index()] = (0.0, 0.0);
        let mut delayed_energy = 0.0f32;
        for _ in 0..400 {
            let ((yl, yr), _) = mics.tick(&pieces);
            delayed_energy += yl.abs() + yr.abs();
        }
        assert!(delayed_energy > 0.1, "overhead + room reflections arrive after close mic");
        for _ in 0..144_000 {
            mics.tick(&pieces);
        }
        assert!(!mics.awake());
    }
}
