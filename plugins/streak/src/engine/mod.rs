//! The streak ENGINE — pixel sorting, in time, on grains. The engine is
//! its COMPONENTS; `process` below is the whole dance:
//! * `capture.rs` — `Capture`: the input ring, cut into windows of
//!   hop-long segments, every grain measured as it completes.
//! * `keys.rs` — `Analyzer`: LOUD, BRIGHT, PITCH, NOISE per grain.
//! * `arrange.rs` — `Arrangement`: mask → spans → sorted permutation.
//! * `playback.rs` — `Playback`: the cursor through a closed window,
//!   overlap-adding its grains in sorted order; FREEZE; jump fades.
//! * `telemetry.rs` — `StreakTaps` and the grain picture.
//!
//! Signal: input → ring (+ analysis) ⟶ a closed window, sorted ⟶ wet;
//! MIX blends the dry (delayed to match) against the wet.
//!
//! Time: the whole plugin runs a constant 250 ms late and reports it,
//! in either mode, so a host never holds a stale latency (stave 0.5
//! re-reads latency only on activation) and the dry, the untouched
//! audio and the streaks line up after compensation. SYNC cuts windows
//! on the host's beat grid (or FREE ms without a tempo) and plays each
//! one as it closes — the previous window, sorted, a beat repeat — on
//! that 250 ms-late clock. LIVE cuts short windows (≤ 250 ms) and plays
//! the window holding the sample 250 ms back. Every
//! decision is taken at a sample, counted from the last reset, so a
//! render is the same at any block size.

use stave::prelude::*;

use crate::params::{StreakParams, DIVISION_BEATS};

mod arrange;
mod capture;
mod keys;
mod playback;
mod telemetry;

use self::arrange::Rules;
use self::capture::{Capture, Cut};
use self::playback::{Follow, Playback};
pub use self::playback::Joins;
pub use self::telemetry::{StreakTaps, BARS, IN_SPAN};

/// The longest window (2 bars at 60 BPM; FREE's top).
const MAX_WINDOW_S: f64 = 8.0;
/// The plugin's latency, in both modes: LIVE's longest window.
const DELAY_S: f64 = 0.25;
/// Room around a frozen window for glue's reach and the jump fade.
const MARGIN_S: f64 = 0.04;
/// A jump's crossfade.
const FADE_S: f64 = 0.005;
/// The shortest hop (a 2 ms grain).
const MIN_HOP_S: f64 = 0.001;
/// A host grid this many samples off the window cut is a jump.
const GRID_SLACK: i64 = 2;

#[derive(Smoothers)]
#[smoothers(params = StreakParams)]
struct Controls {
    mix: Smoother,
    output: Smoother,
}

pub struct Streak {
    params: Arc<StreakParams>,
    controls: Controls,
    sample_rate: f32,
    capture: Capture,
    playback: Playback,
    max_window: u32,
    delay: i64,
    /// MIX and the output gain, each frame, read `delay` frames later:
    /// a knob's move lands on the audio it was made over, after the
    /// host's compensation.
    knobs: Vec<[f32; 2]>,
    tail: u32,
    /// The time model the open window was cut under, and its epoch.
    mode: usize,
    epoch: u32,
    /// A lead-in length waiting for the next window to open.
    lead: Option<u32>,
    taps: StreakTaps,
    telemetry: Arc<Telemetry>,
    cost: CostTaps,
}

impl Streak {
    /// The splice the playback uses (tests only: the click test plays
    /// `Joins::Butt` to show what the Hann windows prevent).
    #[doc(hidden)]
    pub fn set_joins(&mut self, joins: Joins) {
        self.playback.set_joins(joins);
    }

    /// The window the next cut makes: its length and hop, in samples.
    fn cut(&self, transport: Option<&Transport>) -> (Cut, Option<f64>) {
        let p = &*self.params;
        let fs = f64::from(self.sample_rate);
        let hop = ((f64::from(p.grain.value()) * 0.5e-3 * fs).round() as u32).max(1);
        let (len, beats) = if p.mode.value().0 == 1 {
            (f64::from(p.live.value()) * 1e-3 * fs, None)
        } else {
            match transport.and_then(|t| t.tempo_bpm).filter(|b| *b > 0.0) {
                Some(bpm) => {
                    let beats = DIVISION_BEATS[p.window.value().0 as usize];
                    (beats * 60.0 / bpm * fs, Some(beats))
                }
                None => (f64::from(p.free.value()) * 1e-3 * fs, None),
            }
        };
        let len = (len.round() as u32).clamp(1, self.max_window);
        (Cut { len, hop, epoch: self.epoch }, beats)
    }

