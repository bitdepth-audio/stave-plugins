//! `Stutter` — the chopper: a gate that swells and closes RATE times a
//! second, STUTTER deep. EDGE squares the swell off: round as a tremolo
//! at 0, a hard chop at 1, its edges still a tanh, never a step (a step
//! is a click). The gate restarts on a note struck from silence, so the
//! chop lands on the playing.

use core::f32::consts::TAU;

/// EDGE's span of the tanh's slope.
const SOFT: f32 = 1.0;
const HARD: f32 = 9.0;

/// The gate's open share (0..1) at `phase` (0..1, open at 0) with EDGE
/// `edge` (0..1); what the face draws.
pub fn shape(phase: f32, edge: f32) -> f32 {
    let e = SOFT + (HARD - SOFT) * edge.clamp(0.0, 1.0);
    0.5 + 0.5 * (e * (TAU * phase).cos()).tanh() / e.tanh()
}

pub struct Stutter {
    sample_rate: f32,
    phase: f32,
}

impl Stutter {
    pub fn new() -> Self {
        Self { sample_rate: 48_000.0, phase: 0.0 }
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.restart();
    }

    /// Back to the top of the cycle (open).
    pub fn restart(&mut self) {
        self.phase = 0.0;
    }

    /// The gain this sample: 1 at STUTTER 0.
    #[inline]
    pub fn tick(&mut self, depth: f32, rate_hz: f32, edge: f32) -> f32 {
        let open = shape(self.phase, edge);
        self.phase += rate_hz / self.sample_rate;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        1.0 - depth * (1.0 - open)
    }
}

impl Default for Stutter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gate_opens_fully_and_closes_fully() {
        for edge in [0.0, 0.5, 1.0] {
            assert!((shape(0.0, edge) - 1.0).abs() < 1e-6);
            assert!(shape(0.5, edge).abs() < 1e-6);
        }
    }

    #[test]
    fn zero_depth_never_chops() {
        let mut s = Stutter::new();
        for _ in 0..10_000 {
            assert_eq!(s.tick(0.0, 12.0, 1.0), 1.0);
        }
    }
}
