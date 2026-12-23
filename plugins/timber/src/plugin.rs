//! `impl Plugin for Timber`: bridges General MIDI, Superior Drummer 3, MPE
//! per-note expression, host MIDI controllers, the built-in groove player and
//! the sidechain audio-to-drum tracker to `drumcore::DrumKit`.
//!
//! Controller mapping (`docs/controls.md`):
//! - **Pitch bend**: bends the entire kit ±2 semitones smoothly.
//! - **MIDI CC 4 (Foot Controller)**: plays the hi-hat pedal continuously
//!   (including foot-chick strikes on fast stomps).
//! - **Mod wheel (CC 1)**: opens the hi-hat pedal dynamically away from the
//!   `PEDAL` knob and adds subtle live room energy.
//! - **Per-note Pressure (MPE) / channel aftertouch**: stick down-force on a
//!   held key — press/buzz rolls on drums, swells on cymbals.
//! - **Sustain pedal (CC 64)**: lets cymbals and toms ring 1.45× longer.
//! - **Per-note Timbre (MPE / MIDI 2.0)**: shifts strike position from centre
//!   toward rim/edge per hit.
//!
//! Buses: main stereo mix, plus (in the multi-out layout) a stereo `Trigger`
//! sidechain input for the tracker and six stereo stems.

use drumcore::{AudioTracker, DrumKit, GroovePlayer, GrooveStyle, MicMix, PieceId, RoomProfile, Voicing};
use stave::expression::{Expression, DEFAULT_BEND_SEMITONES};
use stave::prelude::*;
use stave::{ExpressionKind, NoteExpressionKind};

use crate::params::{TimberParams, COUNT};

const KIT_GAIN: f32 = 0.42;
const TONE_HZ: f32 = 1_000.0;
/// Control-rate sub-block stride (samples) for zipper-free voicing updates.
const CTRL_STEP: usize = 8;

/// Stem order of the multi-out layouts' aux outputs.
pub const STEMS: [&str; 6] = ["Kick", "Snare", "Toms", "Hi-Hat", "Overheads", "Room"];

const STEM_BUSES: &[Aux] = &[
    Aux { name: STEMS[0], channels: Channels::Stereo },
    Aux { name: STEMS[1], channels: Channels::Stereo },
    Aux { name: STEMS[2], channels: Channels::Stereo },
    Aux { name: STEMS[3], channels: Channels::Stereo },
    Aux { name: STEMS[4], channels: Channels::Stereo },
    Aux { name: STEMS[5], channels: Channels::Stereo },
];

/// Preferred layout: main stereo mix + six stereo stems (no audio input, so
/// hosts and validators see a plain instrument).
pub const MULTI_OUT: Layout = Layout {
    aux_out: STEM_BUSES,
    ..Layout::INSTRUMENT
};

/// The same plus a stereo `Trigger` sidechain for the audio-to-drum tracker.
pub const TRIGGER_IN: Layout = Layout {
    aux_in: &[Aux { name: "Trigger", channels: Channels::Stereo }],
    aux_out: STEM_BUSES,
    ..Layout::INSTRUMENT
};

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
    /// Room FET smash gain reduction (0..1) over the last block.
    pub smash: Tap,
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
    smash: f32,
    sympathy: f32,
}

