//! The replica ENGINE. `process` is the whole chain, per chunk of up
//! to 64 frames, every channel:
//!
//! ```text
//!   x ─┬─ × INPUT ─ MODEL (on/off) ─ IR (on/off, IR MIX) ─┐
//!      └──────────────────────────────────────────────────┴─ MIX ─ × OUTPUT
//! ```
//!
//! * `model.rs`       — `ModelStage`: the network per channel
//! * `convolution.rs` — `IrStage`: the partitioned convolver
//! * `swap.rs`        — `Exchange`/`Fader`: lock-free hand-over and the
//!   crossfade every swap and on/off makes
//! * `telemetry.rs`   — `ReplicaTaps`: what sounds, and two meters
//!
//! Zero latency: the network is causal and the convolver's head runs in
//! direct form. Nothing on the audio thread allocates, locks or reads a
//! file: the loader thread (library/loader.rs) builds every model and
//! response at the engine's rate and offers it; the engine takes it at
//! a block boundary and crossfades over 30 ms; what it displaces goes
//! back to the loader to be freed.

use stave::prelude::*;

mod convolution;
mod model;
pub mod swap;
mod telemetry;

use self::convolution::IrStage;
pub use self::convolution::IrPayload;
use self::model::ModelStage;
pub use self::model::ModelPayload;
use self::telemetry::Meters;
pub use self::telemetry::ReplicaTaps;
use crate::library::loader::Loader;
use crate::library::{self, Request, Shared, Status};
use crate::params::ReplicaParameters;

/// Frames processed at a time (the stages' stack buffers).
pub const CHUNK: usize = 64;
pub type Chunk = [f32; CHUNK];
/// Every swap and on/off crossfades over this long.
const FADE_SECONDS: f32 = 0.03;
/// The longest a model remembers: the standard WaveNet's receptive field.
const MODEL_TAIL: u32 = 4_096;
/// The longest response loaded, seconds (library/ir_file.rs).
const IR_TAIL_SECONDS: f32 = crate::library::ir_file::MAX_IR_SECONDS;

#[derive(Smoothers)]
#[smoothers(params = ReplicaParameters)]
struct Controls {
    input: Smoother,
    output: Smoother,
    mix: Smoother,
    ir_mix: Smoother,
}

pub struct Replica {
    params: Arc<ReplicaParameters>,
    shared: Arc<Shared>,
    controls: Controls,
    model: ModelStage,
    ir: IrStage,
    meters: Meters,
    sample_rate: f32,
    cost: CostTaps,
    /// Last: dropped (stopped and joined) after everything it feeds.
    _loader: Loader,
}

impl Replica {
    /// What is chosen and loaded (for tests and tools; locks).
    pub fn status(&self) -> Status {
        self.shared.status()
    }

    /// The serials of the model and response that sound now.
    pub fn sounding(&self) -> (Option<u64>, Option<u64>) {
        (self.model.serial(), self.ir.serial())
    }

    /// Load `model` and/or `ir` as a session restore would.
    pub fn request(&self, model: Option<Request>, ir: Option<Request>) {
        self.shared.request(model, ir);
    }
}

impl Plugin for Replica {
    const INFO: Info = Info {
        id: "audio.bitdepth.replica.vst3",
        name: "Replica",
        vendor: "Bitdepth Audio",
        url: "",
        description: "Your hardware, captured: neural models of amps, preamps and pedals, and impulse responses of cabinets and rooms.",
        features: &[Feature::AudioEffect, Feature::Distortion, Feature::Stereo],
        ..Info::EFFECT
    };
    /// With no model or response loaded the chain is a few multiplies a
    /// sample; a model costs what its size does and a response its
    /// length (tests/golden.rs and tests/convolution.rs print each).
    /// This budget is the empty chain's, with room.
    const CPU_BUDGET: Budget = Budget::per_channel(150.0);
    const STATE_VERSION: u32 = 1;
    type Params = ReplicaParameters;

    fn controls(params: &Self::Params) -> stave::Controls {
        stave::Controls::from_params(params)
    }

    fn new(params: &Arc<ReplicaParameters>, telemetry: &Telemetry) -> Self {
        let status = Tap::register(telemetry, ReplicaTaps::STATUS);
        Self {
            controls: Controls::new(params),
            shared: params.shared.clone(),
            params: params.clone(),
            model: ModelStage::default(),
            ir: IrStage::default(),
            meters: Meters::new(telemetry),
            sample_rate: 48_000.0,
            cost: CostTaps::new(telemetry, cost_tap_ids!("chain")),
            _loader: Loader::spawn(params, status),
        }
    }

    fn prepare(&mut self, env: &Environment) {
        let rate = env.sample_rate;
        self.sample_rate = rate;
        self.controls.prepare(env);
        let fade = (FADE_SECONDS * rate) as usize;
        self.model.prepare(rate, fade, self.params.model_on.value());
        self.ir.prepare(rate, fade, self.params.ir_on.value());
        self.meters.prepare(rate);
        self.cost.prepare(rate);
        self.shared.set_rate(rate);
    }

