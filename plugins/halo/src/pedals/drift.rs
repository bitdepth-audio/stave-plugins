//! DRIFT — an analog chorus: stave-dsp's `BucketBrigade` (an MN3007 with
//! its NE570 compander and Sallen–Key filters) per lane, its delay swept
//! by a triangle around 5 ms (the CE-2's centre), the right lane's sweep
//! a quarter-cycle behind for width. MIX blends the wet line against the
//! dry: half is the classic chorus, all of it a vibrato.

use stave::dsp::circuit::topologies::bucket_brigade::BucketBrigade;
use stave::dsp::units::seconds;
use stave::dsp::{Lfo, Waveform};
use stave::prelude::*;

/// The sweep's centre and its depth at DEPTH = 1, seconds.
const CENTRE_SECONDS: f32 = 0.005;
const DEPTH_SECONDS: f32 = 0.0035;
/// The line works in volts about the NE570's unity level.
const VOLTS_PER_UNIT: f64 = 0.775;
/// The delay is re-set this often (the clock moves smoothly between).
const SWEEP_INTERVAL: usize = 8;

#[derive(Clone)]
pub struct Drift {
    lines: [BucketBrigade; 2],
    sweeps: [Lfo; 2],
    sweep: [f32; 2],
    counter: usize,
}

impl Drift {
    pub fn new() -> Self {
        let mut sweep = Lfo::new(hz(0.8));
        sweep.set_waveform(Waveform::Triangle);
        let mut right = sweep;
        right.set_phase(0.25);
        Self { lines: [BucketBrigade::default(), BucketBrigade::default()], sweeps: [sweep, right], sweep: [0.0; 2], counter: 0 }
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        for line in &mut self.lines {
            line.prepare(sample_rate);
            line.set_delay(seconds(f64::from(CENTRE_SECONDS)));
        }
        for (i, sweep) in self.sweeps.iter_mut().enumerate() {
            sweep.prepare(sample_rate);
            sweep.set_phase(if i == 0 { 0.0 } else { 0.25 });
        }
        self.counter = 0;
    }

    pub fn reset(&mut self) {
        for line in &mut self.lines {
            line.reset();
        }
        for (i, sweep) in self.sweeps.iter_mut().enumerate() {
            sweep.set_phase(if i == 0 { 0.0 } else { 0.25 });
        }
        self.counter = 0;
    }

    /// One frame: `rate` Hz, `depth` and `mix` 0..1.
    #[inline]
    pub fn process_frame(&mut self, inputs: [f32; 2], channels: usize, rate: f32, depth: f32, mix: f32) -> [f32; 2] {
        let step = self.counter.is_multiple_of(SWEEP_INTERVAL);
        self.counter = self.counter.wrapping_add(1);
        let mut out = inputs;
        for lane in 0..channels.min(2) {
            self.sweeps[lane].set_frequency(hz(rate));
            self.sweep[lane] = self.sweeps[lane].next();
            if step {
                let delay = CENTRE_SECONDS + depth * DEPTH_SECONDS * self.sweep[lane];
                self.lines[lane].set_delay(seconds(f64::from(delay)));
            }
            let wet = (self.lines[lane].tick_f64(f64::from(inputs[lane]) * VOLTS_PER_UNIT) / VOLTS_PER_UNIT) as f32;
            out[lane] = inputs[lane] + mix * (wet - inputs[lane]);
        }
        out
    }
}

impl Default for Drift {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wet_line_is_a_moving_delay_of_the_input() {
        let mut drift = Drift::new();
        drift.prepare(48_000.0);
        let tone = |n: usize| 0.3 * (core::f32::consts::TAU * 440.0 * n as f32 / 48_000.0).sin();
        let wet: Vec<f32> = (0..48_000).map(|n| drift.process_frame([tone(n); 2], 2, 1.0, 1.0, 1.0)[0]).collect();
        let level = (wet[24_000..].iter().map(|s| s * s).sum::<f32>() / 24_000.0).sqrt();
        assert!((level - 0.3 / 2f32.sqrt()).abs() < 0.08, "the line keeps the level: {level}");
        // Swept, the wet tone's pitch moves (the line's Doppler): its
        // zero crossings per window vary where the dry tone's do not.
        let mut fast = Drift::new();
        fast.prepare(48_000.0);
        let swept: Vec<f32> = (0..48_000).map(|n| fast.process_frame([tone(n); 2], 2, 4.0, 1.0, 1.0)[0]).collect();
        let counts: Vec<usize> = swept[6_000..]
            .chunks(1_500)
            .map(|w| w.windows(2).filter(|p| p[0] < 0.0 && p[1] >= 0.0).count())
            .collect();
        let spread = counts.iter().max().unwrap() - counts.iter().min().unwrap();
        assert!(spread >= 2, "the pitch moves: {counts:?}");
        assert!(wet.iter().all(|s| s.is_finite()));
    }
}
