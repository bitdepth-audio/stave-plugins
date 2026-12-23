//! The fracture ENGINE. The engine is its COMPONENTS; `process` below is
//! the whole dance:
//! * `voice.rs` — `ChoirVoice`: one note (saws, sub, shimmer, envelope),
//!   eight of them under a quietest-steal `VoiceRack`, built on
//!   `osc.rs` (`Saw`, band-limited).
//! * `stutter.rs` — `Stutter`: the chopper.
//! * `drive.rs` — `fold`: the wavefolder.
//! * `formant.rs` — `Formant`: the vowel filter (the mouth).
//! * `scatter.rs` — `Scatter`: the stereo ping-pong.
//! * `telemetry.rs` — `FractureTaps`: the gate and the vowel, out.
//!
//! Per frame: host events at their offsets (notes into the rack, the
//! player's controllers into `Expression`); the voices' shared settings
//! when they moved; the rack's sum, scaled for headroom; then the chop,
//! the fold, the mouth and the scatter; OUTPUT; a soft ceiling, so no
//! chord, however dense, leaves above 0 dBFS.
//!
//! Every continuous knob is smoothed (`Controls`); ATTACK and RELEASE
//! are envelope times, re-voiced at block rate without touching a
//! sounding note's level. EXPRESSION (docs/controls.md): the sustain
//! pedal holds released notes; pitch bend moves every voice ±2
//! semitones; the mod wheel and aftertouch lean the vowel toward U. The
//! bend and the lean glide over ~5 ms, so a stepped controller never
//! clicks.

use stave::dsp::{hz_of_key, AdsrConfig, Steal, VoiceEvent, VoiceRack};
use stave::expression::DEFAULT_BEND_SEMITONES;
use stave::prelude::*;

use crate::params::FractureParams;

mod drive;
mod formant;
mod osc;
mod scatter;
mod stutter;
mod telemetry;
mod voice;

pub use self::formant::{damping, formants, response, LETTERS};
use self::formant::Formant;
use self::scatter::Scatter;
pub use self::stutter::shape as gate_shape;
use self::stutter::Stutter;
pub use self::telemetry::FractureTaps;
use self::voice::{ChoirVoice, Controls as VoiceControls};

const MAX_VOICES: usize = 8;
/// The rack's sum into the effects: −16.5 dB a voice, so a four-note
/// mezzo chord through the mouth's formant peaks sits well under the
/// ceiling's knee; the ceiling is a safety, not the sound.
const VOICE_GAIN: f32 = 0.15;
/// DETUNE's span: each side saw this many cents from the note at full.
const DETUNE_CENTS: f32 = 30.0;
/// How far the mod wheel (or aftertouch) at full leans the vowel: this
/// share of the way from the knob to U.
const LEAN: f32 = 0.6;
/// The bend's and the lean's glide (s).
const EXPRESSION_GLIDE_S: f32 = 0.005;
/// The soft ceiling: unity below the knee, then a tanh into 1.0 with
/// its slope continuous at the knee.
const KNEE: f32 = 0.7;

#[inline]
fn ceiling(x: f32) -> f32 {
    let a = x.abs();
    if a <= KNEE {
        x
    } else {
        let room = 1.0 - KNEE;
        (KNEE + room * ((a - KNEE) / room).tanh()).copysign(x)
    }
}

#[derive(Smoothers)]
#[smoothers(params = FractureParams)]
struct Controls {
    output: Smoother,
    vowel: Smoother,
    focus: Smoother,
    stutter: Smoother,
    rate: Smoother,
    edge: Smoother,
    shimmer: Smoother,
    drive: Smoother,
    scatter: Smoother,
    detune: Smoother,
    sub: Smoother,
}

/// The player's controllers as heard: glided bend (semitones) and lean.
#[derive(Clone, Copy, Default)]
struct Played {
    bend: f32,
    lean: f32,
}

