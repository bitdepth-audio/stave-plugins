//! The taps — the note (Hz, 0 before any), whether it is heard now, how
//! sure the tracker is, the sub's level — and `Sonar`, the scope: the
//! input and the sub, decimated to [`SCOPE_RATE`] so the 1024-frame
//! capture holds ~85 ms (several cycles of a low note), shipped as one
//! ordered window at most [`FRAME_HZ`] times a second (a screen's rate,
//! whatever the block size).

use stave::prelude::*;
use stave::telemetry::CAPTURE_LEN;

/// The scope's sample rate.
pub const SCOPE_RATE: f32 = 12_000.0;
/// How often the capture is shipped.
const FRAME_HZ: f32 = 60.0;

#[derive(Taps)]
pub struct UndertowTaps {
    /// The tuning, Hz.
    pub note_hz: Tap,
    /// 1 while a note is heard.
    pub voiced: Tap,
    /// How periodic the note is (0..1).
    pub confidence: Tap,
    /// The sub's block peak.
    pub sub_peak: Tap,
}

pub(super) struct Sonar {
    telemetry: Arc<Telemetry>,
    taps: UndertowTaps,
    ring: [[f32; CAPTURE_LEN]; 2],
    out: [[f32; CAPTURE_LEN]; 2],
    head: usize,
    every: usize,
    count: usize,
    peak: f32,
    /// Host samples between shipments, and since the last.
    frame: usize,
    since: usize,
}

impl Sonar {
    pub(super) fn new(telemetry: &Telemetry) -> Self {
        telemetry.claim_capture();
        Self {
            telemetry: telemetry.shared(),
            taps: UndertowTaps::new(telemetry),
            ring: [[0.0; CAPTURE_LEN]; 2],
            out: [[0.0; CAPTURE_LEN]; 2],
            head: 0,
            every: 4,
            count: 0,
            peak: 0.0,
            frame: 800,
            since: 0,
        }
    }

    pub(super) fn prepare(&mut self, sample_rate: f32) {
        self.every = ((sample_rate / SCOPE_RATE).round() as usize).max(1);
        self.ring = [[0.0; CAPTURE_LEN]; 2];
        self.head = 0;
        self.count = 0;
        self.peak = 0.0;
        self.frame = (sample_rate / FRAME_HZ) as usize;
        self.since = 0;
    }

    /// One frame: the input and the sub.
    #[inline]
    pub(super) fn write(&mut self, input: f32, sub: f32) {
        self.peak = self.peak.max(sub.abs());
        self.since += 1;
        self.count += 1;
        if self.count >= self.every {
            self.count = 0;
            self.head = (self.head + 1) % CAPTURE_LEN;
            self.ring[0][self.head] = input;
            self.ring[1][self.head] = sub;
        }
    }

    pub(super) fn publish(&mut self, note: f32, voiced: bool, confidence: f32) {
        self.taps.note_hz.set(f64::from(note));
        self.taps.voiced.set(f64::from(u8::from(voiced)));
        self.taps.confidence.set(f64::from(confidence));
        if self.since < self.frame {
            return;
        }
        self.since = 0;
        self.taps.sub_peak.set(f64::from(self.peak));
        self.peak = 0.0;
        for ch in 0..2 {
            let (old, new) = self.ring[ch].split_at(self.head + 1);
            self.out[ch][..new.len()].copy_from_slice(new);
            self.out[ch][new.len()..].copy_from_slice(old);
        }
        self.telemetry.write_capture(&[&self.out[0], &self.out[1]], self.telemetry.block());
    }
}
