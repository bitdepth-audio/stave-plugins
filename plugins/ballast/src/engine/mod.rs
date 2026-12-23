//! The ballast ENGINE. The engine is its COMPONENTS; `process` below is
//! the whole dance, per channel:
//!
//! ```text
//!   x ─ Split(FREQ, LR8) ─┬─ high ─────────────────────────────┐
//!                         └─ low ─┬─ × ORIGINAL ───────────────┤ × (1 − SOLO)
//!                                 └─ Generator ─ HarmonicFilter ─ × INTENSITY ─┴─ Σ ─ × OUTPUT
//! ```
//!
//! * `crossover.rs` — `Split`: the phase-coherent LR8 crossover.
//! * `harmonics.rs` — `Generator`: harmonics 2–5 as powers of the low
//!   band's analytic signal (the algorithm, and why, live there).
//! * `harmonic_filter.rs` — `HarmonicFilter`: above FREQ, under 5×FREQ.
//! * `telemetry.rs` — `Ladder`: the harmonic ladder's meters.
//!
//! Zero latency: every stage is a causal IIR. No oversampling: the
//! generator's input is the low band (LR8 under ≤ 250 Hz, −96 dB by
//! 1 kHz), its highest power is the 5th, so everything it makes sits
//! under ~5 kHz at any FREQ — far from Nyquist at 44.1 kHz and up.
//! `tests/properties.rs` measures the inharmonic floor that would show
//! aliasing.

use stave::prelude::*;

mod crossover;
mod harmonic_filter;
mod harmonics;
mod telemetry;

use self::crossover::Split;
use self::harmonic_filter::HarmonicFilter;
pub use self::harmonics::{weights, Generator};
use self::telemetry::Ladder;
pub use self::telemetry::BallastTaps;
use crate::params::{BallastParameters, ORIGINAL_FLOOR_DB};

/// The filters follow a gliding FREQ (and the weights a gliding
/// CHARACTER) every this many frames.
const CONTROL_INTERVAL: usize = 16;
/// SOLO crossfades over this long instead of switching.
const SOLO_FADE_SECONDS: f32 = 0.01;

#[derive(Smoothers)]
#[smoothers(params = BallastParameters)]
struct Controls {
    frequency: Smoother,
    intensity: Smoother,
    character: Smoother,
    original: Smoother,
    output: Smoother,
}

#[derive(Clone)]
struct Lane {
    split: Split,
    generator: Generator,
    filter: HarmonicFilter,
}

impl Lane {
    fn new() -> Self {
        Self { split: Split::new(90.0), generator: Generator::new(), filter: HarmonicFilter::new() }
    }

    fn prepare(&mut self, sample_rate: f32, frequency_hz: f32) {
        self.split.prepare(sample_rate);
        self.generator.prepare(sample_rate);
        self.filter.prepare(sample_rate);
        self.tune(frequency_hz);
    }

    fn reset(&mut self) {
        self.split.reset();
        self.generator.reset();
        self.filter.reset();
    }

    fn tune(&mut self, frequency_hz: f32) {
        self.split.set(frequency_hz);
        self.filter.set(frequency_hz);
    }
}

/// HARMONIC gain for INTENSITY `i`: 2·i² (50 % is −6 dB, 100 % +6 dB,
/// 0 exactly nothing).
#[inline]
pub fn intensity_gain(i: f32) -> f32 {
    2.0 * i * i
}

/// ORIGINAL in dB as a gain: 0 dB is exactly 1, the floor exactly 0.
#[inline]
fn original_gain(db: f32) -> f32 {
    if db >= 0.0 {
        1.0
    } else if db <= ORIGINAL_FLOOR_DB as f32 + 1e-3 {
        0.0
    } else {
        db_to_amp(db)
    }
}

pub struct Ballast {
    params: Arc<BallastParameters>,
    controls: Controls,
    sample_rate: f32,
    lanes: PerChannel<Lane, 2>,
    /// FREQ and CHARACTER as last applied to the lanes.
    tuned_hz: f32,
    tuned_character: f32,
    weights: [f32; 4],
    /// SOLO's crossfade position (0 = full mix, 1 = harmonics alone).
    solo: f32,
    solo_step: f32,
    ladder: Ladder,
    /// What the machine costs a block: split, generator and filter run
    /// interleaved per sample, so the frame is the one stage.
    cost: CostTaps,
}

impl Plugin for Ballast {
    const INFO: Info = Info {
        id: "audio.bitdepth.ballast.vst3",
        name: "Ballast",
        vendor: "Bitdepth Audio",
        url: "",
        description: "A psychoacoustic bass enhancer: harmonics that let small speakers say the low notes.",
        features: &[Feature::AudioEffect, Feature::Eq, Feature::Stereo],
        ..Info::EFFECT
    };
    /// An LR8 split (eight biquads), a Hilbert pair, a follower, the
    /// powers and three filter sections a lane, ~22 serial f64 sections:
    /// measured ~146 ns a sample a channel on the M-series build host
    /// (perf check, defaults); the budget leaves a slower machine room.
    const CPU_BUDGET: Budget = Budget::per_channel(400.0);
    type Params = BallastParameters;

