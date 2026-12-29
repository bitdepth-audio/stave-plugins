//! The undertow ENGINE. The engine is its COMPONENTS; `process` below is
//! the whole dance:
//! * `tracker.rs` — `Tracker`: what note is playing (YIN), glided.
//! * `sub.rs` — `Sub`: the band on the note, its phase divided, the tube.
//! * `tone.rs` — `Root`, `Growl`, `Floor`: the bell and the resonator on
//!   the note, the high-pass under it all.
//! * `telemetry.rs` — `Sonar`: the note, and the scope's capture.
//!
//! Signal: the dry's mid feeds the tracker, the sub and the growl; the
//! sub plays at the tracker's PRESENCE (only while a note is heard); ROOT
//! bells the stereo dry; sub and growl (mono) join it; FLOOR high-passes
//! the sum; MIX blends the untouched dry against it.

use stave::prelude::*;

use crate::params::{UndertowParams, INTERVAL_RATIOS};

mod sub;
mod telemetry;
mod tone;
mod tracker;

use self::sub::Sub;
use self::telemetry::Sonar;
pub use self::telemetry::{UndertowTaps, SCOPE_RATE};
use self::tone::{Floor, Growl, Root};
use self::tracker::Tracker;

/// The filters follow the gliding tuning every this many frames.
const CONTROL_FRAMES: usize = 16;

#[derive(Smoothers)]
#[smoothers(params = UndertowParams)]
struct Controls {
    sub: Smoother,
    focus: Smoother,
    drive: Smoother,
    width: Smoother,
    floor: Smoother,
    root: Smoother,
    growl: Smoother,
    mix: Smoother,
    output: Smoother,
}

pub struct Undertow {
    params: Arc<UndertowParams>,
    controls: Controls,
    sample_rate: f32,
    tracker: Tracker,
    sub: Sub,
    root: Root,
    growl: Growl,
    floor: Floor,
    note: f32,
    /// Frames since the filters last followed the tuning: carried across
    /// blocks, so a host's split (at its automation points) retunes on
    /// the same samples as whole blocks do.
    since_tune: usize,
    sonar: Sonar,
    /// What the machine costs a block: tracker, band, tube, bells and
    /// floor run interleaved per sample, so the frame is the one stage.
    cost: CostTaps,
}

impl Plugin for Undertow {
    const INFO: Info = Info {
        id: "audio.bitdepth.undertow.vst3",
        name: "Undertow",
        vendor: "Bitdepth Audio",
        url: "",
        description: "A pitch-tracking sub divided out of the input's own fundamental.",
        features: &[Feature::AudioEffect, Feature::Eq, Feature::Stereo],
        ..Info::EFFECT
    };
    /// The tracker (YIN every ~2.7 ms), the comb and two bands, the
    /// phasor's trig, a tube, two bells, a resonator and a 4-pole floor:
    /// ~515 ns a sample a channel at the worst knobs on the M-series
    /// build host; twice that leaves a slower machine room.
    const CPU_BUDGET: Budget = Budget::per_channel(1_000.0);
    type Params = UndertowParams;

    fn new(params: &Arc<UndertowParams>, telemetry: &Telemetry) -> Self {
        Self {
            controls: Controls::new(params),
            params: params.clone(),
            sample_rate: 48_000.0,
            tracker: Tracker::new(),
            sub: Sub::new(),
            root: Root::new(),
            growl: Growl::new(),
            floor: Floor::new(),
            note: 55.0,
            since_tune: 0,
            sonar: Sonar::new(telemetry),
            cost: CostTaps::new(telemetry, cost_tap_ids!("machine")),
        }
    }

    fn prepare(&mut self, env: &Environment) {
        let sample_rate = env.sample_rate;
        self.sample_rate = sample_rate;
        self.controls.prepare(env);
        self.tracker.prepare(sample_rate);
        self.sub.prepare(sample_rate);
        self.root.prepare(sample_rate);
        self.growl.prepare(sample_rate);
        self.floor.prepare(sample_rate);
        self.sonar.prepare(sample_rate);
        self.cost.prepare(sample_rate);
        self.note = 55.0;
        self.since_tune = 0;
    }

    fn reset(&mut self) {
        self.tracker.reset();
        self.sub.reset();
        self.root.reset();
        self.growl.reset();
        self.floor.reset();
        self.note = 55.0;
        self.since_tune = 0;
    }

    fn process(&mut self, block: &mut Block<'_>) {
        let p = &self.params;
        // 1. Bind: the interval and the tuning's glide.
        let ratio = INTERVAL_RATIOS[p.interval.value().0 as usize];
        self.tracker.set_glide(p.glide.value(), self.sample_rate);

        // 2. The audio block.
        let ControlsRamps {
            sub: mut sub_ramp,
            focus: mut focus_ramp,
            drive: mut drive_ramp,
            width: mut width_ramp,
            floor: mut floor_ramp,
            root: mut root_ramp,
            growl: mut growl_ramp,
            mix: mut mix_ramp,
            output: mut out_ramp,
        } = self.controls.ramp(block, p);
        let (tracker, sub, root, growl, floor, sonar) =
            (&mut self.tracker, &mut self.sub, &mut self.root, &mut self.growl, &mut self.floor, &mut self.sonar);
        let (note, since_tune) = (&mut self.note, &mut self.since_tune);
        let to_step = core::f32::consts::TAU / self.sample_rate;

        let frames = block.frames();
        let lanes = block.lanes::<2>();
        let active = lanes.active();
        self.cost.measure(frames, || lanes.run(|fr| {
            let dry = if active >= 2 { [fr.input(0), fr.input(1)] } else { [fr.input(0); 2] };
            let mid = 0.5 * (dry[0] + dry[1]);

            // The note, and everything tuned to it.
            *note = tracker.tick(mid);
            let (focus, drive, width) = (focus_ramp.next(), drive_ramp.next(), width_ramp.next());
            let (floor_hz, root_db) = (floor_ramp.next(), root_ramp.next());
            if *since_tune == 0 {
                sub.set(focus, drive);
                sub.tune(*note);
                root.tune(*note, root_db, width);
                growl.tune(*note);
                floor.set(floor_hz);
            }
            *since_tune = (*since_tune + 1) % CONTROL_FRAMES;

            let low = sub.tick(mid, *note * to_step, ratio) * sub_ramp.next() * tracker.presence();
            let grit = growl.tick(mid, growl_ramp.next());
            let bell = root.tick(dry);
            let wet = floor.tick([bell[0] + low + grit, bell[1] + low + grit]);
            sonar.write(mid, low);

            let m = mix_ramp.next();
            let og = db_to_amp(out_ramp.next());
            // MIX 0 is bit-exact: dry · 1 + wet · 0.
            let out = [dry[0] * (1.0 - m) + wet[0] * m, dry[1] * (1.0 - m) + wet[1] * m];
            if active >= 2 {
                fr.write(0, out[0] * og);
                fr.write(1, out[1] * og);
            } else if active == 1 {
                fr.write(0, 0.5 * (out[0] + out[1]) * og);
            }
        }));

        // 3. What happened, reported out.
        self.sonar.publish(self.note, self.tracker.voiced(), self.tracker.confidence());
    }

    /// The bells and the floor ring briefly; nothing is held.
    fn tail(&self) -> Tail {
        Tail::Samples((0.25 * self.sample_rate) as u32)
    }

    fn face(params: &UndertowParams) -> Option<Face> {
        Some(crate::editor::face(params))
    }

    fn presets(params: &UndertowParams) -> Vec<Preset> {
        crate::presets::presets(params)
    }
}