pub struct Fracture {
    params: Arc<FractureParams>,
    controls: Controls,
    sample_rate: f32,
    rack: VoiceRack<ChoirVoice, MAX_VOICES>,
    /// ATTACK and RELEASE re-voice the envelopes only when they move;
    /// reset in prepare (a re-prepare wipes what the params can't see).
    envelope: Watch<2>,
    expression: Expression,
    played: Played,
    glide: f32,
    /// What the voices were last handed.
    sent: VoiceControls,
    stutter: Stutter,
    formant: Formant,
    scatter: Scatter,
    taps: FractureTaps,
}

impl Plugin for Fracture {
    const INFO: Info = Info {
        id: "audio.bitdepth.fracture.vst3",
        name: "Fracture",
        vendor: "Bitdepth Audio",
        url: "",
        description: "A formant choir synth: a vowel filter, a stutter chopper, octave shimmer, wavefold drive and ping-pong scatter.",
        features: &[Feature::Instrument, Feature::Synthesizer, Feature::Stereo],
        ..Info::INSTRUMENT
    };
    /// Measured (perf check, release, M1 build host), ns a sample a
    /// channel: the searched worst knobs (eight voices, the fold, the
    /// mouth and the scatter all working) ~130–175 between runs. The
    /// budget leaves a slower machine room.
    const CPU_BUDGET: Budget = Budget::per_channel(300.0);
    /// An instrument: no audio in, stereo out. Stated: left at the
    /// default (stereo in and out) the plugin read an input bus no host
    /// gives an instrument.
    const LAYOUTS: &'static [Layout] = &[Layout::INSTRUMENT];
    type Params = FractureParams;

    fn controls(params: &Self::Params) -> stave::Controls {
        stave::Controls::from_params(params)
    }

    fn new(params: &Arc<FractureParams>, telemetry: &Telemetry) -> Self {
        Self {
            controls: Controls::new(params),
            params: params.clone(),
            sample_rate: 48_000.0,
            rack: VoiceRack::new(Steal::Quietest, |_| ChoirVoice::new()),
            envelope: Watch::new(),
            expression: Expression::new(),
            played: Played::default(),
            glide: 1.0,
            sent: VoiceControls::default(),
            stutter: Stutter::new(),
            formant: Formant::new(),
            scatter: Scatter::new(),
            taps: FractureTaps::new(telemetry),
        }
    }

    fn prepare(&mut self, env: &Environment) {
        self.sample_rate = env.sample_rate;
        self.controls.prepare(env);
        self.rack.prepare(env.sample_rate);
        self.stutter.prepare(env.sample_rate);
        self.formant.prepare(env.sample_rate);
        self.scatter.prepare(env.sample_rate);
        self.glide = 1.0 - (-1.0 / (EXPRESSION_GLIDE_S * env.sample_rate)).exp();
        self.envelope.reset();
        self.reset();
    }

    fn reset(&mut self) {
        self.rack.reset();
        self.expression.reset();
        self.played = Played::default();
        self.sent = VoiceControls::default();
        for v in self.rack.voices_mut() {
            v.controls = self.sent;
        }
        self.stutter.restart();
        self.formant.reset();
        self.scatter.reset();
    }