pub struct Timber {
    params: Arc<TimberParams>,
    output: Smoother,
    kit: DrumKit,
    groove: GroovePlayer,
    tracker: AudioTracker,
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
            smash: p.smash.value(),
            sympathy: p.sympathy.value(),
        }
    }

    fn mic_mix(g: &SmoothGlobals, p: &TimberParams) -> MicMix {
        MicMix {
            close: g.close,
            overhead: g.overhead,
            room: g.room,
            room_size: g.size,
            room_profile: RoomProfile::from_index(p.space.value().0),
            smash: g.smash,
            bleed: g.bleed,
            oh_invert: false,
        }
    }

    fn groove_style(p: &TimberParams) -> GrooveStyle {
        // Stopped plays nothing. Selector index 0..=7 are the eight styles, 8 is "Midi" (off).
        if !p.play.value() {
            return GrooveStyle::Off;
        }
        GrooveStyle::from_index(p.groove.value().0 + 1)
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

    fn apply_globals(kit: &mut DrumKit, g: &SmoothGlobals, p: &TimberParams) {
        kit.hihat.set_pedal_openness(1.0 - g.pedal);
        kit.set_sympathy(g.sympathy);
        kit.set_mic_mix(Self::mic_mix(g, p));
    }

    fn sync_immediate(&mut self) {
        let p = &*self.params;
        self.globals = Self::read_globals(p, 0.0);
        for k in 0..COUNT {
            let v = Self::read_voicing(p, k, &self.globals, 1.0, 1.0);
            self.voicings[k] = v;
            self.kit.set_voicing(PieceId::ALL[k], v);
        }
        Self::apply_globals(&mut self.kit, &self.globals, p);
        self.groove.set_style(Self::groove_style(p));
        self.groove.set_swing(p.swing.value());
        self.groove.set_feel(p.feel.value());
        self.tracker.set_sensitivity(p.tracker.value());
    }
}

impl Plugin for Timber {
    const INFO: Info = Info {
        id: "audio.bitdepth.timber.vst3",
        name: "Timber",
        vendor: "Bitdepth Audio",
        url: "https://bitdepth.audio",
        description: "Full drum engine: physical bodies & analogue circuits, Wiener-Hammerstein punch with fitted shell FIRs, MLE neural transients, kit sympathy, pressure rolls, room smash, built-in grooves and an audio-to-drum tracker.",
        features: &[Feature::Instrument, Feature::Drum, Feature::Synthesizer, Feature::Stereo],
        ..Info::INSTRUMENT
    };
    const CPU_BUDGET: Budget = Budget::per_channel(1_400.0);
    const LAYOUTS: &'static [Layout] = &[MULTI_OUT, TRIGGER_IN, Layout::INSTRUMENT];
    const NOTE_EXPRESSIONS: &'static [NoteExpressionKind] =
        &[NoteExpressionKind::Timbre, NoteExpressionKind::Pressure];
    type Params = TimberParams;

    fn controls(_params: &Self::Params) -> Controls {
        Controls {
            pages: vec![
                ControlPage {
                    name: "Studio".into(),
                    slots: [Some(ParamId(3)), Some(ParamId(4)), Some(ParamId(5)), Some(ParamId(6)), Some(ParamId(7)), Some(ParamId(8)), Some(ParamId(9)), Some(ParamId(10))],
                },
                ControlPage {
                    name: "Performance".into(),
                    slots: [Some(ParamId(11)), Some(ParamId(12)), Some(ParamId(13)), Some(ParamId(14)), Some(ParamId(16)), Some(ParamId(18)), Some(ParamId(19)), Some(ParamId(20))],
                },
                ControlPage {
                    name: "Kit levels and tuning".into(),
                    slots: [Some(ParamId(101)), Some(ParamId(111)), Some(ParamId(121)), Some(ParamId(131)), Some(ParamId(141)), Some(ParamId(151)), Some(ParamId(161)), Some(ParamId(171))],
                },
            ],
            macros: vec![
                ControlMacro { name: "Room".into(), targets: vec![(ParamId(8), 0.0, 1.0), (ParamId(9), 0.0, 1.0), (ParamId(14), 0.0, 1.0)] },
                ControlMacro { name: "Model blend".into(), targets: vec![(ParamId(3), 0.0, 1.0), (ParamId(4), 0.0, 1.0), (ParamId(5), 0.0, 1.0)] },
                ControlMacro { name: "Groove feel".into(), targets: vec![(ParamId(12), 0.0, 1.0), (ParamId(18), 0.0, 1.0), (ParamId(19), 0.0, 1.0)] },
                ControlMacro { name: "Output level".into(), targets: vec![(ParamId(1), 0.0, 1.0)] },
            ],
            ..Controls::default()
        }
    }

