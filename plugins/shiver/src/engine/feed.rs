//! The face's feed. Taps: the wave's rate (Hz, synced or free) and the
//! output's level. The capture: the last few cycles of every moving
//! gain, picked down to [`POINTS`] a trace, oldest first, shipped as
//! one window at most [`FRAME_HZ`] times a second.
//!
//! ```text
//!   capture 0: [trace 0 ×POINTS][trace 1]…[trace 4]
//!   capture 1: [output level ×POINTS]
//! ```
//!
//! What the traces are depends on the mode: the two channels' gains
//! (AMPLITUDE, BIAS, CHOP, WARBLE, PAN), the low and high bands
//! (HARMONIC), or the five bands bottom to top (SPIRAL). A gain is
//! shown as its level, 0..1 (PAN and HARMONIC's equal-power pairs
//! peak at √2 and are shown halved in power: g/√2).

use stave::prelude::*;
use stave::telemetry::CAPTURE_LEN;

/// Points a trace.
pub const POINTS: usize = 200;
/// Traces at most.
pub const TRACES: usize = 5;
/// The window shows this many cycles, within [`WINDOW_S`].
const CYCLES: f64 = 3.0;
const WINDOW_S: [f64; 2] = [0.3, 8.0];
const FRAME_HZ: f64 = 60.0;
/// The level meter's fall (s).
const RELEASE_S: f64 = 0.3;

const _: () = assert!(TRACES * POINTS <= CAPTURE_LEN, "the traces must fit one capture channel");

#[derive(Taps)]
pub struct ShiverTaps {
    /// The wave's rate now (Hz).
    pub hz: Tap,
    /// The output's peak, falling slowly (linear).
    pub level: Tap,
}

pub(super) struct Feed {
    telemetry: Arc<Telemetry>,
    taps: ShiverTaps,
    ring: [[f32; POINTS]; TRACES + 1],
    out: [[f32; CAPTURE_LEN]; 2],
    head: usize,
    count: f64,
    since: usize,
    frame: usize,
    sample_rate: f64,
    peak: f32,
    held: f32,
    fall: f32,
    hz: f64,
}

impl Feed {
    pub(super) fn new(telemetry: &Telemetry) -> Self {
        telemetry.claim_capture();
        Self {
            telemetry: telemetry.shared(),
            taps: ShiverTaps::new(telemetry),
            ring: [[1.0; POINTS]; TRACES + 1],
            out: [[0.0; CAPTURE_LEN]; 2],
            head: 0,
            count: 0.0,
            since: 0,
            frame: 800,
            sample_rate: 48_000.0,
            peak: 0.0,
            held: 0.0,
            fall: 0.9999,
            hz: 1.0,
        }
    }

    pub(super) fn prepare(&mut self, sample_rate: f64) {
        self.sample_rate = sample_rate;
        self.frame = (sample_rate / FRAME_HZ) as usize;
        self.fall = (-1.0 / (RELEASE_S * sample_rate)).exp() as f32;
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        for (t, r) in self.ring.iter_mut().enumerate() {
            r.fill(if t < TRACES { 1.0 } else { 0.0 });
        }
        self.head = 0;
        self.count = 0.0;
        self.since = 0;
        self.peak = 0.0;
        self.held = 0.0;
    }

    /// The block's rate (Hz): it sets the window.
    pub(super) fn set_rate(&mut self, hz: f64) {
        self.hz = hz;
    }

    /// One frame: the traces' gains (only the first `n` are new), the
    /// output's level.
    #[inline]
    pub(super) fn write(&mut self, gains: &[f64; TRACES], level: f32) {
        self.peak = self.peak.max(level);
        self.held = (self.held * self.fall).max(level);
        self.since += 1;
        self.count += 1.0;
        let window = (CYCLES / self.hz.max(1e-3)).clamp(WINDOW_S[0], WINDOW_S[1]);
        if self.count >= window * self.sample_rate / POINTS as f64 {
            self.count = 0.0;
            self.head = (self.head + 1) % POINTS;
            for (t, g) in gains.iter().enumerate() {
                self.ring[t][self.head] = *g as f32;
            }
            self.ring[TRACES][self.head] = self.peak;
            self.peak = 0.0;
        }
    }

    pub(super) fn publish(&mut self) {
        self.taps.hz.set(self.hz);
        self.taps.level.set(f64::from(self.held));
        if self.since < self.frame {
            return;
        }
        self.since = 0;
        let split = self.head + 1;
        for t in 0..=TRACES {
            let (ch, at) = if t < TRACES { (0, t * POINTS) } else { (1, 0) };
            let (old, new) = self.ring[t].split_at(split);
            self.out[ch][at..at + new.len()].copy_from_slice(new);
            self.out[ch][at + new.len()..at + POINTS].copy_from_slice(old);
        }
        self.telemetry.write_capture(&[&self.out[0], &self.out[1]], self.telemetry.block());
    }
}
