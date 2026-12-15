//! Stave Fracture — Devious Machines-inspired vocal formant & glitch synth instrument.
//!
//! Combines an 8-voice polyphonic formant-choir/sub synth with a dual-bandpass
//! vowel filter (`A → E → I → O → U`), rhythmic stutter chopper, octave shimmer,
//! wavefold drive, and stereo ping-pong scatter.

use stave::dsp::hz_of_key;
use stave::prelude::*;

const MAX_VOICES: usize = 8;
const MAX_DELAY_SAMPLES: usize = 48_000;

/// Formant vowel targets (F1 Hz, F2 Hz) for A, E, I, O, U.
const VOWELS: [(f32, f32); 5] = [
    (730.0, 1090.0), // A
    (530.0, 1840.0), // E
    (270.0, 2290.0), // I
    (570.0, 840.0),  // O
    (300.0, 870.0),  // U
];

#[derive(Params)]
pub struct FractureParams {
    pub output: FloatParam,
    pub bypass: BoolParam,
    pub vowel: FloatParam,
    pub stutter: FloatParam,
    pub rate: FloatParam,
    pub shimmer: FloatParam,
    pub drive: FloatParam,
    pub space: FloatParam,
    pub release: FloatParam,
}

impl Default for FractureParams {
    fn default() -> Self {
        // Ids are FOREVER: pick once, never reuse or renumber.
        FractureParams {
            output: FloatParam::new(ParamId(1), "Output", Range::linear(-24.0, 24.0))
                .unit(Unit::Db)
                .smooth(Smooth::ms(5.0)),
            bypass: BoolParam::bypass(ParamId(2), "Bypass"),
            vowel: FloatParam::new(ParamId(3), "Vowel", Range::linear(0.0, 1.0))
                .default(0.35)
                .smooth(Smooth::ms(10.0)),
            stutter: FloatParam::new(ParamId(4), "Stutter", Range::linear(0.0, 1.0))
                .default(0.35)
                .smooth(Smooth::ms(5.0)),
            rate: FloatParam::new(ParamId(5), "Rate", Range::linear(1.0, 24.0))
                .unit(Unit::Hz)
                .default(8.0)
                .smooth(Smooth::ms(10.0)),
            shimmer: FloatParam::new(ParamId(6), "Shimmer", Range::linear(0.0, 1.0))
                .default(0.55)
                .smooth(Smooth::ms(10.0)),
            drive: FloatParam::new(ParamId(7), "Drive", Range::linear(0.0, 1.0))
                .default(0.35)
                .smooth(Smooth::ms(5.0)),
            space: FloatParam::new(ParamId(8), "Space", Range::linear(0.0, 1.0))
                .default(0.45)
                .smooth(Smooth::ms(10.0)),
            release: FloatParam::new(ParamId(9), "Release", Range::linear(50.0, 3000.0))
                .unit(Unit::Ms)
                .default(450.0),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct VoiceState {
    active: bool,
    held: bool,
    key: i16,
    vel: f32,
    env: f32,
    phase_main: f32,
    phase_det: f32,
    phase_sub: f32,
    phase_oct: f32,
    inc: f32,
    age: u64,
}

/// Lightweight 2-pole state-variable bandpass filter for vocal formants.
#[derive(Clone, Copy, Default)]
struct SvfBand {
    ic1eq: f32,
    ic2eq: f32,
}

impl SvfBand {
    #[inline]
    fn process(&mut self, x: f32, g: f32, k: f32) -> f32 {
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = x - self.ic2eq;
        let v1 = a1 * self.ic1eq + a2 * v3;
        let v2 = self.ic2eq + a2 * self.ic1eq + a3 * v3;
        self.ic1eq = 2.0 * v1 - self.ic1eq;
        self.ic2eq = 2.0 * v2 - self.ic2eq;
        v1
    }
}

struct FractureCore {
    sample_rate: f32,
    voices: [VoiceState; MAX_VOICES],
    age_counter: u64,
    stutter_phase: f32,
    f1: [SvfBand; 2],
    f2: [SvfBand; 2],
    delay_l: Vec<f32>,
    delay_r: Vec<f32>,
    write_pos: usize,
}

impl FractureCore {
    fn new() -> Self {
        Self {
            sample_rate: 48_000.0,
            voices: [VoiceState::default(); MAX_VOICES],
            age_counter: 0,
            stutter_phase: 0.0,
            f1: [SvfBand::default(); 2],
            f2: [SvfBand::default(); 2],
            delay_l: vec![0.0; MAX_DELAY_SAMPLES],
            delay_r: vec![0.0; MAX_DELAY_SAMPLES],
            write_pos: 0,
        }
    }

    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8_000.0);
        let cap = (self.sample_rate as usize).max(1024);
        self.delay_l.resize(cap, 0.0);
        self.delay_r.resize(cap, 0.0);
        self.reset();
    }

    fn reset(&mut self) {
        self.delay_l.fill(0.0);
        self.delay_r.fill(0.0);
        self.write_pos = 0;
        self.stutter_phase = 0.0;
        self.age_counter = 0;
        self.voices = [VoiceState::default(); MAX_VOICES];
        self.f1 = [SvfBand::default(); 2];
        self.f2 = [SvfBand::default(); 2];
    }

    fn note_on(&mut self, key: i16, vel: f32) {
        self.age_counter += 1;
        let mut slot = 0;
        let mut oldest = u64::MAX;
        for (i, v) in self.voices.iter().enumerate() {
            if !v.active {
                slot = i;
                break;
            }
            if v.age < oldest {
                oldest = v.age;
                slot = i;
            }
        }
        let hz = hz_of_key(key);
        let v = &mut self.voices[slot];
        v.active = true;
        v.held = true;
        v.key = key;
        v.vel = vel;
        v.inc = hz / self.sample_rate;
        v.age = self.age_counter;
    }

    fn note_off(&mut self, key: i16) {
        for v in &mut self.voices {
            if v.active && v.held && v.key == key {
                v.held = false;
            }
        }
    }
}

#[inline]
fn poly_saw(p: f32) -> f32 {
    2.0 * p - 1.0
}

#[inline]
fn formant_freqs(t: f32) -> (f32, f32) {
    let scaled = t.clamp(0.0, 1.0) * 4.0;
    let idx = (scaled as usize).min(3);
    let frac = scaled - idx as f32;
    let (a1, a2) = VOWELS[idx];
    let (b1, b2) = VOWELS[idx + 1];
    (a1 + (b1 - a1) * frac, a2 + (b2 - a2) * frac)
}

pub struct Fracture {
    params: Arc<FractureParams>,
    output: Smoother,
    vowel: Smoother,
    stutter: Smoother,
    rate: Smoother,
    shimmer: Smoother,
    drive: Smoother,
    space: Smoother,
    core: FractureCore,
}

impl Plugin for Fracture {
    const INFO: Info = Info {
        id: "audio.bitdepth.fracture.vst3",
        name: "Fracture",
        vendor: "Bitdepth Audio",
        url: "",
        description: "Devious-style vocal formant & glitch stutter synth instrument.",
        features: &[Feature::Instrument, Feature::Synthesizer, Feature::Stereo],
        ..Info::INSTRUMENT
    };
    type Params = FractureParams;

