//! `impl Plugin for Timber`: bridges General MIDI, Superior Drummer 3, MPE
//! per-note expression, and host MIDI controllers to `drumcore::DrumKit`.
//!
//! Controller mapping (`docs/controls.md`):
//! - **Pitch bend**: bends the entire kit ±2 semitones smoothly.
//! - **MIDI CC 4 (Foot Controller)**: plays the hi-hat pedal continuously
//!   (including foot-chick strikes on fast stomps).
//! - **Mod wheel (CC 1) / Aftertouch**: opens the hi-hat pedal dynamically
//!   away from the `PEDAL` knob and adds subtle live room energy.
//! - **Sustain pedal (CC 64)**: lets cymbals and toms ring 1.45× longer.
//! - **Per-note Timbre (MPE / MIDI 2.0)**: shifts strike position from centre
//!   toward rim/edge per hit.

use drumcore::{DrumKit, MicMix, PieceId, Voicing};
use stave::expression::{Expression, DEFAULT_BEND_SEMITONES};
use stave::prelude::*;
use stave::{ExpressionKind, NoteExpressionKind};

use crate::params::{TimberParams, COUNT};

const KIT_GAIN: f32 = 0.42;
const TONE_HZ: f32 = 1_000.0;
/// Control-rate sub-block stride (samples) for zipper-free voicing updates.
const CTRL_STEP: usize = 8;

#[derive(Taps)]
pub struct TimberTaps {
    pub active: Tap,
    pub kick: Tap,
    pub snare: Tap,
    pub rim: Tap,
    pub tomlo: Tap,
    pub tommid: Tap,
    pub tomhi: Tap,
    pub hihat: Tap,
    pub ride: Tap,
    pub crash: Tap,
    pub clap: Tap,
}

impl TimberTaps {
    pub const PIECES: [TapId; COUNT] = [
        Self::KICK,
        Self::SNARE,
        Self::RIM,
        Self::TOMLO,
        Self::TOMMID,
        Self::TOMHI,
        Self::HIHAT,
        Self::RIDE,
        Self::CRASH,
        Self::CLAP,
    ];

    fn pieces(&self) -> [&Tap; COUNT] {
        [
            &self.kick,
            &self.snare,
            &self.rim,
            &self.tomlo,
            &self.tommid,
            &self.tomhi,
            &self.hihat,
            &self.ride,
            &self.crash,
            &self.clap,
        ]
    }
}

#[derive(Copy, Clone, Debug, Default)]
struct SmoothGlobals {
    circuit: f32,
    punch: f32,
    neural: f32,
    close: f32,
    overhead: f32,
    room: f32,
    size: f32,
    bleed: f32,
    pedal: f32,
    tone: f32,
}

pub struct Timber {
    params: Arc<TimberParams>,
    output: Smoother,
    kit: DrumKit,
    expression: Expression,
    note_timbre: f32,
    bend_ratio: f32,
    globals: SmoothGlobals,
    voicings: [Voicing; COUNT],
    tone_lp: [f32; 2],
    tone_coef: f32,
    glide_1: f32,
    glide_ctrl: f32,
    ctrl_phase: usize,
    sample_rate: f32,
    taps: TimberTaps,
    kit_cost: CostTaps,
}

impl Timber {
    fn read_globals(p: &TimberParams, wheel_open: f32) -> SmoothGlobals {
        SmoothGlobals {
            circuit: p.circuit.value(),
            punch: p.punch.value(),
            neural: p.neural.value(),
            close: p.close.value(),
            overhead: p.overhead.value(),
            room: (p.room.value() + 0.15 * wheel_open).min(1.6),
            size: p.size.value(),
            bleed: p.bleed.value(),
            pedal: (p.pedal.value() * (1.0 - wheel_open)).clamp(0.0, 1.0),
            tone: p.tone.value(),
        }
    }

    fn read_voicing(
        p: &TimberParams,
        k: usize,
        g: &SmoothGlobals,
        bend_ratio: f32,
        sustain_scale: f32,
    ) -> Voicing {
        let s = &p.strips[k];
        let level = s.level.value();
        Voicing {
            gain: if level <= -60.0 { 0.0 } else { db_to_amp(level) },
            tune: (s.tune.value() / 12.0).exp2() * bend_ratio,
            decay: s.decay.value() * sustain_scale,
            pan: s.pan.value(),
            character: s.snap.value(),
            circuit_mix: g.circuit,
            gray_punch: g.punch,
            black_neural: g.neural,
            variation: p.variation.value(),
        }
    }

    fn resolve_drum_key(key: i16) -> i16 {
        if drumcore::map_midi_key(key).is_some() {
            return key;
        }
        const CYCLE: [i16; 12] = [36, 37, 38, 39, 41, 42, 45, 46, 48, 49, 51, 53];
        CYCLE[(key.rem_euclid(12)) as usize]
    }

    #[inline]
    fn soft_ceiling(x: f32) -> f32 {
        let a = x.abs();
        if a <= 0.82 {
            x
        } else {
            x.signum() * (0.82 + 0.18 * ((a - 0.82) / 0.18).tanh())
        }
    }

