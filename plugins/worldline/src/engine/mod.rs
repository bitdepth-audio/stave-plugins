//! The worldline ENGINE. The engine is its COMPONENTS; `process` below
//! is the whole dance:
//! * `clock.rs` — `Clock`: where the cycle is (the host's bar, or free).
//! * `crate::shape` — `Shape`, `Trace`: the drawn steps, and the line
//!   they make (depth at each phase).
//! * `grains.rs` — `History`, `Grains`: the recorded past and the grains
//!   reading it where the line says.
//! * `kernel.rs` — `Kernel`: the band-limited read the grains use, so
//!   reading between samples or faster than time never aliases.
//! * `telemetry.rs` — `WorldlineTaps`: the running cursor.
//!
//! Signal: dry (+ FOLD × the last wet, toned and soft-limited) is
//! written into the history. The clock gives the phase, the shape gives
//! the playhead's depth, and how fast that depth is changing is the
//! playhead's speed through the recording. Grains read the history at
//! the playhead; DOPPLER decides how much of that speed they take as
//! their own rate. MIX blends the untouched dry against the grains.

use stave::dsp::Coupler;
use stave::prelude::*;

use crate::params::WorldlineParams;
use crate::shape::{Shape, MAX_DEPTH, STEPS};

mod clock;
mod grains;
mod kernel;
mod telemetry;

use self::clock::{Clock, MAX_CYCLE_S};
use self::grains::{Grains, History, Play, MIN_DELAY};
pub use self::telemetry::WorldlineTaps;

/// Beats in each CYCLE option.
const CYCLE_BEATS: [f64; 4] = [1.0, 2.0, 4.0, 8.0];
/// The depth moving more than this many samples in one frame is a JUMP
/// (the grains are struck anew), not a speed.
const JUMP: f64 = 8.0;
/// Jumps closer together than this are one jump.
const RESTRIKE_S: f32 = 0.004;
/// The playhead's speed reaches the grains through this much inertia.
const INERTIA_S: f32 = 0.004;
/// The fastest a grain moves through the recording, either way.
const MAX_RATE: f32 = 4.0;
/// FOLD 1 = this much of the wet written back.
const MAX_FOLD: f32 = 0.95;
/// A playback head hears only change: a stopped playhead holds one
/// sample, and this takes that standing level off the wet.
const HEAD_LOW_HZ: f32 = 12.0;
/// The folded signal: each pass duller, soft-limited.
const FOLD_TOP_HZ: f32 = 7_000.0;
const FOLD_Q: f32 = 0.6;
const FOLD_CEILING: f32 = 1.2;
/// SPRAY's reach and a grain's catch-up room, past the deepest line.
const MARGIN_S: f64 = 1.5;