    fn process(&mut self, block: &mut Block<'_>) {
        let p = &*self.params;
        if self.envelope.changed([&p.attack, &p.release]) {
            let config = AdsrConfig {
                attack_ms: p.attack.value(),
                decay_ms: 50.0,
                sustain: 1.0,
                release_ms: p.release.value(),
            };
            for v in self.rack.voices_mut() {
                v.set_envelope(&config);
            }
        }

        let ControlsRamps {
            output: mut output_ramp,
            vowel: mut vowel_ramp,
            focus: mut focus_ramp,
            stutter: mut stutter_ramp,
            rate: mut rate_ramp,
            edge: mut edge_ramp,
            shimmer: mut shimmer_ramp,
            drive: mut drive_ramp,
            scatter: mut scatter_ramp,
            detune: mut detune_ramp,
            sub: mut sub_ramp,
        } = self.controls.ramp(block, p);
        let (rack, expression, played, sent) = (&mut self.rack, &mut self.expression, &mut self.played, &mut self.sent);
        let (stutter, formant, scatter) = (&mut self.stutter, &mut self.formant, &mut self.scatter);
        let glide = self.glide;
        let mut notes = EventCursor::new(block.events());
        let (mut gate, mut vowel_now) = (1.0f32, p.vowel.value());

        block.lanes::<2>().run(|fr| {
            for event in notes.due(fr.index()) {
                let idle = rack.active_voices() == 0;
                if let Some(VoiceEvent::On { .. }) = stave::play(rack, expression, event, hz_of_key) {
                    if idle {
                        stutter.restart();
                    }
                }
            }

            // The player's pitch and lean, glided.
            let bend = expression.bend_semitones(DEFAULT_BEND_SEMITONES) as f32;
            let lean = expression.mod_wheel.max(expression.pressure) as f32;
            played.bend = approach(played.bend, bend, glide);
            played.lean = approach(played.lean, lean, glide);

            // The voices' shared settings, handed on only when they moved.
            let now = VoiceControls {
                bend: (played.bend / 12.0).exp2(),
                spread: (detune_ramp.next() * DETUNE_CENTS / 1200.0).exp2(),
                sub: sub_ramp.next(),
                shimmer: shimmer_ramp.next(),
            };
            if now != *sent {
                *sent = now;
                for v in rack.voices_mut() {
                    v.controls = now;
                }
            }

            let (l, r) = rack.tick();
            let mut y = [l * VOICE_GAIN, r * VOICE_GAIN];

            gate = stutter.tick(stutter_ramp.next(), rate_ramp.next(), edge_ramp.next());
            let drive = drive_ramp.next();
            for s in &mut y {
                *s = drive::fold(*s * gate, drive);
            }

            let vowel = vowel_ramp.next();
            vowel_now = vowel + LEAN * played.lean * (1.0 - vowel);
            formant.set(vowel_now, focus_ramp.next());
            y = formant.tick(y);
            y = scatter.tick(y, scatter_ramp.next());

            let db = output_ramp.next();
            let g = if db == 0.0 { 1.0 } else { db_to_amp(db) };
            fr.write(0, ceiling(y[0] * g));
            fr.write(1, ceiling(y[1] * g));
        });

        self.taps.publish(gate, vowel_now);
    }

    /// Honest from the knobs: the longest a released note rings (its
    /// release parks at −80 dB, ≈ 9.3 τ), then the scatter's echoes.
    fn tail(&self) -> Tail {
        let release_s = self.params.release.value() * 0.001 * 9.3;
        Tail::Samples(((release_s + Scatter::tail_seconds()) * self.sample_rate) as u32)
    }

    fn face(params: &FractureParams) -> Option<Face> {
        Some(crate::editor::face(params))
    }

    fn presets(params: &FractureParams) -> Vec<Preset> {
        crate::presets::presets(params)
    }
}

/// `v` one glide step toward `target`, landing exactly once it is close.
#[inline]
fn approach(v: f32, target: f32, coef: f32) -> f32 {
    let next = v + coef * (target - v);
    if (next - target).abs() < 1e-6 {
        target
    } else {
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ceiling_is_unity_below_the_knee_and_bounded_above() {
        assert_eq!(ceiling(0.5), 0.5);
        assert_eq!(ceiling(-0.7), -0.7);
        for x in [0.71f32, 1.0, 3.0, 100.0] {
            let y = ceiling(x);
            assert!(y > KNEE && y <= 1.0, "{x} → {y}");
            assert_eq!(ceiling(-x), -y);
        }
        // Slope continuous at the knee.
        let d = (ceiling(KNEE + 1e-3) - KNEE) / 1e-3;
        assert!((d - 1.0).abs() < 1e-2, "{d}");
    }
}
