//! One voice sounding: a drum hit (up to two layer takes, the velocity
//! crossfade, under a decay) or one melodic zone (pitched by key, looped,
//! filtered, under its envelopes), read at a seeded pitch through a
//! seeded tilt and a pan.
//!
//! A drum hit's arithmetic is Splinter's, operation for operation:
//! tests/fingerprint.rs in Splinter holds it bit-exact. Everything a drum
//! does not use (the filter, envelopes, loops, stereo) is skipped, not
//! computed as an identity.

use std::sync::Arc;

use crate::envelope::{Envelope, SILENT};
use crate::instrument::{Amp, FilterKind, Instrument, Off, Zone};
use crate::sample::Sample;
use crate::streaming::Bank;
use crate::{interp, layer_mix, Hit, NoteTag, Variation};

/// How an articulation is voiced right now (block rate, from params).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Voicing {
    /// Linear gain.
    pub gain: f32,
    /// Playback-rate ratio (2 = an octave up).
    pub pitch: f32,
    /// 0..=1: 1 lets the take ring as recorded; lower closes an
    /// exponential envelope over it ([`Amp::Decay`] zones).
    pub decay: f32,
    /// −1 (left) ..=1 (right), constant power.
    pub pan: f32,
}

impl Default for Voicing {
    fn default() -> Self {
        Self { gain: 1.0, pitch: 1.0, decay: 1.0, pan: 0.0 }
    }
}

/// Instrument-wide shaping of melodic zones (the sampler's macros): the
/// zones' own values, scaled and offset.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Shape {
    pub attack: f32,
    pub decay: f32,
    pub release: f32,
    pub sustain_db: f32,
    /// Octaves.
    pub cutoff: f32,
    /// dB.
    pub resonance: f32,
    /// Scales every filter envelope's depth.
    pub filter_env: f32,
    /// 0 = every velocity at full level, 1 = the zones' curves.
    pub velocity: f32,
}

impl Default for Shape {
    fn default() -> Self {
        Self { attack: 1.0, decay: 1.0, release: 1.0, sustain_db: 0.0, cutoff: 0.0, resonance: 0.0, filter_env: 1.0, velocity: 1.0 }
    }
}

/// The decay envelope's time constant for a decay control `d` (< 1):
/// 15 ms at 0, 6 s just under 1 (exponential in between).
pub fn decay_tau_s(d: f32) -> f32 {
    0.015 * 400f32.powf(d.clamp(0.0, 1.0))
}

#[derive(Copy, Clone, Debug, Default)]
struct Read {
    zone: u32,
    gain: f32,
}

/// Fade-out of a stolen voice, seconds.
const STEAL_S: f32 = 0.002;
/// The shelf corner of the per-hit tilt.
const TILT_HZ: f32 = 2_000.0;
/// Gain and pan glide (block-rate targets, no zipper).
const GLIDE_S: f32 = 0.005;
/// Frames between filter retunes (cutoff modulation).
const CONTROL_FRAMES: u32 = 16;

/// A loop while it plays, in sample frames.
#[derive(Copy, Clone, Debug)]
struct Looping {
    end: f64,
    len: f64,
    xfade: f64,
    sustain: bool,
    /// Released inside the crossfade tail: leave the loop at the wrap.
    exit_at_wrap: bool,
}

#[derive(Copy, Clone, Debug)]
struct Filter {
    kind: FilterKind,
    svf: [stave_dsp::Svf; 2],
    one_pole: [f32; 2],
    /// Hz before the envelope; cents of envelope at full.
    base_hz: f32,
    q: f32,
    env: Envelope,
    env_depth: f32,
    count: u32,
    coef: f32,
}

/// A voice's view of its streaming slot: the run of frames it asked for.
#[derive(Clone, Default)]
struct Ring {
    bank: Option<Arc<Bank>>,
    slot: usize,
    gen: u32,
    /// The run: frames `start..end` of the sample stream through the slot.
    start: u64,
    end: u64,
    on: bool,
    /// Frames of the run published, as last read.
    avail: u64,
    /// A frame was not there this tick.
    missing: bool,
}

impl core::fmt::Debug for Ring {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Ring {{ slot: {}, run: {}..{} ({}) }}", self.slot, self.start, self.end, self.on)
    }
}