#[inline]
fn soft(x: f32, ceiling: f32) -> f32 {
    let x = (x / ceiling).clamp(-3.0, 3.0);
    ceiling * x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

#[derive(Smoothers)]
#[smoothers(params = WorldlineParams)]
struct Controls {
    pitch: Smoother,
    doppler: Smoother,
    fold: Smoother,
    mix: Smoother,
    output: Smoother,
}

pub struct Worldline {
    params: Arc<WorldlineParams>,
    controls: Controls,
    sample_rate: f32,
    clock: Clock,
    history: History,
    grains: Grains,
    /// Last frame's depth in samples, and the speed it implied, eased.
    depth: f64,
    speed: f32,
    inertia: f32,
    /// Frames since the grains were last struck.
    since_strike: u32,
    restrike: u32,
    /// Last frame's wet, toned for the fold.
    folded: [f32; 2],
    head: [Coupler; 2],
    fold_top: [Svf; 2],
    taps: WorldlineTaps,
    /// What the machine costs a block: the fold, the line and the
    /// grains run interleaved per sample, so the frame is the one stage.
    cost: CostTaps,
}

impl Plugin for Worldline {
    const INFO: Info = Info {
        id: "audio.bitdepth.worldline.vst3",
        name: "Worldline",
        vendor: "Bitdepth Audio",
        url: "",
        description: "A time warp you draw: where in the past the playhead sits, step by step.",
        features: &[Feature::AudioEffect, Feature::Delay, Feature::Stereo],
        ..Info::EFFECT
    };
    type Params = WorldlineParams;

    fn controls(params: &Self::Params) -> stave::Controls {
        stave::Controls::from_params(params)
    }
    /// The read kernel widens with the rate: a catch-up an octave up
    /// (rate 4) is the costliest frame.
    const CPU_BUDGET: Budget = Budget::per_channel(1_000.0);

    fn new(params: &Arc<WorldlineParams>, telemetry: &Telemetry) -> Self {
        Self {
            controls: Controls::new(params),
            params: params.clone(),
            sample_rate: 48_000.0,
            clock: Clock::new(),
            history: History::new(),
            grains: Grains::new(),
            depth: 0.0,
            speed: 1.0,
            inertia: 1.0,
            since_strike: 0,
            restrike: 0,
            folded: [0.0; 2],
            head: [Coupler::new(hz(HEAD_LOW_HZ)), Coupler::new(hz(HEAD_LOW_HZ))],
            fold_top: [Svf::new(hz(FOLD_TOP_HZ), FOLD_Q); 2],
            taps: WorldlineTaps::new(telemetry),
            cost: CostTaps::new(telemetry, cost_tap_ids!("machine")),
        }
    }

    fn prepare(&mut self, env: &Environment) {
        let sample_rate = env.sample_rate;
        self.sample_rate = sample_rate;
        self.controls.prepare(env);
        self.history.prepare(((MAX_CYCLE_S + MARGIN_S) * f64::from(sample_rate)) as usize);
        self.grains.prepare(sample_rate);
        self.inertia = 1.0 - (-1.0 / (INERTIA_S * sample_rate)).exp();
        self.restrike = (RESTRIKE_S * sample_rate) as u32;
        for d in &mut self.head {
            d.prepare(sample_rate);
        }
        for f in &mut self.fold_top {
            f.prepare(sample_rate);
            f.set(hz(FOLD_TOP_HZ.min(0.45 * sample_rate)), FOLD_Q);
        }
        self.cost.prepare(sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        self.clock.reset();
        self.history.clear();
        self.grains.reset();
        self.depth = 0.0;
        self.speed = 1.0;
        self.since_strike = 0;
        self.folded = [0.0; 2];
        for d in &mut self.head {
            d.reset();
        }
        for f in &mut self.fold_top {
            f.reset();
        }
    }

    fn process(&mut self, block: &mut Block<'_>) {
        let p = &self.params;
        // 1. Bind: the line as drawn, the cycle's length, the grains.
        let shape = Shape {
            speeds: core::array::from_fn(|k| f64::from(p.steps[k].speed.value())),
            jumps: core::array::from_fn(|k| f64::from(p.steps[k].jump.value())),
            glide: f64::from(p.glide.value()),
        };
        let line = if p.snap.value() { shape.snapped() } else { shape }.trace();
        let beats = CYCLE_BEATS[p.cycle.value().0 as usize];
        self.clock.bind(block.transport(), beats, f64::from(p.tempo.value()), f64::from(self.sample_rate));
        let step = self.clock.cycle() / STEPS as f64;
        let (size, spray) = (p.size.value() * 0.001 * self.sample_rate, p.spray.value());

        // 2. The audio block.
        let ControlsRamps {
            pitch: mut pitch_ramp,
            doppler: mut doppler_ramp,
            fold: mut fold_ramp,
            mix: mut mix_ramp,
            output: mut out_ramp,
        } = self.controls.ramp(block, p);
        let (clock, history, grains) = (&mut self.clock, &mut self.history, &mut self.grains);
        let (depth, speed, since_strike) = (&mut self.depth, &mut self.speed, &mut self.since_strike);
        let (folded, head, fold_top) = (&mut self.folded, &mut self.head, &mut self.fold_top);
        let (inertia, restrike) = (self.inertia, self.restrike);
        let mut phase = 0.0;

        let frames = block.frames();
        let lanes = block.lanes::<2>();
        let active = lanes.active();
        self.cost.measure(frames, || lanes.run(|fr| {
            let dry = if active >= 2 { [fr.input(0), fr.input(1)] } else { [fr.input(0); 2] };

            // The past takes this frame, and what FOLD sends back.
            let fold = fold_ramp.next() * MAX_FOLD;
            history.write([dry[0] + fold * folded[0], dry[1] + fold * folded[1]]);

            // The line: where the playhead is, and how fast it got there.
            phase = clock.tick();
            let at = MIN_DELAY + line.depth(phase) * step;
            let moved = at - *depth;
            *depth = at;
            let leapt = moved.abs() > JUMP;
            let jump = leapt && *since_strike >= restrike;
            *since_strike = if jump { 0 } else { since_strike.saturating_add(1) };
            let target = if leapt { 1.0 } else { 1.0 - moved as f32 };
            *speed += (target - *speed) * inertia;

            // The grains take DOPPLER of that speed as their own rate.
            let pitch = (pitch_ramp.next() * (core::f32::consts::LN_2 / 12.0)).exp();
            let rate = (pitch * (1.0 + doppler_ramp.next() * (*speed - 1.0))).clamp(-MAX_RATE, MAX_RATE);
            let read = grains.tick(history, Play { depth: at, rate, speed: *speed, size, spray, jump });
            let wet = [head[0].tick(read[0]), head[1].tick(read[1])];
            for ch in 0..2 {
                folded[ch] = soft(fold_top[ch].taps(wet[ch]).lp, FOLD_CEILING);
            }

            let a = mix_ramp.next() * core::f32::consts::FRAC_PI_2;
            // MIX 0 is bit-exact: cos(0) = 1 exactly, sin(0) = 0 exactly.
            let (dg, wg) = (a.cos(), a.sin());
            let og = db_to_amp(out_ramp.next());
            if active >= 2 {
                fr.write(0, (dry[0] * dg + wet[0] * wg) * og);
                fr.write(1, (dry[1] * dg + wet[1] * wg) * og);
            } else if active == 1 {
                fr.write(0, (dry[0] * dg + 0.5 * (wet[0] + wet[1]) * wg) * og);
            }
        }));

        // 3. What happened, reported out.
        self.taps.publish(phase, (self.depth - MIN_DELAY) / (step * MAX_DEPTH), self.speed);
    }

    /// The line reaches a cycle back; with FOLD the past keeps what it
    /// is fed.
    fn tail(&self) -> Tail {
        if self.params.fold.value() > 0.0 {
            Tail::Infinite
        } else {
            Tail::Samples(((MAX_CYCLE_S + 1.0) * f64::from(self.sample_rate)) as u32)
        }
    }

    fn face(params: &WorldlineParams) -> Option<Face> {
        Some(crate::editor::face(params))
    }

    fn presets(params: &WorldlineParams) -> Vec<Preset> {
        crate::presets::presets(params)
    }
}
