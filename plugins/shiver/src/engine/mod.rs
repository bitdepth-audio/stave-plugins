//! The shiver ENGINE. The engine is its COMPONENTS; `process` below is
//! the whole dance:
//! * `clock.rs` — `Clock`: where the wave is (the host's beat, or free).
//! * `wave.rs` — the wave's shapes, LEAN, SWING and CHOP's pattern.
//! * `modes.rs` — `Modes`: the seven ways the wave moves the sound,
//!   built from `photocell.rs`, `tube.rs`, `bands.rs` and `warble.rs`.
//! * `feed.rs` — `ShiverTaps`, `Feed`: the rate, the level and the
//!   traces the face scrolls.
//!
//! Per frame: the clock moves on; the right channel's wave runs STEREO
//! behind the left; the mode makes the wet; a mode switch crossfades
//! the old mode out and the new one in over [`FADE_S`]; MIX, OUTPUT.
//! At DEPTH 0 (any mode but BIAS) the input passes bit for bit.

use stave::prelude::*;

use crate::params::{ShiverParams, DIVISION_BEATS};

mod bands;
mod clock;
mod feed;
mod modes;
mod photocell;
mod tube;
mod warble;
pub mod wave;

use self::clock::Clock;
use self::feed::Feed;
pub use self::feed::{ShiverTaps, POINTS, TRACES};
use self::modes::{Ctx, Modes};
pub use self::warble::CENTS;

/// A mode switch's crossfade (s).
const FADE_S: f64 = 0.03;
/// OPTICAL and DIRECTION glide this long (s).
const SWITCH_S: f64 = 0.05;
/// The band filters, the tube's drive and the tape's swing are re-aimed
/// every this many frames.
const CONTROL_FRAMES: usize = 16;

#[derive(Smoothers)]
#[smoothers(params = ShiverParams)]
struct Controls {
    rate: Smoother,
    depth: Smoother,
    shape: Smoother,
    lean: Smoother,
    stereo: Smoother,
    swing: Smoother,
    bias: Smoother,
    thump: Smoother,
    crossover: Smoother,
    mix: Smoother,
    output: Smoother,
}

pub struct Shiver {
    params: Arc<ShiverParams>,
    controls: Controls,
    sample_rate: f64,
    clock: Clock,
    modes: Modes,
    feed: Feed,
    /// The mode playing, the one fading out, and how far the fade is.
    now: usize,
    prev: usize,
    fade: f64,
    fade_step: f64,
    optical: f64,
    turn: f64,
    switch_step: f64,
    swing_aim: f64,
    frame: usize,
}

impl Shiver {
    /// Land on the params at once (prepare, reset).
    fn snap(&mut self) {
        let p = &*self.params;
        self.now = p.mode.value().0 as usize;
        self.prev = self.now;
        self.fade = 1.0;
        self.optical = if p.optical.value() { 1.0 } else { 0.0 };
        self.turn = if p.direction.value().0 == 0 { 1.0 } else { -1.0 };
        self.modes.tube.set_drive(f64::from(p.bias.value()));
        let x = f64::from(p.crossover.value());
        self.modes.harmonic.tune(x, self.sample_rate);
        self.modes.spiral.tune(x, self.sample_rate);
        self.swing_aim = self.modes.warble.swing(f64::from(p.rate.value()), self.sample_rate);
        self.frame = 0;
    }
}

/// `v` stepped toward `target` by `step`.
#[inline]
fn toward(v: f64, target: f64, step: f64) -> f64 {
    if v < target { (v + step).min(target) } else { (v - step).max(target) }
}

impl Plugin for Shiver {
    const INFO: Info = Info {
        id: "audio.bitdepth.shiver.vst3",
        name: "Shiver",
        vendor: "Bitdepth Audio",
        url: "",
        description: "Tremolo: clean, tube bias, harmonic, pan, and stranger shapes: a spiral, a chop, a tape warble.",
        features: &[Feature::AudioEffect, Feature::Stereo],
        ..Info::EFFECT
    };
    /// Measured (perf check, release, M-series build host), ns a sample
    /// a channel: AMPLITUDE ~51, WARBLE ~46, BIAS hot ~82, SPIRAL ~101,
    /// the searched worst knobs ~123–150. A mode switch runs two modes
    /// for 30 ms (BIAS into SPIRAL ~185); the budget is twice the
    /// steady worst.
    const CPU_BUDGET: Budget = Budget::per_channel(300.0);
    type Params = ShiverParams;

    fn controls(params: &Self::Params) -> stave::Controls {
        stave::Controls::from_params(params)
    }

    fn new(params: &Arc<ShiverParams>, telemetry: &Telemetry) -> Self {
        Self {
            controls: Controls::new(params),
            params: params.clone(),
            sample_rate: 48_000.0,
            clock: Clock::new(),
            modes: Modes::new(),
            feed: Feed::new(telemetry),
            now: 0,
            prev: 0,
            fade: 1.0,
            fade_step: 1.0,
            optical: 0.0,
            turn: 1.0,
            switch_step: 1.0,
            swing_aim: 0.0,
            frame: 0,
        }
    }

