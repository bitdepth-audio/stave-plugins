//! STILL — an optical studio compressor: stave-dsp's `OptoCompressor`
//! (Najnudel et al.'s minimal opto cell and side chain, a VTL5C3 vactrol)
//! per lane. PEAK drives the cell (how far the program lights the LED,
//! as an LA-2A's peak reduction), LEVEL is the make-up after it.

use stave::dsp::circuit::devices::photocell::Najnudel;
use stave::dsp::circuit::topologies::opto_compressor::OptoCompressor;
use stave::prelude::*;

/// The guitar's full scale, in volts at the cell: a hot pickup's peak.
const VOLTS_PER_UNIT: f64 = 1.0;
/// PEAK's span: the drive into the cell, dB (0 → the LED stays dark for
/// a normal pick; 1 → a soft pick already lights it).
const PEAK_LOW_DB: f64 = -6.0;
const PEAK_HIGH_DB: f64 = 32.0;

/// One opto compressor a lane.
#[derive(Clone)]
pub struct Still {
    lanes: [OptoCompressor; 2],
}

impl Still {
    pub fn new() -> Self {
        let lane = OptoCompressor::new(Najnudel::VTL5C3);
        Self { lanes: [lane.clone(), lane] }
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        for lane in &mut self.lanes {
            lane.prepare(sample_rate);
        }
    }

    pub fn reset(&mut self) {
        for lane in &mut self.lanes {
            lane.reset();
        }
    }

    /// The drive into the cell for PEAK (0..1), as a gain.
    #[inline]
    pub fn drive(peak: f32) -> f64 {
        10f64.powf((PEAK_LOW_DB + f64::from(peak) * (PEAK_HIGH_DB - PEAK_LOW_DB)) / 20.0) * VOLTS_PER_UNIT
    }

    /// One sample of lane `lane`: in at the cell's drive, out undone by
    /// the drive, then the make-up.
    #[inline]
    pub fn process_sample(&mut self, lane: usize, x: f32, drive: f64, makeup: f32) -> f32 {
        (self.lanes[lane].tick_f64(f64::from(x) * drive) / drive) as f32 * makeup
    }
}

impl Default for Still {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peak_of(still: &mut Still, amplitude: f32, peak: f32) -> f32 {
        let drive = Still::drive(peak);
        (0..48_000)
            .map(|n| {
                let x = amplitude * (core::f32::consts::TAU * 220.0 * n as f32 / 48_000.0).sin();
                still.process_sample(0, x, drive, 1.0)
            })
            .skip(24_000)
            .fold(0.0f32, |m, y| m.max(y.abs()))
    }

    #[test]
    fn quiet_passes_and_loud_is_held_down_the_more_peak_lights_it() {
        let mut still = Still::new();
        still.prepare(48_000.0);
        let quiet = peak_of(&mut still, 0.05, 0.3);
        assert!((quiet - 0.05).abs() < 0.005, "a quiet note passes: {quiet}");
        still.reset();
        let gentle = peak_of(&mut still, 0.5, 0.3);
        still.reset();
        let hard = peak_of(&mut still, 0.5, 1.0);
        assert!(gentle < 0.5 && hard < gentle, "more PEAK, more reduction: {gentle} {hard}");
    }
}