    fn sync_immediate(&mut self) {
        let p = &*self.params;
        self.globals = Self::read_globals(p, 0.0);
        for k in 0..COUNT {
            let v = Self::read_voicing(p, k, &self.globals, 1.0, 1.0);
            self.voicings[k] = v;
            self.kit.set_voicing(PieceId::ALL[k], v);
        }
        self.kit.hihat.set_pedal_openness(1.0 - self.globals.pedal);
        self.kit.set_mic_mix(MicMix {
            close: self.globals.close,
            overhead: self.globals.overhead,
            room: self.globals.room,
            room_size: self.globals.size,
            bleed: self.globals.bleed,
            oh_invert: false,
        });
    }
}

impl Plugin for Timber {
    const INFO: Info = Info {
        id: "audio.bitdepth.timber.vst3",
        name: "Timber",
        vendor: "Bitdepth Audio",
        url: "https://bitdepth.audio",
        description: "Full drum engine: white-box physical bodies & analogue circuits, gray-box Wiener-Hammerstein punch, and black-box MLE neural transients.",
        features: &[Feature::Instrument, Feature::Drum, Feature::Synthesizer, Feature::Stereo],
        ..Info::INSTRUMENT
    };
    const CPU_BUDGET: Budget = Budget::per_channel(1_400.0);
    const LAYOUTS: &'static [Layout] = &[Layout::INSTRUMENT];
    const NOTE_EXPRESSIONS: &'static [NoteExpressionKind] = &[NoteExpressionKind::Timbre];
    type Params = TimberParams;

    fn new(params: &Arc<TimberParams>, telemetry: &Telemetry) -> Self {
        let mut s = Self {
            output: Smoother::new(&params.output),
            params: params.clone(),
            kit: DrumKit::new(),
            expression: Expression::default(),
            note_timbre: 0.25,
            bend_ratio: 1.0,
            globals: SmoothGlobals::default(),
            voicings: [Voicing::default(); COUNT],
            tone_lp: [0.0; 2],
            tone_coef: 0.0,
            glide_1: 1.0,
            glide_ctrl: 1.0,
            ctrl_phase: 0,
            sample_rate: 48_000.0,
            taps: TimberTaps::new(telemetry),
            kit_cost: CostTaps::new(telemetry, cost_tap_ids!("kit")),
        };
        s.sync_immediate();
        s
    }