    fn prepare(&mut self, env: &Environment) {
        self.sample_rate = f64::from(env.sample_rate);
        self.controls.prepare(env);
        self.modes.prepare(self.sample_rate);
        self.feed.prepare(self.sample_rate);
        self.fade_step = 1.0 / (FADE_S * self.sample_rate);
        self.switch_step = 1.0 / (SWITCH_S * self.sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        self.clock.reset();
        self.modes.reset();
        self.feed.reset();
        self.snap();
    }

    fn process(&mut self, block: &mut Block<'_>) {
        let p = &*self.params;
        let sample_rate = self.sample_rate;
        let beats = DIVISION_BEATS[(p.division.value().0 as usize).min(DIVISION_BEATS.len() - 1)];
        let synced = self.clock.bind(block.transport(), p.sync.value(), beats, sample_rate);

        // A new mode waits for the last fade to finish, then fades in.
        let want = p.mode.value().0 as usize;
        if want != self.now && self.fade >= 1.0 {
            self.prev = self.now;
            self.now = want;
            self.fade = 0.0;
            self.modes.enter(want);
        }
        let optical_aim = if p.optical.value() { 1.0 } else { 0.0 };
        let turn_aim = if p.direction.value().0 == 0 { 1.0 } else { -1.0 };

        let ControlsRamps {
            rate: mut rate_ramp,
            depth: mut depth_ramp,
            shape: mut shape_ramp,
            lean: mut lean_ramp,
            stereo: mut stereo_ramp,
            swing: mut swing_ramp,
            bias: mut bias_ramp,
            thump: mut thump_ramp,
            crossover: mut crossover_ramp,
            mix: mut mix_ramp,
            output: mut out_ramp,
        } = self.controls.ramp(block, p);
        let (clock, modes, feed) = (&mut self.clock, &mut self.modes, &mut self.feed);
        let (now, prev, fade, optical, turn, swing_aim, frame) =
            (self.now, self.prev, &mut self.fade, &mut self.optical, &mut self.turn, &mut self.swing_aim, &mut self.frame);
        let (fade_step, switch_step) = (self.fade_step, self.switch_step);
        let mut hz = synced.unwrap_or(f64::from(p.rate.value()));

        let lanes = block.lanes::<2>();
        let active = lanes.active();
        lanes.run(|fr| {
            let rate = f64::from(rate_ramp.next());
            let (bias, crossover) = (bias_ramp.next(), crossover_ramp.next());
            hz = synced.unwrap_or(rate);
            if frame.is_multiple_of(CONTROL_FRAMES) {
                modes.tube.set_drive(f64::from(bias));
                modes.harmonic.tune(f64::from(crossover), sample_rate);
                modes.spiral.tune(f64::from(crossover), sample_rate);
                *swing_aim = modes.warble.swing(hz, sample_rate);
            }
            *frame += 1;
            *optical = toward(*optical, optical_aim, switch_step);
            *turn = toward(*turn, turn_aim, 2.0 * switch_step);

            let pos = clock.tick(rate / sample_rate);
            let behind = f64::from(stereo_ramp.next()) / 360.0;
            let cx = Ctx {
                pos: [pos, (pos - behind).rem_euclid(wave::LOOP)],
                hz,
                depth: f64::from(depth_ramp.next()),
                shape: f64::from(shape_ramp.next()),
                lean: f64::from(lean_ramp.next()),
                swing: f64::from(swing_ramp.next()),
                thump: f64::from(thump_ramp.next()),
                optical: *optical,
                turn: *turn,
            };

            let x = if active >= 2 { [fr.input(0), fr.input(1)] } else { [fr.input(0); 2] };
            modes.write(x, *swing_aim);
            let mut show = [1.0f64; TRACES];
            let mut y = modes.frame(now, x, &cx, &mut show);
            if *fade < 1.0 {
                let old = modes.frame(prev, x, &cx, &mut [1.0; TRACES]);
                let w = *fade as f32;
                y = [old[0] + (y[0] - old[0]) * w, old[1] + (y[1] - old[1]) * w];
                *fade = (*fade + fade_step).min(1.0);
            }

            // MIX 100% is the wet exactly; OUTPUT 0 dB is no multiply.
            let mix = mix_ramp.next();
            if mix < 1.0 {
                y = [x[0] + (y[0] - x[0]) * mix, x[1] + (y[1] - x[1]) * mix];
            }
            let db = out_ramp.next();
            if db != 0.0 {
                let g = db_to_amp(db);
                y = [y[0] * g, y[1] * g];
            }

            feed.write(&show, y[0].abs().max(y[1].abs()));
            if active >= 2 {
                fr.write(0, y[0]);
                fr.write(1, y[1]);
            } else if active == 1 {
                fr.write(0, 0.5 * (y[0] + y[1]));
            }
        });

        self.feed.set_rate(hz);
        self.feed.publish();
    }

    /// The tape's longest delay, the band filters and the glides.
    fn tail(&self) -> Tail {
        Tail::Samples((0.1 * self.sample_rate) as u32)
    }

    fn face(params: &ShiverParams) -> Option<Face> {
        Some(crate::editor::face(params))
    }

    fn presets(params: &ShiverParams) -> Vec<Preset> {
        crate::presets::presets(params)
    }
}