    fn new(params: &Arc<TimberParams>, telemetry: &Telemetry) -> Self {
        let mut s = Self {
            output: Smoother::new(&params.output),
            params: params.clone(),
            kit: DrumKit::new(),
            groove: GroovePlayer::new(),
            tracker: AudioTracker::new(),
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
        self.groove.prepare(env.sample_rate);
        self.tracker.prepare(env.sample_rate);
        self.tone_coef = 1.0 - (-core::f32::consts::TAU * TONE_HZ / env.sample_rate).exp();
        // 10 ms time constant prevents step clicks on abrupt mid-ring parameter jumps.
        self.glide_1 = 1.0 - (-1.0 / (0.010 * env.sample_rate)).exp();
        self.glide_ctrl = 1.0 - (-((CTRL_STEP as f32) / (0.010 * env.sample_rate))).exp();
        self.kit_cost.prepare(env.sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        self.kit.reset();
        self.groove.reset();
        self.tracker.reset();
        self.expression = Expression::default();
        self.note_timbre = 0.25;
        self.bend_ratio = 1.0;
        self.tone_lp = [0.0; 2];
        self.ctrl_phase = 0;
        self.sync_immediate();
    }

    fn process(&mut self, block: &mut Block<'_>) {
        let p = &*self.params;
        let wheel_init = self.expression.mod_wheel as f32;
        let g_target = Self::read_globals(p, wheel_init);
        let sustain_scale = if self.expression.sustain.is_down() { 1.45 } else { 1.0 };

        // Discrete / future-hit-only controls: read at block rate.
        self.groove.set_style(Self::groove_style(p));
        self.groove.set_swing(p.swing.value());
        self.groove.set_feel(p.feel.value());
        self.tracker.set_sensitivity(p.tracker.value());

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
            Self::apply_globals(&mut self.kit, &self.globals, p);
        }

        // Host timeline: lock the groove to the bar when the host is playing.
        let fs = f64::from(self.sample_rate.max(8_000.0));
        let (host_bpm, ppq_start, ppq_per_frame) = match block.transport().copied() {
            Some(t) => match (t.playing, t.tempo_bpm, t.ppq_position) {
                (true, Some(bpm), Some(ppq)) => (Some(bpm), Some(ppq), bpm / 60.0 / fs),
                (_, bpm, _) => (bpm, None, 0.0),
            },
            None => (None, None, 0.0),
        };
        let trigger = block.aux_in(0).filter(|aux| aux.channel_count() > 0);

        let mut output = self.output.ramp(block, &p.output);
        let mut events = EventCursor::new(block.events());
        let frames = block.frames();
        let (kit, groove, tracker, expression, note_timbre, bend_ratio) = (
            &mut self.kit,
            &mut self.groove,
            &mut self.tracker,
            &mut self.expression,
            &mut self.note_timbre,
            &mut self.bend_ratio,
        );
        let (globals, voicings, ctrl_phase) = (&mut self.globals, &mut self.voicings, &mut self.ctrl_phase);
        let lp = &mut self.tone_lp;
        let (coef, glide_1, glide_ctrl) = (self.tone_coef, self.glide_1, self.glide_ctrl);
        let mut smash_peak = 0.0f32;

        self.kit_cost.measure(frames, || {
            block.lanes::<2>().run(|fr| {
                let idx = fr.index();
                for event in events.due(idx) {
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
                                    kit.release_key(dkey);
                                }
                                NoteKind::Choke => kit.choke_key(dkey),
                                _ => {}
                            }
                        }
                        EventKind::Expression(ex) => {
                            expression.apply(&ex, |_| {});
                            match ex.kind {
                                ExpressionKind::Cc { cc: 4, value } => {
                                    kit.set_hihat_pedal_cc4((value as f32).clamp(0.0, 1.0));
                                }
                                ExpressionKind::Pressure(v) => kit.set_global_pressure(v as f32),
                                _ => {}
                            }
                        }
                        EventKind::NoteExpression(nx) => match nx.kind {
                            NoteExpressionKind::Timbre => *note_timbre = nx.value.clamp(0.0, 1.0),
                            NoteExpressionKind::Pressure => {
                                let v = nx.value.clamp(0.0, 1.0);
                                if nx.note.key >= 0 {
                                    kit.set_key_pressure(Self::resolve_drum_key(nx.note.key), v);
                                } else {
                                    kit.set_global_pressure(v);
                                }
                            }
                            _ => {}
                        },
                        _ => {}
                    }
                }

                // Control-rate 8-sample smoothing for all strip & mixer parameters
                if *ctrl_phase == 0 {
                    let wheel = expression.mod_wheel as f32;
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
                    globals.smash += glide_ctrl * (gt.smash - globals.smash);
                    globals.sympathy += glide_ctrl * (gt.sympathy - globals.sympathy);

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
                    Self::apply_globals(kit, globals, p);
                }
                *ctrl_phase = (*ctrl_phase + 1) & (CTRL_STEP - 1);

                let target_bend =
                    ((expression.bend_semitones(DEFAULT_BEND_SEMITONES) as f32) / 12.0).exp2();
                *bend_ratio += glide_1 * (target_bend - *bend_ratio);
                globals.tone += glide_1 * (g_target.tone - globals.tone);

                // Built-in groove player (sample-accurate, host-locked when playing).
                let ppq = ppq_start.map(|q| q + idx as f64 * ppq_per_frame);
                groove.tick(host_bpm, ppq, kit);

                // Sidechain audio-to-drum tracker.
                if let Some(aux) = trigger {
                    let l = aux.channel(0)[idx];
                    let r = if aux.channel_count() > 1 { aux.channel(1)[idx] } else { l };
                    let _ = tracker.tick(l, r, kit);
                }

                let buses = kit.tick_buses();
                smash_peak = smash_peak.max(buses.smash_gr);
                let (l, r) = buses.master;
                let (lo, hi) = (db_to_amp(-6.0 * globals.tone), db_to_amp(6.0 * globals.tone));
                let mut y = [l * KIT_GAIN, r * KIT_GAIN];
                for (c, s) in y.iter_mut().enumerate() {
                    lp[c] += coef * (*s - lp[c]);
                    *s = lp[c] * lo + (*s - lp[c]) * hi;
                }
                let g = db_to_amp(output.next());
                fr.write(0, Self::soft_ceiling(y[0]) * g);
                fr.write(1, Self::soft_ceiling(y[1]) * g);

                let stems = [buses.kick, buses.snare, buses.toms, buses.hihat, buses.overheads, buses.room];
                let sg = KIT_GAIN * g;
                for (bus, (sl, sr)) in stems.into_iter().enumerate() {
                    fr.write_aux(bus, 0, Self::soft_ceiling(sl * sg));
                    fr.write_aux(bus, 1, Self::soft_ceiling(sr * sg));
                }
            })
        });

        for (k, tap) in self.taps.pieces().into_iter().enumerate() {
            tap.set(f64::from(self.kit.level(PieceId::ALL[k])));
        }
        self.taps.active.set(self.kit.active_pieces() as f64);
        self.taps.smash.set(f64::from(smash_peak));
    }

    fn tail(&self) -> Tail {
        let p = &*self.params;
        let space_scale = match RoomProfile::from_index(p.space.value().0) {
            RoomProfile::TightBooth => 0.52,
            RoomProfile::HardwoodStudio => 1.0,
            RoomProfile::ConcreteChamber => 1.38,
        };
        let room_t60 = 0.20 * (2.2 / 0.20_f32).powf(p.size.value().clamp(0.0, 1.0)) * space_scale;
        let max_cymbal = 3.2 * p.strips[PieceId::Ride.index()].decay.value();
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