    /// SYNC on a playing host: keep the window cuts on its beat grid.
    /// A cut more than `GRID_SLACK` samples off the grid (a locate, a
    /// loop, a tempo or division change) closes the open window and
    /// opens a lead-in to the next grid line.
    fn follow_grid(&mut self, transport: Option<&Transport>, cut: &Cut, beats: Option<f64>) {
        let Some(t) = transport.filter(|t| t.playing) else { return };
        let (Some(beats), Some(ppq), Some(bpm)) = (beats, t.ppq_position, t.tempo_bpm) else { return };
        let len = i64::from(cut.len);
        let spb = 60.0 / bpm * f64::from(self.sample_rate);
        let into = ((ppq.rem_euclid(beats) * spb).round() as i64).rem_euclid(len);
        let to_grid = len - into;
        match self.capture.open_span() {
            None => {
                if self.lead.is_none() && into.min(len - into) > GRID_SLACK {
                    self.lead = Some(to_grid as u32);
                }
            }
            Some((start, wlen)) => {
                let left = start + i64::from(wlen) - self.capture.pos();
                let off = (left - to_grid).rem_euclid(len);
                if off.min(len - off) > GRID_SLACK {
                    self.capture.close_now();
                    self.lead = Some(to_grid as u32);
                }
            }
        }
    }

    fn rules(&self) -> Rules {
        let p = &*self.params;
        Rules {
            sort: p.sort.value().0 as usize,
            mask: p.mask.value().0 as usize,
            low: p.low.value(),
            high: p.high.value(),
            direction: p.direction.value().0 as usize,
            streak: p.streak.value(),
            angle: p.angle.value(),
            glue: p.glue.value(),
            seed: p.seed.value().round() as u32,
        }
    }
}

impl Plugin for Streak {
    const INFO: Info = Info {
        id: "audio.bitdepth.streak.vst3",
        name: "Streak",
        vendor: "Bitdepth Audio",
        url: "",
        description: "Pixel sorting for sound: grains sorted into streaks inside a threshold mask.",
        features: &[Feature::AudioEffect, Feature::Stereo],
        ..Info::EFFECT
    };
    /// At its costliest state (LIVE, 2 ms grains, glue) ~65 ns a sample
    /// a channel on the arm64 build host; the budget leaves a slower
    /// machine 2.5× room.
    const CPU_BUDGET: Budget = Budget::per_channel(160.0);
    type Params = StreakParams;

    fn controls(params: &Self::Params) -> stave::Controls {
        stave::Controls::from_params(params)
    }

    fn new(params: &Arc<StreakParams>, telemetry: &Telemetry) -> Self {
        Self {
            controls: Controls::new(params),
            params: params.clone(),
            sample_rate: 48_000.0,
            capture: Capture::new(),
            playback: Playback::new(),
            max_window: 1,
            delay: 0,
            knobs: Vec::new(),
            tail: 0,
            mode: 0,
            epoch: 0,
            lead: None,
            taps: StreakTaps::new(telemetry),
            telemetry: telemetry.shared(),
            cost: CostTaps::new(telemetry, cost_tap_ids!("streak")),
        }
    }

    fn prepare(&mut self, env: &Environment) {
        let fs = f64::from(env.sample_rate);
        self.sample_rate = env.sample_rate;
        self.controls.prepare(env);
        let max_window = (MAX_WINDOW_S * fs).ceil() as usize;
        let delay = (DELAY_S * fs).round() as usize;
        let margin = (MARGIN_S * fs).ceil() as usize;
        let min_hop = ((MIN_HOP_S * fs).round() as usize).max(1);
        let max_grains = max_window / min_hop + 2;
        self.max_window = max_window as u32;
        self.delay = delay as i64;
        self.knobs = vec![[0.0; 2]; delay + 1];
        // The ring holds what the playback can still read: the delay,
        // then two of the longest windows (SYNC plays one while the next
        // is captured), with margins either side.
        self.capture.prepare(env.sample_rate, 2 * max_window + delay + 2 * margin + 8, 3 * max_grains);
        self.playback.prepare(max_window, max_grains, margin, ((FADE_S * fs).round() as u32).max(1));
        self.tail = (2 * max_window + 2 * margin + delay) as u32;
        self.reset();
    }