    fn reset(&mut self) {
        self.model.reset();
        self.ir.reset();
    }

    fn process(&mut self, block: &mut Block<'_>) {
        let stale_model = self.model.poll(&self.shared.models) == Some(false);
        let stale_ir = self.ir.poll(&self.shared.irs) == Some(false);
        if stale_model || stale_ir {
            // Built for a rate the engine has left: the loader rebuilds it.
            self.shared.rebuild.store(true, core::sync::atomic::Ordering::Release);
        }
        let p = &self.params;
        let (model_on, ir_on) = (p.model_on.value(), p.ir_on.value());
        let ControlsRamps { input: mut input_ramp, output: mut output_ramp, mix: mut mix_ramp, ir_mix: mut ir_mix_ramp } =
            self.controls.ramp(block, p);
        let frames = block.frames();
        let (model, ir, meters) = (&mut self.model, &mut self.ir, &mut self.meters);
        let (input, output) = block.io();
        let active = input.channel_count().min(output.channel_count()).min(2);
        self.cost.measure(frames, || {
            let mut start = 0;
            while start < frames {
                let n = CHUNK.min(frames - start);
                let mut dry = [[0.0f32; CHUNK]; 2];
                for ch in 0..active {
                    dry[ch][..n].copy_from_slice(&input.channel(ch)[start..start + n]);
                }
                let mut wet = dry;
                for i in 0..n {
                    let db = input_ramp.next();
                    let g = if db == 0.0 { 1.0 } else { db_to_amp(db) };
                    for ch in 0..active {
                        wet[ch][i] *= g;
                        meters.drive(wet[ch][i]);
                    }
                }
                model.process(&dry, &mut wet, n, active, model_on);
                let mut ir_mix = [0.0f32; CHUNK];
                for m in &mut ir_mix[..n] {
                    *m = ir_mix_ramp.next();
                }
                ir.process(&mut wet, n, active, ir_on, &ir_mix[..n]);
                for i in 0..n {
                    let mix = mix_ramp.next();
                    let db = output_ramp.next();
                    let g = if db == 0.0 { 1.0 } else { db_to_amp(db) };
                    for ch in 0..active {
                        let y = (dry[ch][i] + mix * (wet[ch][i] - dry[ch][i])) * g;
                        wet[ch][i] = y;
                        meters.out(y);
                    }
                }
                for ch in 0..active {
                    output.channel_mut(ch)[start..start + n].copy_from_slice(&wet[ch][..n]);
                }
                start += n;
            }
        });
        for ch in active..output.channel_count() {
            output.channel_mut(ch).fill(0.0);
        }
        self.meters.publish(frames, self.model.serial(), self.ir.serial());
    }

    /// The model's memory and the longest response loaded.
    fn tail(&self) -> Tail {
        Tail::Samples(MODEL_TAIL + (IR_TAIL_SECONDS * self.sample_rate) as u32)
    }

    fn face(params: &ReplicaParameters) -> Option<Face> {
        Some(crate::editor::face(params))
    }

    fn presets(params: &ReplicaParameters) -> Vec<Preset> {
        crate::presets::presets(params)
    }

    /// The chosen files' paths.
    fn save(&self) -> Vec<u8> {
        let p = &self.params;
        library::encode_state(&self.shared.chosen((p.model_file.value().0, p.ir_file.value().0)))
    }

    /// Ask the loader for the session's files (any path on disk); the
    /// choosers follow. This is also how a host loads a file of its
    /// choosing: a state chunk whose extra state names only the file(s)
    /// to change (library/mod.rs, "Host control").
    fn load(&mut self, bytes: &[u8], _version: u32) {
        use library::catalog::{slot_of, Kind};
        let (model, ir) = library::decode_state(bytes);
        // A chooser follows a file it lists, and steps back to "none" for
        // one it does not (a file outside the captures folder: the window
        // names it from the status, and no stale step points at another
        // file). A file the state does not mention leaves its chooser be.
        let slot = |kind, r: &Option<Request>| match r {
            Some(Request::Path(path)) => Some(slot_of(kind, path)),
            _ => None,
        };
        let (model_slot, ir_slot) = (slot(Kind::Model, &model), slot(Kind::Ir, &ir));
        // The choosers move under the request lock, so the loader takes
        // them as part of the request, not as a new choice.
        // The steps count as seen at once, so a save before the loader
        // wakes keeps the requested paths rather than resolving the steps.
        let (params, shared) = (&self.params, &self.shared);
        shared.request_with(model, ir, || {
            use core::sync::atomic::Ordering::Release;
            if let Some(s) = model_slot {
                params.model_file.restore(f64::from(s));
                shared.seen[0].store(s, Release);
            }
            if let Some(s) = ir_slot {
                params.ir_file.restore(f64::from(s));
                shared.seen[1].store(s, Release);
            }
        });
    }
}