    fn prepare(&mut self, env: &Environment) {
        self.sample_rate = env.sample_rate;
        self.output.prepare(env);
        self.kit.prepare(env.sample_rate);
        self.tone_coef = 1.0 - (-core::f32::consts::TAU * TONE_HZ / env.sample_rate).exp();
        // 10 ms time constant prevents step clicks on abrupt mid-ring parameter jumps.
        self.glide_1 = 1.0 - (-1.0 / (0.010 * env.sample_rate)).exp();
        self.glide_ctrl = 1.0 - (-((CTRL_STEP as f32) / (0.010 * env.sample_rate))).exp();
        self.kit_cost.prepare(env.sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        self.kit.reset();
        self.expression = Expression::default();
        self.note_timbre = 0.25;
        self.bend_ratio = 1.0;
        self.tone_lp = [0.0; 2];
        self.ctrl_phase = 0;
        self.sync_immediate();
    }

    fn process(&mut self, block: &mut Block<'_>) {
        let p = &*self.params;
        let wheel_init = self.expression.mod_wheel.max(self.expression.pressure) as f32;
        let g_target = Self::read_globals(p, wheel_init);
        let sustain_scale = if self.expression.sustain.is_down() { 1.45 } else { 1.0 };

        let mut v_targets = [Voicing::default(); COUNT];
        for k in 0..COUNT {
            v_targets[k] = Self::read_voicing(p, k, &g_target, self.bend_ratio, sustain_scale);
        }
        // When completely silent at block start, snap smoothed controls immediately so the
        // very first attack transient plays at exact target values without ramp lag.
        if !self.kit.awake() {
            self.globals = g_target;
            self.voicings = v_targets;
            for k in 0..COUNT {
                self.kit.set_voicing(PieceId::ALL[k], self.voicings[k]);
            }
            self.kit.hihat.set_pedal_openness(1.0 - self.globals.pedal);
            self.kit.set_mic_mix(MicMix {
                close: self.globals.close,
                overhead: self.globals.overhead,
                room: self.globals.room,
                room_size: self.globals.size,
                bleed: self.globals.bleed,
                oh_invert: false,
            });
        }

        let mut output = self.output.ramp(block, &p.output);
        let mut events = EventCursor::new(block.events());
        let frames = block.frames();
        let (kit, expression, note_timbre, bend_ratio) = (
            &mut self.kit,
            &mut self.expression,
            &mut self.note_timbre,
            &mut self.bend_ratio,
        );
        let (globals, voicings, ctrl_phase) = (&mut self.globals, &mut self.voicings, &mut self.ctrl_phase);
        let lp = &mut self.tone_lp;
        let (coef, glide_1, glide_ctrl) = (self.tone_coef, self.glide_1, self.glide_ctrl);

        self.kit_cost.measure(frames, || {
            block.lanes::<2>().run(|fr| {
                for event in events.due(fr.index()) {
                    match event.kind {
                        EventKind::Note(note) => {
                            let dkey = Self::resolve_drum_key(note.key);
                            match note.kind {
                                NoteKind::On if note.velocity > 0.0 => {
                                    expression.note_on(note.key);
                                    kit.trigger_key(dkey, note.velocity as f32, *note_timbre);
                                }
                                NoteKind::Off => {
                                    let _ = expression.note_off(note.key);
                                }
                                NoteKind::Choke => kit.choke_key(dkey),
                                _ => {}
                            }
                        }
                        EventKind::Expression(ex) => {
                            expression.apply(&ex, |_| {});
                            if let ExpressionKind::Cc { cc: 4, value } = ex.kind {
                                kit.set_hihat_pedal_cc4((value as f32).clamp(0.0, 1.0));
                            }
                        }
                        EventKind::NoteExpression(nx) if nx.kind == NoteExpressionKind::Timbre => {
                            *note_timbre = nx.value.clamp(0.0, 1.0);
                        }
                        _ => {}
                    }
                }

                // Control-rate 8-sample smoothing for all strip & mixer parameters
                if *ctrl_phase == 0 {
                    let wheel = expression.mod_wheel.max(expression.pressure) as f32;
                    let gt = Self::read_globals(p, wheel);
                    globals.circuit += glide_ctrl * (gt.circuit - globals.circuit);
                    globals.punch += glide_ctrl * (gt.punch - globals.punch);
                    globals.neural += glide_ctrl * (gt.neural - globals.neural);
                    globals.close += glide_ctrl * (gt.close - globals.close);
                    globals.overhead += glide_ctrl * (gt.overhead - globals.overhead);
                    globals.room += glide_ctrl * (gt.room - globals.room);
                    globals.size += glide_ctrl * (gt.size - globals.size);
                    globals.bleed += glide_ctrl * (gt.bleed - globals.bleed);
                    globals.pedal += glide_ctrl * (gt.pedal - globals.pedal);

                    let sust = if expression.sustain.is_down() { 1.45 } else { 1.0 };
                    for k in 0..COUNT {
                        let vt = Self::read_voicing(p, k, globals, *bend_ratio, sust);
                        let cur = &mut voicings[k];
                        cur.gain += glide_ctrl * (vt.gain - cur.gain);
                        cur.tune += glide_ctrl * (vt.tune - cur.tune);
                        cur.decay += glide_ctrl * (vt.decay - cur.decay);
                        cur.pan += glide_ctrl * (vt.pan - cur.pan);
                        cur.character += glide_ctrl * (vt.character - cur.character);
                        cur.circuit_mix = globals.circuit;
                        cur.gray_punch = globals.punch;
                        cur.black_neural = globals.neural;
                        cur.variation = vt.variation;
                        kit.set_voicing(PieceId::ALL[k], *cur);
                    }
                    kit.hihat.set_pedal_openness(1.0 - globals.pedal);
                    kit.set_mic_mix(MicMix {
                        close: globals.close,
                        overhead: globals.overhead,
                        room: globals.room,
                        room_size: globals.size,
                        bleed: globals.bleed,
                        oh_invert: false,
                    });
                }
                *ctrl_phase = (*ctrl_phase + 1) & (CTRL_STEP - 1);

                let target_bend =
                    ((expression.bend_semitones(DEFAULT_BEND_SEMITONES) as f32) / 12.0).exp2();
                *bend_ratio += glide_1 * (target_bend - *bend_ratio);
                globals.tone += glide_1 * (g_target.tone - globals.tone);

                let (l, r) = kit.tick();
                let (lo, hi) = (db_to_amp(-6.0 * globals.tone), db_to_amp(6.0 * globals.tone));
                let mut y = [l * KIT_GAIN, r * KIT_GAIN];
                for (c, s) in y.iter_mut().enumerate() {
                    lp[c] += coef * (*s - lp[c]);
                    *s = lp[c] * lo + (*s - lp[c]) * hi;
                }
                let g = db_to_amp(output.next());
                fr.write(0, Self::soft_ceiling(y[0]) * g);
                fr.write(1, Self::soft_ceiling(y[1]) * g);
            })
        });

        for (k, tap) in self.taps.pieces().into_iter().enumerate() {
            tap.set(f64::from(self.kit.level(PieceId::ALL[k])));
        }
        self.taps.active.set(self.kit.active_pieces() as f64);
    }

    fn tail(&self) -> Tail {
        let room_t60 = 0.22 * (2.2 / 0.22_f32).powf(self.params.size.value().clamp(0.0, 1.0));
        let max_cymbal = 3.2 * self.params.strips[PieceId::Ride.index()].decay.value();
        let s = max_cymbal.max(1.2 * room_t60);
        Tail::Samples((s * self.sample_rate) as u32)
    }

    fn presets(params: &TimberParams) -> Vec<Preset> {
        crate::presets::presets(params)
    }

    fn face(params: &TimberParams) -> Option<Face> {
        Some(crate::editor::face(params))
    }
}
