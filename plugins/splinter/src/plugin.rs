//! `impl Plugin for Splinter`: the bridge from host notes to [`Hit`]s,
//! the params to [`Voicing`]s, and the kit bus (tone, room, output).

use stave::dsp::effects::reverb::Fdn;
use stave::prelude::*;

use crate::engine::{stream, Hit, NoteTag, Pool, Voicing};
use crate::kit::{self, ARTICULATIONS, COUNT};
use crate::library;
use crate::params::SplinterParams;

/// Voices in the pool: enough for a flam-heavy fill under a ringing bell.
pub const VOICES: usize = 32;

/// Kit-bus headroom: the takes peak near −1 dBFS each, so stacked hits
/// get 6 dB before the output trim.
const KIT_GAIN: f32 = 0.5;

/// The tone tilt's pivot.
const TONE_HZ: f32 = 1_000.0;

/// Room decay at size 0 and 1, seconds.
const ROOM_T60: (f32, f32) = (0.25, 2.2);

/// What the face and the bench read.
#[derive(Taps)]
pub struct SplinterTaps {
    /// 1 when the bundled samples loaded, 0 when they failed (the face
    /// prints the error).
    pub samples: Tap,
    /// Sounding hits.
    pub voices: Tap,
    pub rimshot: Tap,
    pub xstick: Tap,
    pub rimtip: Tap,
    pub rimshank: Tap,
    pub snshell: Tap,
    pub tomrim: Tap,
    pub tomshell: Tap,
    pub kickhoop: Tap,
    pub holder: Tap,
    pub hatstand: Tap,
    pub sticks: Tap,
    pub bell: Tap,
    pub kickshell: Tap,
    pub floorshell: Tap,
    pub bigshell: Tap,
    pub rackrim: Tap,
    pub bigrim: Tap,
    pub hatshank: Tap,
    pub crashshank: Tap,
    pub buzz: Tap,
    pub stickshot: Tap,
    pub tomxstick: Tap,
    pub tomrimshot: Tap,
}

impl SplinterTaps {
    /// Per-articulation activity, in kit order.
    pub const ARTS: [TapId; COUNT] = [
        Self::RIMSHOT,
        Self::XSTICK,
        Self::RIMTIP,
        Self::RIMSHANK,
        Self::SNSHELL,
        Self::TOMRIM,
        Self::TOMSHELL,
        Self::KICKHOOP,
        Self::HOLDER,
        Self::HATSTAND,
        Self::STICKS,
        Self::BELL,
        Self::KICKSHELL,
        Self::FLOORSHELL,
        Self::BIGSHELL,
        Self::RACKRIM,
        Self::BIGRIM,
        Self::HATSHANK,
        Self::CRASHSHANK,
        Self::BUZZ,
        Self::STICKSHOT,
        Self::TOMXSTICK,
        Self::TOMRIMSHOT,
    ];

    fn arts(&self) -> [&Tap; COUNT] {
        [
            &self.rimshot,
            &self.xstick,
            &self.rimtip,
            &self.rimshank,
            &self.snshell,
            &self.tomrim,
            &self.tomshell,
            &self.kickhoop,
            &self.holder,
            &self.hatstand,
            &self.sticks,
            &self.bell,
            &self.kickshell,
            &self.floorshell,
            &self.bigshell,
            &self.rackrim,
            &self.bigrim,
            &self.hatshank,
            &self.crashshank,
            &self.buzz,
            &self.stickshot,
            &self.tomxstick,
            &self.tomrimshot,
        ]
    }
}

pub struct Splinter {
    params: Arc<SplinterParams>,
    output: Smoother,
    sample_rate: f32,
    /// `None` when the samples failed to load: the instance plays
    /// nothing (no fallback) and the face says why.
    drums: Option<Pool<VOICES>>,
    room: Fdn,
    room_size: f32,
    room_gain: f32,
    tone: f32,
    tone_lp: [f32; 2],
    tone_coef: f32,
    glide: f32,
    /// Hits since the last reset: each hit's seed derives from it, so a
    /// fresh or reset instance plays the same performance identically.
    hits: u32,
    longest_s: f32,
    taps: SplinterTaps,
    /// What the voices cost per sample (`voices_ns_per_sample`).
    voices_cost: CostTaps,
}

impl Splinter {
    fn voicing(p: &SplinterParams, k: usize) -> Voicing {
        let s = &p.strips[k];
        let level = s.level.value();
        Voicing {
            gain: if level <= -60.0 { 0.0 } else { db_to_amp(level) },
            pitch: (s.pitch.value() / 12.0).exp2(),
            decay: s.decay.value(),
            pan: s.pan.value(),
        }
    }

    fn room_t60(size: f32) -> f32 {
        ROOM_T60.0 * (ROOM_T60.1 / ROOM_T60.0).powf(size.clamp(0.0, 1.0))
    }
}

impl Plugin for Splinter {
    const INFO: Info = Info {
        id: "audio.bitdepth.splinter.vst3",
        name: "Splinter",
        vendor: "Bitdepth Audio",
        url: "",
        description: "Every stick hit but the head: rimshots, cross-sticks, rims, shells, hoops, stands, sticks, bells.",
        features: &[Feature::Instrument, Feature::Drum, Feature::Sampler, Feature::Stereo],
        ..Info::INSTRUMENT
    };
    /// 32 voices of two-layer reads through samplecore's 24-tap sinc
    /// (docs/sampler/design.md §5) under a room: the perf check measured
    /// ~210–230 ns a sample a channel on the Apple Silicon build host
    /// under heavy shared load (~40 ns per sounding voice,
    /// examples/voice_cost; ~9 with the cubic it replaced); over twice
    /// that leaves a slower machine room.
    const CPU_BUDGET: Budget = Budget::per_channel(500.0);
    /// An instrument: no audio in, stereo out — stated.
    const LAYOUTS: &'static [Layout] = &[Layout::INSTRUMENT];
    type Params = SplinterParams;

