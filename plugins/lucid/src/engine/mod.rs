//! The Lucid ENGINE. The engine is its COMPONENTS; `process` below is
//! the whole signal path:
//! * `analysis.rs` — `Analysis`: the mid's short-time spectrum → band powers.
//! * `model.rs` — `Model`: the ear (loudness, masking) → the curve.
//! * `solver.rs` — `Solver`: the curve → the bells' gains (least squares).
//! * `cascade.rs` — `Cascade`: forty bells, stereo-linked, zero latency.
//! * `level.rs` — `LevelMatch`: the loudness the curve adds, taken back.
//!
//! ```text
//!   in ─┬─► cascade ─► × boost · level match ─► mix ─► [delta] ─► output ─► out
//!       └─► mid ─► analysis ─► model ─► solver ─► (the cascade's targets)
//! ```
//!
//! With RECOVER, TAME, BRIGHTEN and BOOST at 0 the output is the input,
//! bit for bit, with no latency.

use stave::prelude::*;

use crate::bands::BANDS;
use crate::feed::{CURVE, GAINS, GATED, LEN, LEVEL, MATCH, POINTS, RATE, SPECTRUM};
use crate::params::LucidParams;

mod analysis;
mod cascade;
mod level;
pub(crate) mod model;
mod solver;

use self::analysis::Analysis;
use self::cascade::{Cascade, CONTROL};
use self::level::LevelMatch;
use self::model::{Model, Settings};
use self::solver::Solver;

/// LEVEL MATCH's gain glides at this time constant (s) between analyses.
const MATCH_GLIDE_S: f32 = 0.2;
/// DELTA's switch is a crossfade this long (s).
const DELTA_FADE_S: f32 = 0.01;

pub struct Lucid {
    params: Arc<LucidParams>,
    boost: Smoother,
    mix: Smoother,
    output: Smoother,
    analysis: Analysis,
    model: Model,
    solver: Solver,
    cascade: Cascade,
    level: LevelMatch,
    /// The curve's target and where it is now (glided as the bells are).
    curve: [f32; BANDS],
    shown: [f32; BANDS],
    bells: [f32; BANDS],
    /// LEVEL MATCH: the target (dB), the glided value (dB), and the
    /// linear gain ramped across each control tick.
    match_target: f32,
    match_db: f32,
    match_gain: f32,
    match_step: f32,
    match_to: f32,
    /// DELTA's crossfade: 0 the processed sound, 1 the difference.
    delta: f32,
    telemetry: Arc<Telemetry>,
    feed: Vec<f32>,
    /// Frames until the next control tick.
    tick: usize,
    sample_rate: f32,
}

fn settings(p: &LucidParams) -> Settings {
    let (low, high) = (f64::from(p.low.value()), f64::from(p.high.value()));
    Settings {
        recover: f64::from(p.recover.value()),
        tame: f64::from(p.tame.value()),
        bias: f64::from(p.bias.value()),
        brighten: f64::from(p.brighten.value()),
        low: low.min(high),
        high: high.max(low),
    }
}

impl Plugin for Lucid {
    const INFO: Info = Info {
        id: "audio.bitdepth.lucid.vst3",
        name: "Lucid",
        vendor: "Bitdepth Audio",
        url: "",
        description: "Automatic mastering EQ that listens like an ear: it recovers what is masked, tames what dominates, with zero latency.",
        features: &[Feature::AudioEffect, Feature::Eq, Feature::Stereo],
        ..Info::EFFECT
    };
    /// Measured (perf check, release, M-series build host, 48 kHz): the
    /// defaults 104–122 ns a sample a channel, everything moving fast
    /// 106–130, the worst knobs 107–133 (two runs) — the forty bells are
    /// nearly all of it (the analysis and the ear model run once every
    /// 1024 samples). The budget is ~1.9× the worst.
    const CPU_BUDGET: Budget = Budget::per_channel(250.0);
    type Params = LucidParams;

    fn controls(params: &Self::Params) -> stave::Controls {
        stave::Controls::from_params(params)
    }

    fn new(params: &Arc<LucidParams>, telemetry: &Telemetry) -> Self {
        telemetry.claim_capture();
        Lucid {
            boost: Smoother::new(&params.boost),
            mix: Smoother::new(&params.mix),
            output: Smoother::new(&params.output),
            analysis: Analysis::new(),
            model: Model::new(),
            solver: Solver::new(),
            cascade: Cascade::new(),
            level: LevelMatch::new(),
            curve: [0.0; BANDS],
            shown: [0.0; BANDS],
            bells: [0.0; BANDS],
            match_target: 0.0,
            match_db: 0.0,
            match_gain: 1.0,
            match_step: 0.0,
            match_to: 1.0,
            delta: 0.0,
            telemetry: telemetry.shared(),
            feed: vec![0.0; LEN],
            params: params.clone(),
            tick: 0,
            sample_rate: 48_000.0,
        }
    }

    fn prepare(&mut self, env: &Environment) {
        let sr = env.sample_rate;
        self.sample_rate = sr;
        self.boost.prepare(env);
        self.mix.prepare(env);
        self.output.prepare(env);
        self.analysis.prepare(sr);
        self.model.calibrate(&self.analysis.pink());
        self.solver.prepare(sr);
        self.cascade.prepare(sr);
        self.level.prepare(sr, self.analysis.hop());
        self.reset();
    }

