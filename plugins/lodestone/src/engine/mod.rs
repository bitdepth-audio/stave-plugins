//! The lodestone ENGINE. The engine is its COMPONENTS; `process` below
//! is the whole dance:
//! * `magnet.rs` — `Magnet`: the ball on its spring over the wells.
//! * `scope.rs` — `LodestoneTaps`, `Scope`: the wells, how stuck the
//!   ball is, and the scope's capture.
//!
//! Signal, per channel: the input runs eight times oversampled through
//! the ball and back down; the dry waits the same 93 samples, so MIX
//! blends two aligned signals. The wells' spacing is GRID, scaled by the
//! linked input level to the power FOLLOW, breathing by DRIFT.

use stave::prelude::*;

use crate::params::LodestoneParams;

mod magnet;
mod scope;

use self::magnet::{Magnet, MAX_STRENGTH};
pub use self::scope::{LodestoneTaps, SCOPE_RATE};
use self::scope::Scope;

/// The 8× region's round trip (66 + 18 + 9 samples), and the dry's wait.
pub const LATENCY: u32 = 93;
/// The ball is re-tuned every this many frames (the smoothers move
/// slower than that).
const CONTROL_FRAMES: usize = 16;
/// FOLLOW measures the level against this peak: at it, the wells are
/// GRID apart whatever FOLLOW says (about −12 dBFS).
const REFERENCE: f64 = 0.25;
/// The quietest level FOLLOW scales by (−80 dBFS).
const LEVEL_FLOOR: f64 = 1e-4;
/// The level follower: quick to rise, slow to fall.
const ATTACK_S: f32 = 0.002;
const RELEASE_S: f32 = 0.12;
/// DRIFT: how far the wells breathe at 100%, and how slowly.
const DRIFT_DEPTH: f64 = 0.35;
const DRIFT_HZ: f64 = 0.37;
/// A ball moving less than this share of a well a frame is stuck.
const STUCK: f64 = 0.004;

#[derive(Smoothers)]
#[smoothers(params = LodestoneParams)]
struct Controls {
    magnet: Smoother,
    grid: Smoother,
    follow: Smoother,
    pull: Smoother,
    wobble: Smoother,
    drift: Smoother,
    mix: Smoother,
    output: Smoother,
}

type Region = Oversampled2x<Oversampled2x<Oversampled2x<Magnet>>>;

pub struct Lodestone {
    params: Arc<LodestoneParams>,
    controls: Controls,
    sample_rate: f32,
    balls: [Region; 2],
    /// The dry, waiting out the region's latency.
    dry: [[f32; LATENCY as usize]; 2],
    head: usize,
    level: f32,
    attack: f32,
    release: f32,
    /// DRIFT's phase (cycles) and step a frame.
    drift_phase: f64,
    drift_step: f64,
    spacing: f64,
    last: f64,
    scope: Scope,
    /// What the machine costs a block: the follower, two oversampled
    /// balls and the mix run interleaved per sample, so the frame is the
    /// one stage.
    cost: CostTaps,
}

fn region() -> Region {
    Oversampled2x::front(Oversampled2x::nested(Oversampled2x::nested(Magnet::new())))
}

impl Plugin for Lodestone {
    const INFO: Info = Info {
        id: "audio.bitdepth.lodestone.vst3",
        name: "Lodestone",
        vendor: "Bitdepth Audio",
        url: "",
        description: "Magnetic distortion: the wave is a ball on a spring, sticking in wells and slipping free.",
        features: &[Feature::AudioEffect, Feature::Distortion, Feature::Stereo],
        ..Info::EFFECT
    };
    /// Two balls eight times oversampled (a sine and cosine each inner
    /// step) and their half-band pairs: ~600 ns a sample a channel on the
    /// M-series build host.
    const CPU_BUDGET: Budget = Budget::per_channel(1_000.0);
    type Params = LodestoneParams;

    fn controls(params: &Self::Params) -> stave::Controls {
        stave::Controls::from_params(params)
    }

    fn new(params: &Arc<LodestoneParams>, telemetry: &Telemetry) -> Self {
        Self {
            controls: Controls::new(params),
            params: params.clone(),
            sample_rate: 48_000.0,
            balls: [region(), region()],
            dry: [[0.0; LATENCY as usize]; 2],
            head: 0,
            level: 0.0,
            attack: 0.0,
            release: 0.0,
            drift_phase: 0.0,
            drift_step: 0.0,
            spacing: 0.06,
            last: 0.0,
            scope: Scope::new(telemetry),
            cost: CostTaps::new(telemetry, cost_tap_ids!("machine")),
        }
    }