    fn controls(params: &Self::Params) -> stave::Controls {
        stave::Controls::from_params(params)
    }

    fn new(params: &Arc<SplinterParams>, telemetry: &Telemetry) -> Self {
        let set = library::shared().ok();
        let taps = SplinterTaps::new(telemetry);
        taps.samples.set(if set.is_some() { 1.0 } else { 0.0 });
        let longest_s = set.as_ref().map_or(0.0, |s| s.longest_s());
        Self {
            output: Smoother::new(&params.output),
            params: params.clone(),
            sample_rate: 48_000.0,
            drums: set.map(Pool::new),
            room: Fdn::default(),
            room_size: -1.0,
            room_gain: 0.0,
            tone: 0.0,
            tone_lp: [0.0; 2],
            tone_coef: 0.0,
            glide: 1.0,
            hits: 0,
            longest_s,
            taps,
            voices_cost: CostTaps::new(telemetry, cost_tap_ids!("voices")),
        }
    }

    fn prepare(&mut self, env: &Environment) {
        self.sample_rate = env.sample_rate;
        self.output.prepare(env);
        if let Some(d) = self.drums.as_mut() {
            d.prepare(env.sample_rate);
        }
        self.room.prepare(env.sample_rate);
        self.room.set_hf_ratio(0.35);
        self.room_size = -1.0;
        self.tone_coef = 1.0 - (-core::f32::consts::TAU * TONE_HZ / env.sample_rate).exp();
        self.glide = 1.0 - (-1.0 / (0.005 * env.sample_rate)).exp();
        self.voices_cost.prepare(env.sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        if let Some(d) = self.drums.as_mut() {
            d.reset();
        }
        self.room.reset();
        self.tone_lp = [0.0; 2];
        self.tone = self.params.tone.value();
        self.room_gain = self.params.room.value();
        self.hits = 0;
    }

    fn process(&mut self, block: &mut Block<'_>) {
        let p = &*self.params;
        // 1. Params become voicing (block rate; the voices glide).
        if let Some(d) = self.drums.as_mut() {
            for k in 0..COUNT {
                d.set_voicing(k, Self::voicing(p, k));
            }
            d.set_variation(p.variation.value());
        }
        let size = p.size.value();
        if (size - self.room_size).abs() > 1e-4 {
            self.room_size = size;
            self.room.set_decay(seconds(f64::from(Self::room_t60(size))));
        }

        // 2. The audio: host notes become hits at their frames.
        let (tone_t, room_t) = (p.tone.value(), p.room.value());
        let mut output = self.output.ramp(block, &p.output);
        let mut notes = EventCursor::new(block.events());
        let frames = block.frames();
        let (drums, room, hits) = (&mut self.drums, &mut self.room, &mut self.hits);
        let (tone, room_gain, lp) = (&mut self.tone, &mut self.room_gain, &mut self.tone_lp);
        let (coef, glide) = (self.tone_coef, self.glide);
        self.voices_cost.measure(frames, || {
            block.lanes::<2>().run(|fr| {
                for event in notes.due(fr.index()) {
                    // Notes only: drums have no expression. Irrefutable against the
                    // pinned v0.5.0, hence the allow; drop it at the next bump-framework.sh.
                    #[allow(irrefutable_let_patterns)]
                    let EventKind::Note(note) = event.kind else { continue };
                    let (Some(d), Some(k)) = (drums.as_mut(), kit::articulation_for_key(note.key)) else {
                        continue;
                    };
                    match note.kind {
                        NoteKind::On if note.velocity > 0.0 => {
                            *hits = hits.wrapping_add(1);
                            d.trigger(Hit {
                                piece: ARTICULATIONS[k].piece as u16,
                                articulation: k as u16,
                                velocity: note.velocity as f32,
                                position: 0.0,
                                seed: stream(*hits, 0x5011_7E25),
                            }, NoteTag::NONE);
                        }
                        NoteKind::Choke => d.choke(k),
                        // One-shots ring past their note-off.
                        _ => {}
                    }
                }
                let (l, r) = drums.as_mut().map_or((0.0, 0.0), Pool::tick);
                *tone += glide * (tone_t - *tone);
                *room_gain += glide * (room_t - *room_gain);
                let (lo, hi) = (db_to_amp(-6.0 * *tone), db_to_amp(6.0 * *tone));
                let mut y = [l * KIT_GAIN, r * KIT_GAIN];
                for (c, s) in y.iter_mut().enumerate() {
                    lp[c] += coef * (*s - lp[c]);
                    *s = lp[c] * lo + (*s - lp[c]) * hi;
                }
                let (wl, wr) = room.tick_stereo(0.5 * (y[0] + y[1]));
                let g = db_to_amp(output.next());
                fr.write(0, (y[0] + *room_gain * wl) * g);
                fr.write(1, (y[1] + *room_gain * wr) * g);
            })
        });

        // 3. Observe.
        if let Some(d) = self.drums.as_ref() {
            for (k, tap) in self.taps.arts().into_iter().enumerate() {
                tap.set(f64::from(d.level(k)));
            }
            self.taps.voices.set(d.active_voices() as f64);
        }
    }

    /// The longest take plus the room's ring at the current size.
    fn tail(&self) -> Tail {
        let s = self.longest_s + 1.2 * Self::room_t60(self.params.size.value());
        Tail::Samples((s * self.sample_rate) as u32)
    }

    fn face(params: &SplinterParams) -> Option<Face> {
        Some(crate::editor::face(params))
    }
}