    fn reset(&mut self) {
        self.analysis.reset();
        self.model.reset();
        self.cascade.reset();
        self.level.reset();
        self.curve = [0.0; BANDS];
        self.shown = [0.0; BANDS];
        self.bells = [0.0; BANDS];
        (self.match_target, self.match_db, self.match_gain, self.match_step, self.match_to) = (0.0, 0.0, 1.0, 0.0, 1.0);
        self.delta = if self.params.delta.value() { 1.0 } else { 0.0 };
        self.tick = 0;
    }

    fn process(&mut self, block: &mut Block<'_>) {
        let p = &*self.params;
        let s = settings(p);
        let sr = self.sample_rate;
        // SPEED: the ear hears that long a stretch at once, and the bells
        // glide over a third of it.
        let speed_s = p.speed.value() * 0.001;
        self.analysis.follow(f64::from(speed_s));
        let glide = 1.0 - (-(CONTROL as f32) / ((speed_s / 3.0).max(0.02) * sr)).exp();
        let match_glide = 1.0 - (-(CONTROL as f32) / (MATCH_GLIDE_S * sr)).exp();
        let matching = p.level_match.value();
        let delta_to = if p.delta.value() { 1.0 } else { 0.0 };
        let delta_step = 1.0 / (DELTA_FADE_S * sr);
        let mut boost = self.boost.ramp(block, &p.boost);
        let mut mix = self.mix.ramp(block, &p.mix);
        let mut output = self.output.ramp(block, &p.output);
        let Lucid { analysis, model, solver, cascade, level, curve, shown, bells, telemetry, feed, tick, delta, .. } = self;
        let (match_target, match_db, match_gain, match_step, match_to) =
            (&mut self.match_target, &mut self.match_db, &mut self.match_gain, &mut self.match_step, &mut self.match_to);

        let lanes = block.lanes::<2>();
        let active = lanes.active();
        lanes.run(|fr| {
            let (l, r) = if active >= 2 { (fr.input(0), fr.input(1)) } else { (fr.input(0), fr.input(0)) };
            if *tick == 0 {
                *tick = CONTROL;
                cascade.control(glide);
                for k in 0..BANDS {
                    let v = shown[k] + (curve[k] - shown[k]) * glide;
                    shown[k] = if curve[k] == 0.0 && v.abs() < 1e-4 { 0.0 } else { v };
                }
                let t = if matching { *match_target } else { 0.0 };
                let m = *match_db + (t - *match_db) * match_glide;
                *match_db = if t == 0.0 && m.abs() < 1e-5 { 0.0 } else { m };
                // The last ramp has arrived: start this one exactly there.
                *match_gain = *match_to;
                *match_to = if *match_db == 0.0 { 1.0 } else { db_to_amp(*match_db) };
                *match_step = (*match_to - *match_gain) / CONTROL as f32;
            }
            *tick -= 1;

            if analysis.push(0.5 * (l + r)) {
                analysis.run();
                *curve = *model.listen(analysis.powers(), &s);
                solver.solve(curve, bells);
                cascade.aim(bells);
                if !model.gated() {
                    level.update(analysis.instant(), shown);
                    *match_target = level.gain_db() as f32;
                }
                let spectrum: &[f32; POINTS] = analysis.spectrum();
                feed[SPECTRUM..SPECTRUM + POINTS].copy_from_slice(spectrum);
                feed[GAINS..GAINS + BANDS].copy_from_slice(cascade.gains());
                feed[CURVE..CURVE + BANDS].copy_from_slice(shown);
                feed[RATE] = sr;
                feed[GATED] = if model.gated() { 1.0 } else { 0.0 };
                feed[MATCH] = *match_db;
                feed[LEVEL] = model.level() as f32;
                telemetry.write_capture(&[feed], telemetry.block());
            }

            let (mut wl, mut wr) = cascade.tick(l, r);
            if *match_step != 0.0 {
                *match_gain += *match_step;
            }
            let b = boost.next();
            let gain = if b == 0.0 { *match_gain } else { *match_gain * db_to_amp(b) };
            if gain != 1.0 {
                (wl, wr) = (wl * gain, wr * gain);
            }
            let m = mix.next();
            let (mut ol, mut or) = if m == 1.0 { (wl, wr) } else { (l + m * (wl - l), r + m * (wr - r)) };
            if *delta != delta_to {
                *delta = if delta_to > *delta { (*delta + delta_step).min(1.0) } else { (*delta - delta_step).max(0.0) };
            }
            if *delta == 1.0 {
                (ol, or) = (l - ol, r - or);
            } else if *delta > 0.0 {
                // Between the processed sound and the difference.
                let d = *delta;
                (ol, or) = (ol + d * (l - 2.0 * ol), or + d * (r - 2.0 * or));
            }
            let db = output.next();
            // Unity is bit-exact: no multiply at 0 dB.
            if db != 0.0 {
                let g = db_to_amp(db);
                (ol, or) = (ol * g, or * g);
            }
            if active >= 2 {
                fr.write(0, ol);
                fr.write(1, or);
            } else if active == 1 {
                fr.write(0, 0.5 * (ol + or));
            }
        });
    }

    fn latency(&self) -> u32 {
        0
    }

    /// The bells' ring-out (the lowest is the longest).
    fn tail(&self) -> Tail {
        Tail::Samples((0.2 * self.sample_rate) as u32)
    }

    fn face(params: &LucidParams) -> Option<Face> {
        Some(crate::editor::face(params))
    }

    fn presets(params: &LucidParams) -> Vec<Preset> {
        crate::presets::presets(params)
    }
}