    fn reset(&mut self) {
        self.capture.reset();
        self.playback.reset();
        self.mode = self.params.mode.value().0 as usize;
        self.lead = None;
        let db = self.params.output.value();
        let held = [self.params.mix.value(), if db == 0.0 { 1.0 } else { db_to_amp(db) }];
        self.knobs.fill(held);
    }

    fn process(&mut self, block: &mut Block<'_>) {
        // 1. Bind: the time model, the next cut, the host grid, the
        //    sort's rules for any window that starts playing this block.
        let params = self.params.clone();
        let p = &*params;
        let mode = p.mode.value().0 as usize;
        if mode != self.mode {
            self.mode = mode;
            self.epoch = self.epoch.wrapping_add(1);
            self.lead = None;
        }
        let transport = block.transport().copied();
        let (cut, beats) = self.cut(transport.as_ref());
        if mode == 0 {
            self.follow_grid(transport.as_ref(), &cut, beats);
        }
        let rules = self.rules();
        let freeze = p.freeze.value();
        let live = mode == 1;
        let follow = if live { Follow::Delay(self.delay) } else { Follow::Latest(self.delay) };

        // 2. The audio block.
        let ControlsRamps { mix: mut mix_ramp, output: mut out_ramp } = self.controls.ramp(block, p);
        let (capture, playback, lead) = (&mut self.capture, &mut self.playback, &mut self.lead);
        let delay = self.delay;
        let knobs = &mut self.knobs;
        let frames = block.frames();
        let lanes = block.lanes::<2>();
        let active = lanes.active();
        self.cost.measure(frames, || {
            lanes.run(|fr| {
                let x = if active >= 2 { [fr.input(0), fr.input(1)] } else { [fr.input(0); 2] };
                capture.push(x[0], x[1], cut, lead);
                let wet = playback.tick(capture, follow, freeze, &rules, active.min(2));
                // The dry waits out the latency with the wet.
                let now = capture.pos() - 1;
                let dry = [capture.at(0, now - delay), capture.at(1, now - delay)];
                // A linear blend: outside the streaks the wet IS the dry
                // (LIVE) or the dry a window on (SYNC), and an equal-power
                // law would swell it 3 dB at half mix. Both ends are
                // exact: 0 is the dry bit for bit, 1 the wet.
                let db = out_ramp.next();
                let slot = (now as usize) % knobs.len();
                let [m, g] = knobs[slot];
                knobs[slot] = [mix_ramp.next(), if db == 0.0 { 1.0 } else { db_to_amp(db) }];
                for ch in 0..active.min(2) {
                    let y = if m <= 0.0 {
                        dry[ch]
                    } else if m >= 1.0 {
                        wet[ch]
                    } else {
                        dry[ch] * (1.0 - m) + wet[ch] * m
                    };
                    fr.write(ch, if g == 1.0 { y } else { y * g });
                }
            });
        });

        // 3. What happened, reported out.
        let fresh = self.playback.take_fresh();
        match self.playback.playing() {
            Some((a, w, offset)) => {
                if fresh {
                    telemetry::publish_grains(&self.telemetry, a, rules.sort);
                }
                let ms = f64::from(w.len) * 1e3 / f64::from(self.sample_rate);
                self.taps.publish(offset as f64 / f64::from(w.len.max(1)), ms, a.grains, a.masked, self.playback.frozen());
            }
            None => self.taps.publish(0.0, 0.0, 0, 0, false),
        }
    }

    /// A constant 250 ms in both modes: switching MODE never leaves the
    /// host compensating a stale value.
    fn latency(&self) -> u32 {
        self.delay as u32
    }

    /// FREEZE loops forever; otherwise the last window plays out.
    fn tail(&self) -> Tail {
        if self.params.freeze.value() {
            Tail::Infinite
        } else {
            Tail::Samples(self.tail)
        }
    }

    fn face(params: &StreakParams) -> Option<Face> {
        Some(crate::editor::face(params))
    }

    fn presets(params: &StreakParams) -> Vec<Preset> {
        crate::presets::presets(params)
    }
}