    fn new(params: &Arc<FractureParams>, _telemetry: &Telemetry) -> Self {
        Fracture {
            params: params.clone(),
            output: Smoother::new(&params.output),
            vowel: Smoother::new(&params.vowel),
            stutter: Smoother::new(&params.stutter),
            rate: Smoother::new(&params.rate),
            shimmer: Smoother::new(&params.shimmer),
            drive: Smoother::new(&params.drive),
            space: Smoother::new(&params.space),
            core: FractureCore::new(),
        }
    }

    fn prepare(&mut self, env: &Environment) {
        self.output.prepare(env);
        self.vowel.prepare(env);
        self.stutter.prepare(env);
        self.rate.prepare(env);
        self.shimmer.prepare(env);
        self.drive.prepare(env);
        self.space.prepare(env);
        self.core.prepare(env.sample_rate as f32);
    }

    fn reset(&mut self) {
        self.core.reset();
    }

    fn tail(&self) -> Tail {
        let rel_s = (self.params.release.value() * 0.001).max(0.01);
        Tail::Samples(((rel_s * 14.0 + 2.0) * self.core.sample_rate) as u32)
    }

    fn process(&mut self, block: &mut Block<'_>) {
        let mut out_ramp = self.output.ramp(block, &self.params.output);
        let mut vowel_ramp = self.vowel.ramp(block, &self.params.vowel);
        let mut stut_ramp = self.stutter.ramp(block, &self.params.stutter);
        let mut rate_ramp = self.rate.ramp(block, &self.params.rate);
        let mut shim_ramp = self.shimmer.ramp(block, &self.params.shimmer);
        let mut drv_ramp = self.drive.ramp(block, &self.params.drive);
        let mut spc_ramp = self.space.ramp(block, &self.params.space);
        let rel_s = (self.params.release.value() * 0.001).max(0.01);
        let sr = self.core.sample_rate;
        let atk_coef = 1.0 / (0.004 * sr).max(1.0);
        let rel_coef = 1.0 - (-1.0 / (rel_s * sr)).exp();

        let cap = self.core.delay_l.len().max(1);
        let tap_l = (0.11 * sr) as usize % cap;
        let tap_r = (0.17 * sr) as usize % cap;

        let mut events = EventCursor::new(block.events());
        let core = &mut self.core;

        block.lanes::<2>().run(|fr| {
            for ev in events.due(fr.index()) {
                if let EventKind::Note(note) = ev.kind {
                    if note.kind == NoteKind::On && note.velocity > 0.0 {
                        core.note_on(note.key, note.velocity as f32);
                    } else {
                        core.note_off(note.key);
                    }
                }
            }

            let out_db = out_ramp.next();
            let vowel = vowel_ramp.next();
            let stutter = stut_ramp.next();
            let rate = rate_ramp.next();
            let shimmer = shim_ramp.next();
            let drive = drv_ramp.next();
            let space = spc_ramp.next();

            let mut sum_l = 0.0f32;
            let mut sum_r = 0.0f32;
            for v in &mut core.voices {
                if !v.active {
                    continue;
                }
                if v.held {
                    v.env += (1.0 - v.env) * atk_coef;
                } else {
                    v.env -= v.env * rel_coef;
                    if v.env < 1e-4 {
                        v.active = false;
                        v.env = 0.0;
                        continue;
                    }
                }
                v.phase_main = (v.phase_main + v.inc).fract();
                v.phase_det = (v.phase_det + v.inc * 1.007).fract();
                v.phase_sub = (v.phase_sub + v.inc * 0.5).fract();
                v.phase_oct = (v.phase_oct + v.inc * 2.0).fract();

                let core_l = poly_saw(v.phase_main) + 0.65 * poly_saw(v.phase_det);
                let core_r = poly_saw(v.phase_main) - 0.65 * poly_saw(v.phase_det);
                let sub = 0.75 * (v.phase_sub * core::f32::consts::TAU).sin();
                let oct = shimmer * 0.65 * poly_saw(v.phase_oct);
                let amp = v.env * v.vel * 0.18;
                sum_l += (core_l + sub + oct) * amp;
                sum_r += (core_r + sub + oct) * amp;
            }

            if fr.lanes() >= 2 {
                sum_l += fr.input(0);
                sum_r += fr.input(1);
            }

            core.stutter_phase = (core.stutter_phase + rate / sr).fract();
            let gate = if stutter > 0.001 {
                let shape = 0.53 + 0.47 * ((core.stutter_phase * core::f32::consts::TAU).cos() * 2.5).tanh();
                1.0 - stutter * (1.0 - shape)
            } else {
                1.0
            };
            sum_l *= gate;
            sum_r *= gate;

            if drive > 0.001 {
                let g = 1.0 + drive * 6.0;
                sum_l = (sum_l * g).tanh();
                sum_r = (sum_r * g).tanh();
            }

            let (f1_hz, f2_hz) = formant_freqs(vowel);
            let g1 = (core::f32::consts::PI * (f1_hz / sr).min(0.45)).tan();
            let g2 = (core::f32::consts::PI * (f2_hz / sr).min(0.45)).tan();
            let k = 0.35;
            let fl = core.f1[0].process(sum_l, g1, k) * 0.7 + core.f2[0].process(sum_l, g2, k) * 0.85;
            let fr_s = core.f1[1].process(sum_r, g1, k) * 0.7 + core.f2[1].process(sum_r, g2, k) * 0.85;
            sum_l = sum_l * 0.35 + fl * 0.95;
            sum_r = sum_r * 0.35 + fr_s * 0.95;

            let rl = (core.write_pos + cap - tap_l) % cap;
            let rr = (core.write_pos + cap - tap_r) % cap;
            let dl = core.delay_l[rl];
            let dr = core.delay_r[rr];
            let fb = 0.42 * space;
            core.delay_l[core.write_pos] = sum_l + dr * fb;
            core.delay_r[core.write_pos] = sum_r + dl * fb;
            core.write_pos = (core.write_pos + 1) % cap;

            let wet_l = sum_l + dl * space * 0.65;
            let wet_r = sum_r + dr * space * 0.65;

            let gain = if out_db == 0.0 { 1.0 } else { db_to_amp(out_db) };
            fr.write(0, wet_l * gain);
            fr.write(1, wet_r * gain);
        });
    }