impl Ring {
    /// Stream `sample`'s frames from the first one past those resident at
    /// `from`, to `to`; nothing when they are all resident.
    fn ask(&mut self, s: &Sample, sample: u32, from: usize, to: usize) {
        let Some(bank) = self.bank.as_ref() else { return };
        let start = s.resident_until(from);
        if s.file.is_none() || start >= to {
            self.on = false;
            return;
        }
        self.gen = bank.request(self.slot, sample, start as u64, to as u64);
        self.start = start as u64;
        self.end = to as u64;
        self.avail = 0;
        self.on = true;
    }

    /// Play on from `from` to `to`: the run streaming now goes on (its
    /// frames stay good) when it holds `from`; otherwise a new run.
    fn continue_to(&mut self, s: &Sample, sample: u32, from: usize, to: usize) {
        match self.bank.as_ref() {
            Some(b) if self.on && self.start <= from as u64 && (from as u64) < self.end => {
                b.extend(self.slot, to as u64);
                self.end = to as u64;
            }
            _ => self.ask(s, sample, from, to),
        }
    }

    /// Channel `c` of frame `j`: resident, streamed, or (late) silence.
    #[inline]
    fn fetch(&mut self, s: &Sample, j: isize, c: usize) -> f32 {
        if let Some(v) = s.resident(j, c) {
            return v;
        }
        let k = j as u64;
        match self.bank.as_ref() {
            Some(b) if self.on && k >= self.start && k < self.end => {
                b.frame(self.slot, self.gen, k - self.start, c, &mut self.avail).unwrap_or_else(|| {
                    self.missing = true;
                    0.0
                })
            }
            _ => {
                self.missing = true;
                0.0
            }
        }
    }

    /// The read at `pos` from one contiguous piece (memory or the ring),
    /// when there is one; `limit` = a loop end the window must not cross.
    #[inline]
    fn fast(&mut self, s: &Sample, c: usize, pos: f64, step: f64, limit: Option<isize>) -> Option<f32> {
        let (first, n) = interp::span(pos, step);
        if limit.is_some_and(|e| first + n as isize > e) {
            return None;
        }
        if let Some((base, x)) = s.contiguous(first, n) {
            return interp::read_from(x, base, usize::from(s.channels), c, pos, step);
        }
        let b = self.bank.as_ref()?;
        if !self.on || first < self.start as isize || first as u64 + n as u64 > self.end {
            return None;
        }
        let k = first as u64 - self.start;
        let x = b.window(self.slot, self.gen, k, n, &mut self.avail)?;
        interp::read_from(x, first, b.channels(), c, pos, step)
    }

    /// After a tick at `pos`: release what is behind, count a late frame.
    #[inline]
    fn settle(&mut self, pos: f64) {
        let Some(b) = self.bank.as_ref() else { return };
        if self.on {
            let lowest = (pos.floor() as i64 - interp::HALF as i64).max(0) as u64;
            b.consume(self.slot, self.gen, lowest.saturating_sub(self.start));
        }
        if self.missing {
            b.underrun(1);
            self.missing = false;
        }
    }
}

