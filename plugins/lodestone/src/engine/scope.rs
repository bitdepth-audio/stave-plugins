//! The taps — the wells' spacing now, how much of the time the ball is
//! stuck, where it sits — and `Scope`: the input and the ball, picked
//! down to [`SCOPE_RATE`] so the 1024-frame capture holds ~43 ms, shipped
//! as one ordered window at most [`FRAME_HZ`] times a second.

use stave::prelude::*;
use stave::telemetry::CAPTURE_LEN;

/// The scope's sample rate.
pub const SCOPE_RATE: f32 = 24_000.0;
/// How often the capture is shipped.
const FRAME_HZ: f32 = 60.0;

#[derive(Taps)]
pub struct LodestoneTaps {
    /// The wells' spacing (amplitude) on the left channel.
    pub spacing: Tap,
    /// The share of the last frame the ball spent stuck (0..1).
    pub stuck: Tap,
    /// The ball's position (amplitude) at the end of the block.
    pub ball: Tap,
}

pub(super) struct Scope {
    telemetry: Arc<Telemetry>,
    taps: LodestoneTaps,
    ring: [[f32; CAPTURE_LEN]; 2],
    out: [[f32; CAPTURE_LEN]; 2],
    head: usize,
    every: usize,
    count: usize,
    /// Host samples between shipments, since the last, and stuck among them.
    frame: usize,
    since: usize,
    stuck: usize,
}

impl Scope {
    pub(super) fn new(telemetry: &Telemetry) -> Self {
        telemetry.claim_capture();
        Self {
            telemetry: telemetry.shared(),
            taps: LodestoneTaps::new(telemetry),
            ring: [[0.0; CAPTURE_LEN]; 2],
            out: [[0.0; CAPTURE_LEN]; 2],
            head: 0,
            every: 2,
            count: 0,
            frame: 800,
            since: 0,
            stuck: 0,
        }
    }

    pub(super) fn prepare(&mut self, sample_rate: f32) {
        self.every = ((sample_rate / SCOPE_RATE).round() as usize).max(1);
        self.frame = (sample_rate / FRAME_HZ) as usize;
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        self.ring = [[0.0; CAPTURE_LEN]; 2];
        self.head = 0;
        self.count = 0;
        self.since = 0;
        self.stuck = 0;
    }

    /// One frame: the input, the ball, and whether the ball is stuck.
    #[inline]
    pub(super) fn write(&mut self, input: f32, ball: f32, stuck: bool) {
        self.since += 1;
        self.stuck += usize::from(stuck);
        self.count += 1;
        if self.count >= self.every {
            self.count = 0;
            self.head = (self.head + 1) % CAPTURE_LEN;
            self.ring[0][self.head] = input;
            self.ring[1][self.head] = ball;
        }
    }

    pub(super) fn publish(&mut self, spacing: f64, ball: f64) {
        self.taps.spacing.set(spacing);
        self.taps.ball.set(ball);
        if self.since < self.frame {
            return;
        }
        self.taps.stuck.set(self.stuck as f64 / self.since as f64);
        self.since = 0;
        self.stuck = 0;
        for ch in 0..2 {
            let (old, new) = self.ring[ch].split_at(self.head + 1);
            self.out[ch][..new.len()].copy_from_slice(new);
            self.out[ch][new.len()..].copy_from_slice(old);
        }
        self.telemetry.write_capture(&[&self.out[0], &self.out[1]], self.telemetry.block());
    }
}
