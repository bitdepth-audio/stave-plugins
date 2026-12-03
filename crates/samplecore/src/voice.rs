//! One hit sounding: up to two layer takes (the velocity crossfade) read
//! at a seeded pitch, through a seeded tilt, a decay envelope and a pan.

use super::{layer_mix, Hit, SampleSet, Variation};

/// How an articulation is voiced right now (block rate, from params).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Voicing {
    /// Linear gain.
    pub gain: f32,
    /// Playback-rate ratio (2 = an octave up).
    pub pitch: f32,
    /// 0..=1: 1 lets the take ring as recorded; lower closes an
    /// exponential envelope over it.
    pub decay: f32,
    /// −1 (left) ..=1 (right), constant power.
    pub pan: f32,
}

impl Default for Voicing {
    fn default() -> Self {
        Self { gain: 1.0, pitch: 1.0, decay: 1.0, pan: 0.0 }
    }
}

/// The decay envelope's time constant for a decay control `d` (< 1):
/// 15 ms at 0, 6 s just under 1 (exponential in between).
pub fn decay_tau_s(d: f32) -> f32 {
    0.015 * 400f32.powf(d.clamp(0.0, 1.0))
}

#[derive(Copy, Clone, Debug, Default)]
struct Read {
    layer: u16,
    take: u16,
    gain: f32,
}

/// Fade-out lengths, seconds.
const STEAL_S: f32 = 0.002;
const CHOKE_S: f32 = 0.04;
/// Below this the envelope or the fade has finished (−80 dB).
const SILENT: f32 = 1e-4;
/// The shelf corner of the per-hit tilt.
const TILT_HZ: f32 = 2_000.0;
/// Gain and pan glide (block-rate targets, no zipper).
const GLIDE_S: f32 = 0.005;

#[derive(Clone, Debug)]
pub struct SampleVoice {
    active: bool,
    pub(crate) articulation: u16,
    pub(crate) piece: u16,
    reads: [Read; 2],
    pos: f64,
    step: f64,
    end: f64,
    /// Onset jitter still to wait, frames.
    wait: u32,
    /// Allocation order (oldest steals first among equals).
    pub(crate) age: u64,
    env: f32,
    env_mul: f32,
    /// Variation's ring factor and position's darkening, kept to re-voice
    /// the decay while the hit rings.
    decay_scale: f32,
    tilt_lp: f32,
    tilt_coef: f32,
    tilt: f32,
    gain_l: f32,
    gain_r: f32,
    target_l: f32,
    target_r: f32,
    hit_gain: f32,
    glide: f32,
    fade: f32,
    fade_step: f32,
    sample_rate: f32,
}

impl Default for SampleVoice {
    fn default() -> Self {
        Self::new()
    }
}

impl SampleVoice {
    pub fn new() -> Self {
        Self {
            active: false,
            articulation: 0,
            piece: 0,
            reads: [Read::default(); 2],
            pos: 0.0,
            step: 1.0,
            end: 0.0,
            wait: 0,
            age: 0,
            env: 1.0,
            env_mul: 1.0,
            decay_scale: 1.0,
            tilt_lp: 0.0,
            tilt_coef: 0.0,
            tilt: 0.0,
            gain_l: 0.0,
            gain_r: 0.0,
            target_l: 0.0,
            target_r: 0.0,
            hit_gain: 1.0,
            glide: 1.0,
            fade: 1.0,
            fade_step: 0.0,
            sample_rate: 48_000.0,
        }
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.glide = 1.0 - (-1.0 / (GLIDE_S * sample_rate)).exp();
        self.tilt_coef = 1.0 - (-core::f32::consts::TAU * TILT_HZ.min(0.4 * sample_rate) / sample_rate).exp();
        self.reset();
    }

    pub fn reset(&mut self) {
        self.active = false;
        self.fade = 1.0;
        self.fade_step = 0.0;
        self.tilt_lp = 0.0;
    }

    pub fn active(&self) -> bool {
        self.active
    }

    /// Fading out (a choke or a steal in progress).
    pub fn fading(&self) -> bool {
        self.active && self.fade_step > 0.0
    }

    /// How loud it is now, for steal decisions and meters.
    pub fn level(&self) -> f32 {
        if !self.active {
            return 0.0;
        }
        let left = if self.end > 0.0 { (1.0 - self.pos / self.end).max(0.0) as f32 } else { 0.0 };
        self.env * self.fade * self.hit_gain * (self.target_l + self.target_r) * 0.5 * left
    }

