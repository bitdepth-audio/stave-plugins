//! The taps — the build stamp, what sounds (the serials of the model
//! and response the engine plays, and the loader's change count, so the
//! face repaints on a load), and two meters: the drive into the model
//! and the output, peak per block with a meter's fall.

use stave::prelude::*;

/// A meter drops to 1/e in this long.
const FALL_SECONDS: f32 = 0.15;

#[derive(Taps)]
pub struct ReplicaTaps {
    pub build: Tap,
    /// Counts the loader's status changes (loads, failures).
    pub status: Tap,
    /// The serial of the sounding model (0: none).
    pub model: Tap,
    /// The serial of the sounding response (0: none).
    pub ir: Tap,
    /// Peak of the signal into the model, after INPUT (linear).
    pub drive: Tap,
    /// Peak of the output (linear).
    pub out: Tap,
}

pub(super) struct Meters {
    taps: ReplicaTaps,
    peaks: [f32; 2],
    shown: [f32; 2],
    sample_rate: f32,
}

impl Meters {
    pub(super) fn new(telemetry: &Telemetry) -> Self {
        let taps = ReplicaTaps::new(telemetry);
        taps.build.set(env!("STAVE_BUILD_STAMP").parse::<f64>().unwrap_or(0.0));
        Self { taps, peaks: [0.0; 2], shown: [0.0; 2], sample_rate: 48_000.0 }
    }

    pub(super) fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.peaks = [0.0; 2];
        self.shown = [0.0; 2];
    }

    #[inline]
    pub(super) fn drive(&mut self, v: f32) {
        self.peaks[0] = self.peaks[0].max(v.abs());
    }

    #[inline]
    pub(super) fn out(&mut self, v: f32) {
        self.peaks[1] = self.peaks[1].max(v.abs());
    }

    pub(super) fn publish(&mut self, frames: usize, model: Option<u64>, ir: Option<u64>) {
        let fall = (-(frames as f32) / (FALL_SECONDS * self.sample_rate)).exp();
        for (s, p) in self.shown.iter_mut().zip(&mut self.peaks) {
            *s = (*s * fall).max(*p);
            if *s < 1e-7 {
                *s = 0.0;
            }
            *p = 0.0;
        }
        self.taps.drive.set(f64::from(self.shown[0]));
        self.taps.out.set(f64::from(self.shown[1]));
        self.taps.model.set(model.map_or(0.0, |s| s as f64));
        self.taps.ir.set(ir.map_or(0.0, |s| s as f64));
    }
}