#[derive(Clone, Debug)]
pub struct SampleVoice {
    active: bool,
    pub(crate) articulation: u16,
    pub(crate) piece: u16,
    pub(crate) tag: NoteTag,
    /// Between note-on and note-off.
    pub(crate) held: bool,
    /// Note-off arrived while the sustain pedal was down.
    pub(crate) sustained: bool,
    pub(crate) off_by: u32,
    off: Off,
    pub(crate) bus: u8,
    reads: [Read; 2],
    stereo: bool,
    pos: f64,
    step: f64,
    /// A zone's step before bend.
    base_step: f64,
    end: f64,
    looping: Option<Looping>,
    one_shot: bool,
    /// Onset jitter still to wait, frames.
    wait: u32,
    /// Allocation order (oldest steals first among equals).
    pub(crate) age: u64,
    env: f32,
    env_mul: f32,
    /// A melodic zone's amp envelope (`None`: a drum's decay).
    amp: Option<Envelope>,
    filter: Option<Filter>,
    /// Variation's ring factor and position's darkening, kept to re-voice
    /// the decay while the hit rings.
    decay_scale: f32,
    tilt_lp: f32,
    tilt_lp_r: f32,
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
    ring: Ring,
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
            tag: NoteTag::NONE,
            held: false,
            sustained: false,
            off_by: 0,
            off: Off::Fade(crate::instrument::KIT_CHOKE_S),
            bus: 0,
            reads: [Read::default(); 2],
            stereo: false,
            pos: 0.0,
            step: 1.0,
            base_step: 1.0,
            end: 0.0,
            looping: None,
            one_shot: true,
            wait: 0,
            age: 0,
            env: 1.0,
            env_mul: 1.0,
            amp: None,
            filter: None,
            decay_scale: 1.0,
            tilt_lp: 0.0,
            tilt_lp_r: 0.0,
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
            ring: Ring::default(),
        }
    }

    /// Stream through `bank`'s slot `slot` (allocates nothing).
    pub fn attach(&mut self, bank: Arc<Bank>, slot: usize) {
        self.ring = Ring { bank: Some(bank), slot, ..Ring::default() };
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
        self.tilt_lp_r = 0.0;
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
        let left = if self.looping.is_some() {
            1.0
        } else if self.end > 0.0 {
            (1.0 - self.pos / self.end).max(0.0) as f32
        } else {
            0.0
        };
        let env = self.amp.as_ref().map_or(self.env, Envelope::level);
        env * self.fade * self.hit_gain * (self.target_l + self.target_r) * 0.5 * left
    }

    fn begin(&mut self, articulation: u16, piece: u16, tag: NoteTag, age: u64) {
        self.fade = 1.0;
        self.fade_step = 0.0;
        self.tilt_lp = 0.0;
        self.tilt_lp_r = 0.0;
        self.articulation = articulation;
        self.piece = piece;
        self.tag = tag;
        self.held = true;
        self.sustained = false;
        self.age = age;
    }

    /// Start drum `hit` on a [`Layering::Centres`] articulation whose
    /// take per layer the pool chose, at `voicing`.
    ///
    /// [`Layering::Centres`]: crate::Layering::Centres
    #[allow(clippy::too_many_arguments)]
    pub fn start_hit(&mut self, inst: &Instrument, hit: &Hit, tag: NoteTag, take: usize, voicing: Voicing, var: Variation, age: u64) {
        let slots = inst.slots_of(usize::from(hit.articulation));
        let mix = layer_mix(slots.len(), hit.velocity);
        let pick = |layer: usize| -> u32 { slots[layer].takes[take % slots[layer].takes.len()] };
        self.reads = [Read { zone: pick(mix.lower), gain: mix.lower_gain }, Read { zone: pick(mix.upper), gain: mix.upper_gain }];
        let len_of = |r: &Read| inst.samples[inst.zones[r.zone as usize].sample as usize].len();
        let z0 = &inst.zones[self.reads[0].zone as usize];
        let t0 = &inst.samples[z0.sample as usize];
        let pitch = voicing.pitch * (var.cents / 1_200.0).exp2();
        self.step = f64::from(t0.rate / self.sample_rate * pitch);
        self.end = self.reads.iter().map(len_of).max().unwrap_or(0) as f64;
        self.pos = 0.0;
        self.stereo = false;
        self.looping = None;
        self.one_shot = true;
        self.amp = None;
        self.filter = None;
        self.off = z0.off;
        self.off_by = z0.off_by;
        self.bus = z0.bus;
        self.wait = (var.onset_s * self.sample_rate) as u32;
        let position = hit.position.clamp(0.0, 1.0);
        // Off the sweet spot: darker (−3 dB of shelf) and a touch quieter.
        self.tilt = 10f32.powf((var.tilt_db - 3.0 * position) / 20.0) - 1.0;
        self.hit_gain = 10f32.powf((var.gain_db - 1.5 * position) / 20.0);
        self.decay_scale = var.decay;
        self.env = 1.0;
        self.set_decay(voicing.decay);
        self.begin(hit.articulation, hit.piece, tag, age);
        self.set_voicing(voicing);
        self.gain_l = self.target_l;
        self.gain_r = self.target_r;
        self.active = true;
    }

    /// Start one zone ([`Layering::Ranges`]): `key` (fractional, for
    /// pitch tracking), `velocity` 0..=1, `gain` the slot's crossfade and
    /// any release-trigger attenuation, `bend` semitones.
    ///
    /// [`Layering::Ranges`]: crate::Layering::Ranges
    #[allow(clippy::too_many_arguments)]
    pub fn start_zone(
        &mut self,
        inst: &Instrument,
        zone: u32,
        start: &ZoneStart,
        voicing: Voicing,
        shape: &Shape,
        var: Variation,
        age: u64,
    ) {
        let z: &Zone = &inst.zones[zone as usize];
        let s = &inst.samples[z.sample as usize];
        self.reads = [Read { zone, gain: 1.0 }, Read { zone, gain: 0.0 }];
        self.stereo = s.channels == 2;
        let cents = (start.key - z.root) * z.keytrack + z.tune + var.cents;
        let pitch = voicing.pitch * (cents / 1_200.0).exp2();
        self.base_step = f64::from(s.rate / self.sample_rate * pitch);
        self.step = self.base_step * f64::from(start.bend / 12.0).exp2();
        self.pos = f64::from(z.offset);
        self.end = f64::from(z.end);
        self.looping = z.looping.map(|l| Looping {
            end: f64::from(l.end),
            len: f64::from(l.len()),
            xfade: f64::from(l.xfade),
            sustain: l.sustain,
            exit_at_wrap: false,
        });
        self.one_shot = z.one_shot;
        self.off = z.off;
        self.off_by = z.off_by;
        self.bus = z.bus;
        let until = z.looping.map_or(z.end as usize, |l| (l.start - l.xfade) as usize);
        self.ring.ask(s, z.sample, z.offset as usize, until);
        self.wait = (var.onset_s * self.sample_rate) as u32;
        self.tilt = 10f32.powf(var.tilt_db / 20.0) - 1.0;
        let vel = 1.0 - shape.velocity.clamp(0.0, 1.0) * (1.0 - z.vel_curve.gain(start.velocity));
        self.hit_gain = 10f32.powf(var.gain_db / 20.0) * z.gain * vel * start.gain;
        self.decay_scale = var.decay;
        self.env = 1.0;
        match z.amp {
            Amp::Decay => {
                self.amp = None;
                self.set_decay(voicing.decay);
            }
            Amp::Envelope(spec) => {
                self.env_mul = 1.0;
                let spec = spec.shaped(shape.attack, shape.decay, shape.release, shape.sustain_db);
                self.amp = Some(Envelope::start(&spec, self.sample_rate));
            }
        }
        self.filter = z.filter.map(|f| {
            let cents = f.keytrack * (start.key - 60.0) + f.veltrack * start.velocity;
            let base_hz = f.cutoff_hz * (cents / 1_200.0 + shape.cutoff).exp2();
            let q = core::f32::consts::FRAC_1_SQRT_2 * 10f32.powf((f.resonance_db + shape.resonance) / 20.0);
            let mut svf = stave_dsp::Svf::new(stave_dsp::units::Hz::new(base_hz), q);
            stave_dsp::Stage::prepare(&mut svf, self.sample_rate);
            Filter {
                kind: f.kind,
                svf: [svf; 2],
                one_pole: [0.0; 2],
                base_hz,
                q,
                env: Envelope::start(&f.env, self.sample_rate),
                env_depth: f.env_depth * shape.filter_env,
                count: 0,
                coef: 0.0,
            }
        });
        let mut v = voicing;
        v.pan = (v.pan + z.pan).clamp(-1.0, 1.0);
        self.begin(start.articulation, start.piece, start.tag, age);
        self.set_voicing(v);
        self.gain_l = self.target_l;
        self.gain_r = self.target_r;
        self.active = true;
    }

    /// Re-voice a sounding voice (level, pan and decay follow the knobs;
    /// pitch is the stroke's and stays).
    pub fn set_voicing(&mut self, v: Voicing) {
        let pan = v.pan.clamp(-1.0, 1.0);
        if self.stereo {
            // A stereo zone balances: the far side falls, the near holds.
            self.target_l = v.gain * (1.0 - pan).min(1.0);
            self.target_r = v.gain * (1.0 + pan).min(1.0);
        } else {
            let angle = (pan + 1.0) * core::f32::consts::FRAC_PI_4;
            self.target_l = v.gain * angle.cos();
            self.target_r = v.gain * angle.sin();
        }
        if self.amp.is_none() {
            self.set_decay(v.decay);
        }
    }

    fn set_decay(&mut self, decay: f32) {
        let d = decay * self.decay_scale;
        self.env_mul = if d >= 1.0 { 1.0 } else { (-1.0 / (decay_tau_s(d) * self.sample_rate)).exp() };
    }

    /// Fade out over `seconds`.
    fn fade_over(&mut self, seconds: f32) {
        if !self.active {
            return;
        }
        let len = seconds * self.sample_rate;
        let step = 1.0 / len.max(1.0);
        // Never slow a fade already running faster.
        self.fade_step = self.fade_step.max(step);
    }

    /// Fade out for a steal (2 ms) or a choke (the zone's off mode).
    pub fn fade_out(&mut self, inst: &Instrument, steal: bool) {
        if steal {
            self.fade_over(STEAL_S);
            return;
        }
        match self.off {
            Off::Fade(s) => self.fade_over(s),
            Off::Release => self.release(inst),
        }
    }

    /// Leave the loop: play on to the zone's end, streaming what is not
    /// resident.
    fn exit_loop(&mut self, inst: &Instrument) {
        self.looping = None;
        let z = &inst.zones[self.reads[0].zone as usize];
        // From the first frame the interpolator still reads.
        let from = (self.pos.floor() as i64 - interp::HALF as i64).max(0) as usize;
        self.ring.continue_to(&inst.samples[z.sample as usize], z.sample, from, z.end as usize);
    }

    /// Note-off: a melodic zone enters its release (and leaves a sustain
    /// loop); a one-shot rings on.
    pub fn release(&mut self, inst: &Instrument) {
        self.held = false;
        if self.one_shot {
            return;
        }
        if let Some(l) = self.looping.as_mut() {
            if l.sustain {
                if self.pos >= l.end - l.xfade && l.xfade > 0.0 {
                    l.exit_at_wrap = true;
                } else {
                    self.exit_loop(inst);
                }
            }
        }
        if let Some(a) = self.amp.as_mut() {
            a.release();
        }
        if let Some(f) = self.filter.as_mut() {
            f.env.release();
        }
    }

    /// Bend a melodic zone to `semitones` (a drum hit keeps its stroke's
    /// pitch).
    pub fn set_bend(&mut self, semitones: f32) {
        if self.active && self.amp.is_some() {
            self.step = self.base_step * f64::from(semitones / 12.0).exp2();
        }
    }

    /// Channel `c` at the voice's position: through the loop's wrap (and
    /// its crossfade), from memory or the stream.
    #[inline]
    fn read(&mut self, inst: &Instrument, c: usize) -> f32 {
        let z = &inst.zones[self.reads[0].zone as usize];
        let s = &inst.samples[z.sample as usize];
        let ring = &mut self.ring;
        let (pos, step) = (self.pos, self.step);
        match self.looping {
            Some(l) if !l.exit_at_wrap || pos < l.end => {
                let (end, len) = (l.end as isize, l.len as isize);
                let wrapped = |ring: &mut Ring, p: f64| {
                    ring.fast(s, c, p, step, Some(end))
                        .unwrap_or_else(|| interp::read(|j| ring.fetch(s, if j >= end { j - len } else { j }, c), p, step))
                };
                let tail = l.end - l.xfade;
                if l.xfade > 0.0 && pos >= tail {
                    // Equal gain: a loop's two ends are the same sound,
                    // correlated, so their sum holds level linearly.
                    let g_in = ((pos - tail) / l.xfade) as f32;
                    let a = wrapped(ring, pos);
                    let back = pos - l.len;
                    let b = ring.fast(s, c, back, step, None).unwrap_or_else(|| interp::read(|j| ring.fetch(s, j, c), back, step));
                    a * (1.0 - g_in) + b * g_in
                } else {
                    wrapped(ring, pos)
                }
            }
            _ => ring.fast(s, c, pos, step, None).unwrap_or_else(|| interp::read(|j| ring.fetch(s, j, c), pos, step)),
        }
    }

    /// The next stereo frame, and the bus it goes to; the voice idles
    /// itself when it ends.
    #[inline]
    pub fn tick(&mut self, inst: &Instrument) -> (f32, f32) {
        if !self.active {
            return (0.0, 0.0);
        }
        if self.wait > 0 {
            self.wait -= 1;
            return (0.0, 0.0);
        }
        if self.amp.is_none() && self.looping.is_none() && !self.stereo && self.filter.is_none() {
            return self.tick_drum(inst);
        }
        self.tick_zone(inst)
    }

    /// Splinter's arithmetic, unchanged.
    #[inline]
    fn tick_drum(&mut self, inst: &Instrument) -> (f32, f32) {
        let mut x = 0.0;
        for r in &self.reads {
            if r.gain != 0.0 {
                let s = &inst.samples[inst.zones[r.zone as usize].sample as usize];
                x += r.gain * s.at(self.pos, 0, self.step);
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

    #[inline]
    fn tick_zone(&mut self, inst: &Instrument) -> (f32, f32) {
        let mut l = self.read(inst, 0);
        let mut r = if self.stereo { self.read(inst, 1) } else { l };
        self.pos += self.step;
        if let Some(lp) = self.looping {
            if self.pos >= lp.end {
                self.pos -= lp.len;
                if lp.exit_at_wrap {
                    self.exit_loop(inst);
                }
            }
        }
        self.ring.settle(self.pos);
        self.tilt_lp += self.tilt_coef * (l - self.tilt_lp);
        l += self.tilt * (l - self.tilt_lp);
        if self.stereo {
            self.tilt_lp_r += self.tilt_coef * (r - self.tilt_lp_r);
            r += self.tilt * (r - self.tilt_lp_r);
        } else {
            r = l;
        }
        if let Some(f) = self.filter.as_mut() {
            let fe = f.env.tick();
            if f.count == 0 {
                let hz = f.base_hz * (fe * f.env_depth / 1_200.0).exp2();
                let hz = hz.clamp(10.0, 0.49 * self.sample_rate);
                for s in f.svf.iter_mut() {
                    s.set(stave_dsp::units::Hz::new(hz), f.q);
                }
                f.coef = 1.0 - (-core::f32::consts::TAU * hz / self.sample_rate).exp();
            }
            f.count = (f.count + 1) % CONTROL_FRAMES;
            let run = |f: &mut Filter, c: usize, x: f32| -> f32 {
                match f.kind {
                    FilterKind::Lowpass1 => {
                        f.one_pole[c] += f.coef * (x - f.one_pole[c]);
                        f.one_pole[c]
                    }
                    FilterKind::Lowpass2 => f.svf[c].taps(x).lp,
                    FilterKind::Highpass2 => f.svf[c].taps(x).hp,
                    FilterKind::Bandpass2 => f.svf[c].taps(x).bp,
                }
            };
            l = run(f, 0, l);
            r = if self.stereo { run(f, 1, r) } else { l };
        }
        let env = match self.amp.as_mut() {
            Some(a) => a.tick(),
            None => {
                let e = self.env;
                self.env *= self.env_mul;
                e
            }
        };
        let g = env * self.fade * self.hit_gain;
        if self.fade_step > 0.0 {
            self.fade -= self.fade_step;
        }
        self.gain_l += self.glide * (self.target_l - self.gain_l);
        self.gain_r += self.glide * (self.target_r - self.gain_r);
        let ended = match self.amp.as_ref() {
            Some(a) => a.done(),
            None => self.env < SILENT,
        };
        if (self.looping.is_none() && self.pos >= self.end) || ended || self.fade <= 0.0 {
            self.active = false;
        }
        (l * g * self.gain_l, r * g * self.gain_r)
    }
}

/// Where a zone voice starts from (the pool's resolved trigger).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ZoneStart {
    pub articulation: u16,
    pub piece: u16,
    pub tag: NoteTag,
    pub key: f32,
    pub velocity: f32,
    /// Crossfade and release-trigger attenuation, linear.
    pub gain: f32,
    /// Semitones of bend at the start.
    pub bend: f32,
}
