//! Multi-mic studio capture & bleed matrix (`docs/drums/design.md`, "Mics and
//! bleed"): each piece renders to close, overhead, and room busses, plus
//! causal time-of-flight bleed into adjacent close mics (e.g. kick and cymbals
//! bleeding into snare wires/bottom mic, snare bleeding into tom & hat mics).
//!
//! Zero-allocation on the audio thread: delay lines allocate only in `prepare`.

use crate::piece::PieceId;
use crate::prim::{Delay, Svf};

/// Physical studio tracking room architecture.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum RoomProfile {
    /// Tight wood-paneled isolation booth: fast early reflections (6.5 ms) & warm 2.9 kHz absorption.
    TightBooth = 0,
    /// Classic hardwood Studio A tracking room: balanced 6-tap early reflections & 5.1 kHz sheen.
    #[default]
    HardwoodStudio = 1,
    /// Albini / Headley Grange stone & concrete live chamber: wide slap & 8.4 kHz stone reflections.
    ConcreteChamber = 2,
}

impl RoomProfile {
    pub const fn from_index(i: u32) -> Self {
        match i {
            0 => Self::TightBooth,
            2 => Self::ConcreteChamber,
            _ => Self::HardwoodStudio,
        }
    }
}

/// Discrete stereo stem outputs from the studio multi-mic console (`Mics::tick_buses`),
/// ready for DAW multi-out routing alongside the summed `master` stereo mix.
#[derive(Copy, Clone, Debug, Default)]
pub struct KitBuses {
    pub master: (f32, f32),
    pub kick: (f32, f32),
    pub snare: (f32, f32),
    pub toms: (f32, f32),
    pub hihat: (f32, f32),
    pub overheads: (f32, f32),
    pub room: (f32, f32),
    /// Instantaneous room FET smash gain reduction (`0.0` = none .. `1.0` = heavy slam).
    pub smash_gr: f32,
}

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
    /// Room acoustic profile (`TightBooth`, `HardwoodStudio`, `ConcreteChamber`).
    pub room_profile: RoomProfile,
    /// FET / SSL Listen-Mic Room Smash parallel blend (`0.0` = uncompressed, `1.0` = 12:1 slam).
    pub smash: f32,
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
            room_profile: RoomProfile::HardwoodStudio,
            smash: 0.22,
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

/// 4-line Householder FDN stereo studio room + profile-dependent early-reflection taps
/// + 1176/SSL Listen-Mic FET Smash Compressor.
#[derive(Clone, Debug, Default)]
struct StudioRoom {
    pre_l: Delay,
    pre_r: Delay,
    er_l: Delay,
    er_r: Delay,
    lines: [Delay; 4],
    damp: [f32; 4],
    fb: f32,
    damp_coef: f32,
    er_gain: f32,
    profile: RoomProfile,
    smash_env: f32,
    smash_rel: f32,
    /// Slow (~350 ms) power of the room before and after gain reduction: their ratio is
    /// the auto-makeup, so smash flattens the envelope at roughly equal loudness.
    smash_pin: f32,
    smash_pout: f32,
    smash_avg_coef: f32,
    last_gr: f32,
    sample_rate: f32,
    active_energy: f32,
}

const FDN_TIMES_S: [f32; 4] = [0.0233, 0.0311, 0.0397, 0.0487];