    /// Start `hit` (whose take per layer the pool chose) at `voicing`.
    pub fn start(&mut self, set: &SampleSet, hit: &Hit, take: usize, voicing: Voicing, var: Variation, age: u64) {
        let art = &set.articulations[usize::from(hit.articulation)];
        let mix = layer_mix(art.layers.len(), hit.velocity);
        let pick = |layer: usize| -> u16 { (take % art.layers[layer].takes.len()) as u16 };
        self.reads = [
            Read { layer: mix.lower as u16, take: pick(mix.lower), gain: mix.lower_gain },
            Read { layer: mix.upper as u16, take: pick(mix.upper), gain: mix.upper_gain },
        ];
        let take_of = |r: &Read| &art.layers[usize::from(r.layer)].takes[usize::from(r.take)];
        let t0 = take_of(&self.reads[0]);
        let pitch = voicing.pitch * (var.cents / 1_200.0).exp2();
        self.step = f64::from(t0.rate / self.sample_rate * pitch);
        self.end = self.reads.iter().map(|r| take_of(r).len()).max().unwrap_or(0) as f64;
        self.pos = 0.0;
        self.wait = (var.onset_s * self.sample_rate) as u32;
        let position = hit.position.clamp(0.0, 1.0);
        // Off the sweet spot: darker (−3 dB of shelf) and a touch quieter.
        self.tilt = 10f32.powf((var.tilt_db - 3.0 * position) / 20.0) - 1.0;
        self.hit_gain = 10f32.powf((var.gain_db - 1.5 * position) / 20.0);
        self.decay_scale = var.decay;
        self.env = 1.0;
        self.set_decay(voicing.decay);
        self.fade = 1.0;
        self.fade_step = 0.0;
        self.tilt_lp = 0.0;
        self.articulation = hit.articulation;
        self.piece = hit.piece;
        self.age = age;
        self.set_voicing(voicing);
        self.gain_l = self.target_l;
        self.gain_r = self.target_r;
        self.active = true;
    }

    /// Re-voice a sounding hit (level, pan and decay follow the knobs;
    /// pitch is the stroke's and stays).
    pub fn set_voicing(&mut self, v: Voicing) {
        let angle = (v.pan.clamp(-1.0, 1.0) + 1.0) * core::f32::consts::FRAC_PI_4;
        self.target_l = v.gain * angle.cos();
        self.target_r = v.gain * angle.sin();
        self.set_decay(v.decay);
    }

    fn set_decay(&mut self, decay: f32) {
        let d = decay * self.decay_scale;
        self.env_mul = if d >= 1.0 {
            1.0
        } else {
            (-1.0 / (decay_tau_s(d) * self.sample_rate)).exp()
        };
    }

    /// Fade out over a choke (40 ms) or a steal (2 ms).
    pub fn fade_out(&mut self, steal: bool) {
        if !self.active {
            return;
        }
        let len = if steal { STEAL_S } else { CHOKE_S } * self.sample_rate;
        let step = 1.0 / len.max(1.0);
        // Never slow a fade already running faster.
        self.fade_step = self.fade_step.max(step);
    }

    /// The next stereo frame; the voice idles itself when it ends.
    #[inline]
    pub fn tick(&mut self, set: &SampleSet) -> (f32, f32) {
        if !self.active {
            return (0.0, 0.0);
        }
        if self.wait > 0 {
            self.wait -= 1;
            return (0.0, 0.0);
        }
        let art = &set.articulations[usize::from(self.articulation)];
        let mut x = 0.0;
        for r in &self.reads {
            if r.gain != 0.0 {
                x += r.gain * art.layers[usize::from(r.layer)].takes[usize::from(r.take)].at(self.pos);
            }
        }
        self.pos += self.step;
        self.tilt_lp += self.tilt_coef * (x - self.tilt_lp);
        let x = (x + self.tilt * (x - self.tilt_lp)) * self.env * self.fade * self.hit_gain;
        self.env *= self.env_mul;
        if self.fade_step > 0.0 {
            self.fade -= self.fade_step;
        }
        self.gain_l += self.glide * (self.target_l - self.gain_l);
        self.gain_r += self.glide * (self.target_r - self.gain_r);
        if self.pos >= self.end || self.env < SILENT || self.fade <= 0.0 {
            self.active = false;
        }
        (x * self.gain_l, x * self.gain_r)
    }
}