    fn controls(params: &Self::Params) -> stave::Controls {
        stave::Controls::from_params(params)
    }

    fn new(params: &Arc<BallastParameters>, telemetry: &Telemetry) -> Self {
        Self {
            controls: Controls::new(params),
            params: params.clone(),
            sample_rate: 48_000.0,
            lanes: PerChannel::new(|_| Lane::new()),
            tuned_hz: 90.0,
            tuned_character: 0.35,
            weights: weights(0.35),
            solo: 0.0,
            solo_step: 1.0,
            ladder: Ladder::new(telemetry),
            cost: CostTaps::new(telemetry, cost_tap_ids!("machine")),
        }
    }

    fn prepare(&mut self, env: &Environment) {
        let sample_rate = env.sample_rate;
        self.sample_rate = sample_rate;
        self.controls.prepare(env);
        let p = &self.params;
        self.tuned_hz = p.frequency.value();
        self.tuned_character = p.character.value();
        self.weights = weights(self.tuned_character);
        for lane in self.lanes.iter_mut() {
            lane.reset();
            lane.prepare(sample_rate, self.tuned_hz);
        }
        self.solo = if p.solo.value() { 1.0 } else { 0.0 };
        self.solo_step = 1.0 / (SOLO_FADE_SECONDS * sample_rate).max(1.0);
        self.ladder.prepare(sample_rate);
        self.cost.prepare(sample_rate);
    }

    fn reset(&mut self) {
        for lane in self.lanes.iter_mut() {
            lane.reset();
        }
    }

    fn process(&mut self, block: &mut Block<'_>) {
        let p = &self.params;
        let solo_target = if p.solo.value() { 1.0 } else { 0.0 };
        let ControlsRamps {
            frequency: mut frequency_ramp,
            intensity: mut intensity_ramp,
            character: mut character_ramp,
            original: mut original_ramp,
            output: mut output_ramp,
        } = self.controls.ramp(block, p);
        let (lanes, ladder) = (&mut self.lanes, &mut self.ladder);
        let (tuned_hz, tuned_character, w) = (&mut self.tuned_hz, &mut self.tuned_character, &mut self.weights);
        let (solo, solo_step) = (&mut self.solo, self.solo_step);

        let frames = block.frames();
        let io = block.lanes::<2>();
        let active = io.active().min(2);
        self.cost.measure(frames, || io.run(|frame| {
            let (frequency, character) = (frequency_ramp.next(), character_ramp.next());
            if frame.index() % CONTROL_INTERVAL == 0 {
                if frequency != *tuned_hz {
                    *tuned_hz = frequency;
                    for lane in lanes.iter_mut() {
                        lane.tune(frequency);
                    }
                }
                if character != *tuned_character {
                    *tuned_character = character;
                    *w = weights(character);
                }
            }
            let harmonic_gain = intensity_gain(intensity_ramp.next());
            let original = original_gain(original_ramp.next());
            let output = output_ramp.next();
            let output = if output == 0.0 { 1.0 } else { db_to_amp(output) };
            *solo = if *solo < solo_target {
                (*solo + solo_step).min(solo_target)
            } else {
                (*solo - solo_step).max(solo_target)
            };
            let band = 1.0 - *solo;

            let mut levels = [0.0f32; 5];
            for ch in 0..active {
                let lane = &mut lanes[ch];
                let (low, high) = lane.split.tick(frame.input(ch));
                let generated = lane.generator.tick(low, w);
                let harmonics = lane.filter.tick(generated.sum) * harmonic_gain;
                let y = (high + low * original) * band + harmonics;
                frame.write(ch, y * output);
                levels[0] = levels[0].max(generated.fundamental * original * band);
                for (l, g) in levels[1..].iter_mut().zip(generated.levels) {
                    *l = l.max(g * harmonic_gain);
                }
            }
            ladder.write(levels);
        }));
        self.ladder.publish(frames);
    }

    /// The split and the harmonic filters ring briefly; nothing is held.
    fn tail(&self) -> Tail {
        Tail::Samples((0.25 * self.sample_rate) as u32)
    }

    fn face(params: &BallastParameters) -> Option<Face> {
        Some(crate::editor::face(params))
    }

    fn presets(params: &BallastParameters) -> Vec<Preset> {
        crate::presets::presets(params)
    }
}

#[cfg(test)]
mod performance_tests {
    use super::*;

    #[test]
    fn lane_cost_for_the_record() {
        const SAMPLES: usize = 480_000;
        let mut lane = Lane::new();
        lane.prepare(48_000.0, 90.0);
        let w = weights(0.35);
        let start = stave::Instant::now();
        let mut acc = 0.0f32;
        for i in 0..SAMPLES {
            let x = (core::f32::consts::TAU * 55.0 * i as f32 / 48_000.0).sin() * 0.5;
            let (low, high) = lane.split.tick(std::hint::black_box(x));
            let g = lane.generator.tick(low, &w);
            acc += high + low + lane.filter.tick(g.sum);
        }
        std::hint::black_box(acc);
        eprintln!("ballast lane ns/sample: {:.1}", start.elapsed().as_secs_f64() * 1e9 / SAMPLES as f64);
    }
}