impl StudioRoom {
    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8_000.0);
        self.pre_l.prepare(0.0115, 0.030, self.sample_rate);
        self.pre_r.prepare(0.0148, 0.030, self.sample_rate);
        self.er_l.prepare(0.0072, 0.022, self.sample_rate);
        self.er_r.prepare(0.0094, 0.022, self.sample_rate);
        for (i, d) in self.lines.iter_mut().enumerate() {
            d.prepare(FDN_TIMES_S[i], 0.065, self.sample_rate);
        }
        self.smash_rel = 1.0 - (-1.0 / (0.048 * self.sample_rate)).exp();
        self.smash_avg_coef = 1.0 - (-1.0 / (0.35 * self.sample_rate)).exp();
        self.apply_profile(RoomProfile::HardwoodStudio, 0.38);
        self.reset();
    }

    fn apply_profile(&mut self, profile: RoomProfile, size: f32) {
        self.profile = profile;
        let (pre_ls, pre_rs, er_ls, er_rs, damp_hz, size_scale, er_g): (
            f32,
            f32,
            f32,
            f32,
            f32,
            f32,
            f32,
        ) = match profile {
            RoomProfile::TightBooth => (0.0058, 0.0074, 0.0034, 0.0046, 2_950.0, 0.52, 0.36),
            RoomProfile::HardwoodStudio => (0.0115, 0.0148, 0.0072, 0.0094, 5_100.0, 1.00, 0.28),
            RoomProfile::ConcreteChamber => (0.0168, 0.0219, 0.0108, 0.0139, 8_400.0, 1.38, 0.34),
        };
        self.pre_l.set_time(pre_ls, self.sample_rate);
        self.pre_r.set_time(pre_rs, self.sample_rate);
        self.er_l.set_time(er_ls, self.sample_rate);
        self.er_r.set_time(er_rs, self.sample_rate);
        self.damp_coef =
            1.0 - (-core::f32::consts::TAU * damp_hz.min(0.44 * self.sample_rate) / self.sample_rate).exp();
        self.er_gain = er_g;
        let t60 = (0.20 * (2.2 / 0.20_f32).powf(size.clamp(0.0, 1.0))) * size_scale;
        self.fb = (-6.907_755 * 0.0357 / t60.max(0.09)).exp().min(0.972);
    }

    fn reset(&mut self) {
        self.pre_l.reset();
        self.pre_r.reset();
        self.er_l.reset();
        self.er_r.reset();
        for d in &mut self.lines {
            d.reset();
        }
        self.damp = [0.0; 4];
        self.smash_env = 0.0;
        self.smash_pin = 0.0;
        self.smash_pout = 0.0;
        self.last_gr = 0.0;
        self.active_energy = 0.0;
    }

    #[inline]
    fn tick(&mut self, in_l: f32, in_r: f32, smash: f32) -> ((f32, f32), f32) {
        let in_e = in_l.abs() + in_r.abs();
        if in_e < 1e-9 && self.active_energy < 1e-8 {
            self.last_gr = 0.0;
            self.smash_pin = 0.0;
            self.smash_pout = 0.0;
            return ((0.0, 0.0), 0.0);
        }
        let er1_l = self.er_l.tick(in_l);
        let er1_r = self.er_r.tick(in_r);
        let el = self.pre_l.tick(in_l + 0.25 * er1_r);
        let er = self.pre_r.tick(in_r + 0.25 * er1_l);

        let mut y = [0.0f32; 4];
        for i in 0..4 {
            y[i] = self.lines[i].tick(self.damp[i]);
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
        let dry_l = 0.54 * (y[0] + y[2]) + 0.20 * el + self.er_gain * (0.75 * er1_l - 0.25 * er1_r);
        let dry_r = 0.54 * (y[1] - y[3]) + 0.20 * er + self.er_gain * (0.75 * er1_r - 0.25 * er1_l);

        let sm = smash.clamp(0.0, 1.0);
        if sm <= 1e-4 {
            self.last_gr = 0.0;
            return ((dry_l, dry_r), 0.0);
        }

        // 1176 All-Buttons / SSL Listen-Mic 12:1 FET Room Smash Compressor
        let det = dry_l.abs().max(dry_r.abs());
        // Instant peak attack (nothing slips past the onset), 48 ms release.
        if det > self.smash_env {
            self.smash_env = det;
        } else {
            self.smash_env += self.smash_rel * (det - self.smash_env);
        }
        if self.smash_env < 1e-12 {
            self.smash_env = 0.0;
        }
        // SMASH is drive relative to the room's own level (so it squashes the same at any
        // room fader): threshold = 1.6x the slow room RMS at 0%, ~0.2x at 90% (onsets
        // also lift it, bounding the first hit after silence).
        let level = self.smash_pin.sqrt().max(0.08 * self.smash_env).max(1e-6);
        let thresh = level * 1.6 * (-2.3 * sm).exp();
        let comp_gain = if self.smash_env > thresh {
            // 12:1 ratio above threshold: (env / thresh)^(-11/12)
            (self.smash_env / thresh).powf(-0.916_666_7)
        } else {
            1.0
        };
        let gr_amount = (1.0 - comp_gain).clamp(0.0, 1.0) * sm;
        self.last_gr = gr_amount;

        // Auto-makeup: slow RMS in / slow RMS after gain reduction (capped at +30 dB).
        let p_in = 0.5 * (dry_l * dry_l + dry_r * dry_r);
        let p_out = p_in * comp_gain * comp_gain;
        self.smash_pin += self.smash_avg_coef * (p_in - self.smash_pin);
        self.smash_pout += self.smash_avg_coef * (p_out - self.smash_pout);
        let makeup = ((self.smash_pin + 1e-12) / (self.smash_pout + 1e-12)).sqrt().min(31.6);
        // Plain tanh: a first-order ADAA average would roll the room off (-3 dB at 12 kHz).
        let sm_l = (dry_l * comp_gain * makeup * 1.15).tanh() * 0.88;
        let sm_r = (dry_r * comp_gain * makeup * 1.15).tanh() * 0.88;
        let out_l = (1.0 - sm) * dry_l + sm * sm_l;
        let out_r = (1.0 - sm) * dry_r + sm * sm_r;
        ((out_l, out_r), gr_amount)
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
    room_profile_cached: RoomProfile,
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
        if (mix.room_size - self.room_size_cached).abs() > 1e-4
            || mix.room_profile != self.room_profile_cached
        {
            self.room_size_cached = mix.room_size;
            self.room_profile_cached = mix.room_profile;
            self.room.apply_profile(mix.room_profile, mix.room_size);
        }
        self.mix = mix;
    }

    pub fn smash_gr(&self) -> f32 {
        self.room.last_gr
    }

    pub fn mix(&self) -> MicMix {
        self.mix
    }

    pub fn awake(&self) -> bool {
        self.active_tail > 0 || self.room.active_energy >= 1e-8
    }

    /// Mix one frame of the 10 individual piece stereo outputs through the
    /// close mics, inter-mic bleed matrix, stereo overheads, and room FDN + FET Smash,
    /// returning discrete multi-out `KitBuses` plus sympathetic pressure wave into snare!
    #[inline]
    pub fn tick_buses(&mut self, pieces: &[(f32, f32); PieceId::COUNT]) -> (KitBuses, f32) {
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
            return (KitBuses::default(), 0.0);
        }

        let kick_st = pieces[PieceId::Kick.index()];
        let snare_st = pieces[PieceId::Snare.index()];
        let rim_st = pieces[PieceId::Sidestick.index()];
        let clap_st = pieces[PieceId::Clap.index()];
        let toms_st = (
            pieces[PieceId::TomLow.index()].0
                + pieces[PieceId::TomMid.index()].0
                + pieces[PieceId::TomHigh.index()].0,
            pieces[PieceId::TomLow.index()].1
                + pieces[PieceId::TomMid.index()].1
                + pieces[PieceId::TomHigh.index()].1,
        );
        let hihat_st = pieces[PieceId::HiHat.index()];

        let kick_mono = 0.5 * (kick_st.0 + kick_st.1);
        let toms_mono = 0.5 * (toms_st.0 + toms_st.1);
        let snare_mono = 0.5 * (snare_st.0 + snare_st.1);
        let hats_mono = 0.5 * (hihat_st.0 + pieces[PieceId::Crash.index()].0);

        let sn_bleed_raw =
            self.bleed_to_snare.tick(0.55 * kick_mono + 0.45 * toms_mono + 0.35 * hats_mono);
        let sn_bleed = self.bleed_lp_snare.tick(sn_bleed_raw).low * self.mix.bleed * 0.24;

        let tom_bleed_raw = self.bleed_to_toms.tick(0.60 * snare_mono + 0.40 * kick_mono);
        let tom_bleed = self.bleed_lp_toms.tick(tom_bleed_raw).low * self.mix.bleed * 0.20;

        let c_l = (close_l + sn_bleed + 0.8 * tom_bleed) * self.mix.close;
        let c_r = (close_r + sn_bleed + 1.1 * tom_bleed) * self.mix.close;

        // Stereo overheads
        let sign = if self.mix.oh_invert { -1.0 } else { 1.0 };
        let ohl = self.oh_hp[0].tick(self.oh_l.tick(oh_in_l)).high * self.mix.overhead * sign;
        let ohr = self.oh_hp[1].tick(self.oh_r.tick(oh_in_r)).high * self.mix.overhead * sign;

        // Stereo room FDN + FET Listen-Mic Smash
        let ((rm_l, rm_r), smash_gr) = if self.mix.room > 1e-4 {
            let ((rl, rr), gr) = self.room.tick(
                close_l * 0.55 + oh_in_l * 0.45,
                close_r * 0.55 + oh_in_r * 0.45,
                self.mix.smash,
            );
            ((rl * self.mix.room, rr * self.mix.room), gr)
        } else {
            ((0.0, 0.0), 0.0)
        };

        let cl = self.mix.close;
        let buses = KitBuses {
            master: (c_l + ohl + rm_l, c_r + ohr + rm_r),
            kick: (kick_st.0 * cl, kick_st.1 * cl),
            snare: (
                (snare_st.0 + rim_st.0 + clap_st.0 + sn_bleed) * cl,
                (snare_st.1 + rim_st.1 + clap_st.1 + sn_bleed) * cl,
            ),
            toms: ((toms_st.0 + 0.8 * tom_bleed) * cl, (toms_st.1 + 1.1 * tom_bleed) * cl),
            hihat: (hihat_st.0 * cl, hihat_st.1 * cl),
            overheads: (ohl, ohr),
            room: (rm_l, rm_r),
            smash_gr,
        };
        let sympathetic_snare = (0.45 * kick_mono + 0.55 * toms_mono) * 0.14;
        (buses, sympathetic_snare)
    }

    #[inline]
    pub fn tick(&mut self, pieces: &[(f32, f32); PieceId::COUNT]) -> ((f32, f32), f32) {
        let (buses, symp) = self.tick_buses(pieces);
        (buses.master, symp)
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

    #[test]
    fn room_smash_flattens_the_room_envelope_at_similar_loudness() {
        let room_stats = |smash: f32| -> (f32, f32) {
            // Returns (hit-to-tail gap dB, overall RMS dB): hit = first 20 ms after each
            // onset, tail = 100..240 ms after it.
            let (mut hit_sq, mut tail_sq) = (0.0f32, 0.0f32);
            let mut mics = Mics::new();
            mics.prepare(48_000.0);
            mics.set_mix(MicMix {
                room: 1.0,
                smash,
                room_profile: RoomProfile::ConcreteChamber,
                ..MicMix::default()
            });
            let (mut sq, mut n) = (0.0f32, 0usize);
            for i in 0..96_000usize {
                let mut pieces = [(0.0f32, 0.0f32); PieceId::COUNT];
                // A hit every 250 ms: a 4 ms decaying 1.2 kHz burst on the snare.
                let k = i % 12_000;
                if k < 192 {
                    let t = k as f32 / 48_000.0;
                    let v = 0.9 * (-(k as f32) / 40.0).exp() * (core::f32::consts::TAU * 1_200.0 * t).sin();
                    pieces[PieceId::Snare.index()] = (v, v);
                }
                let (b, _) = mics.tick_buses(&pieces);
                if i >= 24_000 {
                    let y = b.room.0;
                    sq += y * y;
                    n += 1;
                    if k < 960 {
                        hit_sq += y * y / 960.0;
                    } else if (4_800..11_520).contains(&k) {
                        tail_sq += y * y / 6_720.0;
                    }
                }
            }
            let rms = (sq / n as f32).sqrt();
            (10.0 * (hit_sq / tail_sq).log10(), 20.0 * rms.log10())
        };
        let (gap_dry, rms_dry) = room_stats(0.0);
        let (gap_smash, rms_smash) = room_stats(0.9);
        assert!(gap_smash < gap_dry - 6.0, "smash must lift tails toward hits: gap {gap_dry:.1} -> {gap_smash:.1} dB");
        assert!((rms_smash - rms_dry).abs() < 6.0, "auto-makeup keeps loudness close: {rms_dry:.1} vs {rms_smash:.1} dB");
    }
}