    fn face(p: &FractureParams) -> Option<Face> {
        let theme = Theme::graphite();
        let header = row(vec![
            Title::new("FRACTURE").tagline("vocal formant · glitch synth").node(),
            Footswitch::bypass(p.bypass.bind()).compact().node(),
        ])
        .gap(theme.space(4))
        .align(Align::Start);

        let top_knobs = row(vec![
            Knob::new(p.vowel.bind()).large().node(),
            Knob::new(p.stutter.bind()).large().node(),
            Knob::new(p.rate.bind()).large().node(),
            Knob::new(p.shimmer.bind()).large().node(),
        ])
        .gap(theme.space(3));

        let bottom_knobs = row(vec![
            Knob::new(p.drive.bind()).node(),
            Knob::new(p.space.bind()).node(),
            Knob::new(p.release.bind()).node(),
            Knob::new(p.output.bind()).node(),
        ])
        .gap(theme.space(3));

        let body = column(vec![
            header,
            Plate::titled("FORMANT & GLITCH").around(top_knobs),
            Plate::titled("CHARACTER & OUTPUT").around(bottom_knobs),
        ])
        .gap(theme.space(3))
        .align(Align::Stretch);
        Some(Face::new(theme, Panel::default().around(body)))
    }
}

// The class ids are FOREVER (saved sessions key on them): add them to
// conformance/tests/identity.rs.
stave::export!(Fracture, vst3_class_ids: {
    component: [0x9ECD39D6, 0x40394937, 0x0B09C025, 0xE5D377BA],
    controller: [0x0A35BBEA, 0xB6278466, 0x4CBE7FB8, 0x14D7C470],
});
