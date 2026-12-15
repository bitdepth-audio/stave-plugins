//! The taps — each speaker's level and the output's correlation — and
//! `Meters`: the output's left and right picked down to [`SCOPE_RATE`]
//! for the vectorscope, shipped as one ordered window at most
//! [`FRAME_HZ`] times a second.

use stave::prelude::*;
use stave::telemetry::CAPTURE_LEN;

/// The vectorscope's sample rate.
pub const SCOPE_RATE: f32 = 24_000.0;
/// How often the capture is shipped.
const FRAME_HZ: f32 = 60.0;
/// The speakers' fall (s), and the correlation's window (s).
const RELEASE_S: f32 = 0.3;
const CORRELATION_S: f32 = 0.15;

#[derive(Taps)]
pub struct MeridianTaps {
    /// The left output's peak, falling slowly (linear).
    pub level_l: Tap,
    /// The right output's peak, falling slowly (linear).
    pub level_r: Tap,
    /// The output's correlation, −1 (out of phase) .. 1 (mono); 0 in silence.
    pub correlation: Tap,
}

pub(super) struct Meters {
    telemetry: Arc<Telemetry>,
    taps: MeridianTaps,
    ring: [[f32; CAPTURE_LEN]; 2],
    out: [[f32; CAPTURE_LEN]; 2],
    head: usize,
    every: usize,
    count: usize,
    frame: usize,
    since: usize,
    peak: [f32; 2],
    fall: f32,
    /// The correlation's running sums: LL, RR, LR.
    sums: [f32; 3],
    k: f32,
}

impl Meters {
    pub(super) fn new(telemetry: &Telemetry) -> Self {
        telemetry.claim_capture();
        Self {
            telemetry: telemetry.shared(),
            taps: MeridianTaps::new(telemetry),
            ring: [[0.0; CAPTURE_LEN]; 2],
            out: [[0.0; CAPTURE_LEN]; 2],
            head: 0,
            every: 2,
            count: 0,
            frame: 800,
            since: 0,
            peak: [0.0; 2],
            fall: 0.9999,
            sums: [0.0; 3],
            k: 0.001,
        }
    }

    pub(super) fn prepare(&mut self, sample_rate: f32) {
        self.every = ((sample_rate / SCOPE_RATE).round() as usize).max(1);
        self.frame = (sample_rate / FRAME_HZ) as usize;
        self.fall = (-1.0 / (RELEASE_S * sample_rate)).exp();
        self.k = 1.0 - (-1.0 / (CORRELATION_S * sample_rate)).exp();
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        self.ring = [[0.0; CAPTURE_LEN]; 2];
        self.head = 0;
        self.count = 0;
        self.since = 0;
        self.peak = [0.0; 2];
        self.sums = [0.0; 3];
    }

    /// One output frame.
    #[inline]
    pub(super) fn write(&mut self, l: f32, r: f32) {
        self.peak[0] = (self.peak[0] * self.fall).max(l.abs());
        self.peak[1] = (self.peak[1] * self.fall).max(r.abs());
        let k = self.k;
        self.sums[0] += (l * l - self.sums[0]) * k;
        self.sums[1] += (r * r - self.sums[1]) * k;
        self.sums[2] += (l * r - self.sums[2]) * k;
        self.since += 1;
        self.count += 1;
        if self.count >= self.every {
            self.count = 0;
            self.head = (self.head + 1) % CAPTURE_LEN;
            self.ring[0][self.head] = l;
            self.ring[1][self.head] = r;
        }
    }

    pub(super) fn publish(&mut self) {
        self.taps.level_l.set(f64::from(self.peak[0]));
        self.taps.level_r.set(f64::from(self.peak[1]));
        let power = self.sums[0] * self.sums[1];
        let corr = if power > 1e-14 { self.sums[2] / power.sqrt() } else { 0.0 };
        self.taps.correlation.set(f64::from(corr.clamp(-1.0, 1.0)));
        if self.since < self.frame {
            return;
        }
        self.since = 0;
        for ch in 0..2 {
            let (old, new) = self.ring[ch].split_at(self.head + 1);
            self.out[ch][..new.len()].copy_from_slice(new);
            self.out[ch][new.len()..].copy_from_slice(old);
        }
        self.telemetry.write_capture(&[&self.out[0], &self.out[1]], self.telemetry.block());
    }
}
