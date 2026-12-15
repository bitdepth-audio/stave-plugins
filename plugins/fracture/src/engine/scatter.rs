//! `Scatter` — the stereo ping-pong: two delay lines (110 ms left, 170
//! ms right) whose outputs feed back across into each other, so an echo
//! hops side to side and drifts out of step with itself. SCATTER sets
//! both the echoes' level and their feedback; a gentle low-pass in the
//! loop darkens each repeat as tape would.

use core::f32::consts::TAU;

const LEFT_S: f32 = 0.11;
const RIGHT_S: f32 = 0.17;
/// Feedback and echo level at full SCATTER.
const FEEDBACK: f32 = 0.55;
const WET: f32 = 0.6;
/// The loop's low-pass corner.
const DAMP_HZ: f32 = 4_500.0;

pub struct Scatter {
    left: Vec<f32>,
    right: Vec<f32>,
    pos: usize,
    tap: [usize; 2],
    damp: [f32; 2],
    coef: f32,
}

impl Scatter {
    pub fn new() -> Self {
        Self { left: Vec::new(), right: Vec::new(), pos: 0, tap: [1, 1], damp: [0.0; 2], coef: 1.0 }
    }

    /// Size the lines for `sample_rate` (allocates: prepare only).
    pub fn prepare(&mut self, sample_rate: f32) {
        let len = (RIGHT_S * sample_rate) as usize + 2;
        self.left = vec![0.0; len];
        self.right = vec![0.0; len];
        self.tap = [((LEFT_S * sample_rate) as usize).max(1), ((RIGHT_S * sample_rate) as usize).max(1)];
        self.coef = 1.0 - (-TAU * DAMP_HZ / sample_rate).exp();
        self.reset();
    }

    pub fn reset(&mut self) {
        self.left.fill(0.0);
        self.right.fill(0.0);
        self.pos = 0;
        self.damp = [0.0; 2];
    }

    /// How long the echoes ring after the input stops (to −80 dB at full).
    pub fn tail_seconds() -> f32 {
        // Each round trip (left then right) loses FEEDBACK² of its level.
        let per_trip_db = -40.0 * FEEDBACK.log10();
        (80.0 / per_trip_db) * (LEFT_S + RIGHT_S)
    }

    #[inline]
    pub fn tick(&mut self, x: [f32; 2], amount: f32) -> [f32; 2] {
        let len = self.left.len();
        if len == 0 {
            return x;
        }
        let read = |line: &[f32], tap: usize| line[(self.pos + len - tap) % len];
        let (dl, dr) = (read(&self.left, self.tap[0]), read(&self.right, self.tap[1]));
        self.damp[0] += self.coef * (dr - self.damp[0]);
        self.damp[1] += self.coef * (dl - self.damp[1]);
        let fb = FEEDBACK * amount;
        self.left[self.pos] = x[0] + fb * self.damp[0];
        self.right[self.pos] = x[1] + fb * self.damp[1];
        self.pos = (self.pos + 1) % len;
        let wet = WET * amount;
        [x[0] + wet * dl, x[1] + wet * dr]
    }
}

impl Default for Scatter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_impulse_echoes_on_both_sides_and_dies() {
        let mut s = Scatter::new();
        s.prepare(48_000.0);
        let mut out = vec![];
        for i in 0..(48_000 * 4) {
            let x = if i == 0 { 1.0 } else { 0.0 };
            out.push(s.tick([x, 0.0], 1.0));
        }
        let left = (LEFT_S * 48_000.0) as usize;
        assert!(out[left][0].abs() > 0.1, "the first echo, left");
        assert!(out.iter().skip(1).any(|y| y[1].abs() > 0.05), "it crosses to the right");
        assert!(out[out.len() - 1000..].iter().all(|y| y[0].abs() < 1e-4 && y[1].abs() < 1e-4), "and dies");
    }
}
