//! The taps — the build stamp, and the harmonic ladder: the note's
//! level as it leaves (after ORIGINAL) and each generated harmonic's
//! (after INTENSITY), as peak meters that fall at a meter's pace.

use stave::prelude::*;

/// The ladder's fall: a level drops to 1/e in this long.
const FALL_SECONDS: f32 = 0.12;

#[derive(Taps)]
pub struct BallastTaps {
    pub build: Tap,
    /// The low band's peak, after ORIGINAL (linear).
    pub fundamental: Tap,
    pub second: Tap,
    pub third: Tap,
    pub fourth: Tap,
    pub fifth: Tap,
}

/// The ladder: [fundamental, 2nd, 3rd, 4th, 5th], peak-held per block
/// and falling between.
pub(super) struct Ladder {
    taps: BallastTaps,
    peak: [f32; 5],
    shown: [f32; 5],
    sample_rate: f32,
}

impl Ladder {
    pub(super) fn new(telemetry: &Telemetry) -> Self {
        let taps = BallastTaps::new(telemetry);
        taps.build.set(env!("STAVE_BUILD_STAMP").parse::<f64>().unwrap_or(0.0));
        Self { taps, peak: [0.0; 5], shown: [0.0; 5], sample_rate: 48_000.0 }
    }

    pub(super) fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.peak = [0.0; 5];
        self.shown = [0.0; 5];
    }

    /// One frame's levels.
    #[inline]
    pub(super) fn write(&mut self, levels: [f32; 5]) {
        for (p, v) in self.peak.iter_mut().zip(levels) {
            *p = p.max(v);
        }
    }

    pub(super) fn publish(&mut self, frames: usize) {
        let fall = (-(frames as f32) / (FALL_SECONDS * self.sample_rate)).exp();
        for (s, p) in self.shown.iter_mut().zip(&mut self.peak) {
            *s = (*s * fall).max(*p);
            if *s < 1e-7 {
                *s = 0.0;
            }
            *p = 0.0;
        }
        let taps = [&self.taps.fundamental, &self.taps.second, &self.taps.third, &self.taps.fourth, &self.taps.fifth];
        for (tap, v) in taps.into_iter().zip(self.shown) {
            tap.set(f64::from(v));
        }
    }
}