    fn prepare(&mut self, env: &Environment) {
        let sample_rate = env.sample_rate;
        self.sample_rate = sample_rate;
        self.controls.prepare(env);
        for b in &mut self.balls {
            b.prepare(sample_rate);
        }
        self.attack = 1.0 - (-1.0 / (ATTACK_S * sample_rate)).exp();
        self.release = 1.0 - (-1.0 / (RELEASE_S * sample_rate)).exp();
        self.drift_step = DRIFT_HZ / f64::from(sample_rate);
        self.scope.prepare(sample_rate);
        self.cost.prepare(sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        for b in &mut self.balls {
            b.reset();
        }
        self.dry = [[0.0; LATENCY as usize]; 2];
        self.head = 0;
        self.level = 0.0;
        self.drift_phase = 0.0;
        self.last = 0.0;
        self.scope.reset();
    }

    fn process(&mut self, block: &mut Block<'_>) {
        let p = &self.params;
        let ControlsRamps {
            magnet: mut magnet_ramp,
            grid: mut grid_ramp,
            follow: mut follow_ramp,
            pull: mut pull_ramp,
            wobble: mut wobble_ramp,
            drift: mut drift_ramp,
            mix: mut mix_ramp,
            output: mut out_ramp,
        } = self.controls.ramp(block, p);
        let (balls, dry_line, scope) = (&mut self.balls, &mut self.dry, &mut self.scope);
        let (head, level, drift_phase, spacing, last) =
            (&mut self.head, &mut self.level, &mut self.drift_phase, &mut self.spacing, &mut self.last);
        let (attack, release, drift_step) = (self.attack, self.release, self.drift_step);

        let frames = block.frames();
        let (in_buf, out_buf) = block.io();
        let in_chans = in_buf.channel_count();
        let out_chans = out_buf.channel_count();
        let active = in_chans.min(out_chans).min(2);
        for c in active..out_chans {
            out_buf.channel_mut(c)[..frames].fill(0.0);
        }
        if active == 0 {
            self.scope.publish(self.spacing, self.last);
            return;
        }
        self.cost.measure(frames, || {
            let mut in_arr = [[0.0f32; CONTROL_FRAMES]; 2];
            let mut wet_arr = [[0.0f32; CONTROL_FRAMES]; 2];
            let mut mix_arr = [0.0f32; CONTROL_FRAMES];
            let mut og_arr = [0.0f32; CONTROL_FRAMES];
            let mut out0 = [0.0f32; CONTROL_FRAMES];
            let mut out1 = [0.0f32; CONTROL_FRAMES];
            let mut start = 0;
            while start < frames {
                let len = (frames - start).min(CONTROL_FRAMES);
                let end = start + len;
                let s0 = &in_buf.channel(0)[start..end];
                if active >= 2 {
                    let s1 = &in_buf.channel(1)[start..end];
                    in_arr[0][..len].copy_from_slice(s0);
                    in_arr[1][..len].copy_from_slice(s1);
                } else {
                    in_arr[0][..len].copy_from_slice(s0);
                    in_arr[1][..len].copy_from_slice(s0);
                }
                for f in 0..len {
                    let peak = in_arr[0][f].abs().max(in_arr[1][f].abs());
                    *level += (peak - *level) * if peak > *level { attack } else { release };
                    let (strength, grid, follow) = (magnet_ramp.next(), grid_ramp.next(), follow_ramp.next());
                    let (pull, wobble, drift) = (pull_ramp.next(), wobble_ramp.next(), drift_ramp.next());
                    *drift_phase = (*drift_phase + drift_step).fract();
                    if f == 0 {
                        let scale = (f64::from(*level).max(LEVEL_FLOOR) / REFERENCE).powf(f64::from(follow));
                        let base = f64::from(db_to_amp(grid)) * scale;
                        for (ch, ball) in balls.iter_mut().enumerate() {
                            let wave = (core::f64::consts::TAU * (*drift_phase + 0.25 * ch as f64)).sin();
                            let d = base * (1.0 + DRIFT_DEPTH * f64::from(drift) * wave);
                            ball.inner.inner.inner.set(f64::from(pull), f64::from(wobble), MAX_STRENGTH * f64::from(strength), d);
                            if ch == 0 {
                                *spacing = d;
                            }
                        }
                    }
                    mix_arr[f] = mix_ramp.next();
                    og_arr[f] = db_to_amp(out_ramp.next());
                }
                wet_arr[0][..len].copy_from_slice(&in_arr[0][..len]);
                wet_arr[1][..len].copy_from_slice(&in_arr[1][..len]);
                balls[0].process(&mut wet_arr[0][..len]);
                balls[1].process(&mut wet_arr[1][..len]);

                let at = balls[0].inner.inner.inner.position();
                let stuck = (at - *last).abs() < STUCK * *spacing * (len as f64);
                *last = at;

                for f in 0..len {
                    let dry = [dry_line[0][*head], dry_line[1][*head]];
                    dry_line[0][*head] = in_arr[0][f];
                    dry_line[1][*head] = in_arr[1][f];
                    *head = (*head + 1) % LATENCY as usize;
                    scope.write(dry[0], wet_arr[0][f], stuck);
                    let m = mix_arr[f];
                    let og = og_arr[f];
                    let out = [dry[0] * (1.0 - m) + wet_arr[0][f] * m, dry[1] * (1.0 - m) + wet_arr[1][f] * m];
                    out0[f] = out[0] * og;
                    out1[f] = out[1] * og;
                }
                if active >= 2 {
                    out_buf.channel_mut(0)[start..end].copy_from_slice(&out0[..len]);
                    out_buf.channel_mut(1)[start..end].copy_from_slice(&out1[..len]);
                } else {
                    for f in 0..len {
                        out0[f] = 0.5 * (out0[f] + out1[f]);
                    }
                    out_buf.channel_mut(0)[start..end].copy_from_slice(&out0[..len]);
                }
                start = end;
            }
        });

        self.scope.publish(self.spacing, self.last);
    }

    fn latency(&self) -> u32 {
        LATENCY
    }

    /// The ball settles within a few milliseconds of its spring.
    fn tail(&self) -> Tail {
        Tail::Samples(LATENCY + (0.05 * self.sample_rate) as u32)
    }

    fn face(params: &LodestoneParams) -> Option<Face> {
        Some(crate::editor::face(params))
    }

    fn presets(params: &LodestoneParams) -> Vec<Preset> {
        crate::presets::presets(params)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reported_latency_is_the_regions() {
        let mut r = region();
        r.prepare(48_000.0);
        assert_eq!(r.latency(), LATENCY);
    }
}
