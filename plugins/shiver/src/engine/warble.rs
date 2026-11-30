//! `Warble` — WARBLE's tape: each channel read back from a short delay
//! whose length follows the wave, so the pitch sags as the level dips,
//! like a tape slowing under the capstan. The swing in time is scaled by
//! the rate, so DEPTH sets the pitch swing (up to ±[`CENTS`]) at any
//! speed; at depth 0 the delay is 0 and the read is the sample just
//! written, bit for bit.

/// The widest pitch swing, at 100% depth (cents either way).
pub const CENTS: f64 = 25.0;
/// The longest delay the wave may ask for (s).
const MAX_DELAY_S: f64 = 0.04;
/// The line: 85 ms at 192 kHz.
const LEN: usize = 16_384;
const MASK: usize = LEN - 1;

pub(super) struct Warble {
    line: Box<[f32]>,
    head: usize,
    max_delay: f64,
}

impl Warble {
    pub(super) fn new() -> Self {
        Self { line: vec![0.0; 2 * LEN].into_boxed_slice(), head: 0, max_delay: 1_000.0 }
    }

    pub(super) fn prepare(&mut self, sample_rate: f64) {
        self.max_delay = (MAX_DELAY_S * sample_rate).min((LEN - 2) as f64);
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        self.line.fill(0.0);
        self.head = 0;
    }

    /// The delay's swing (samples) for 100% depth at `hz`: a sine
    /// swinging `A/2·(1 − cos)` bends the pitch by up to `A·π·hz/fs`.
    pub(super) fn swing(&self, hz: f64, sample_rate: f64) -> f64 {
        let ratio = 2f64.powf(CENTS / 1_200.0) - 1.0;
        (ratio * sample_rate / (core::f64::consts::PI * hz.max(1e-3))).min(self.max_delay)
    }

    /// Write this frame's input (both channels); the line moves on.
    #[inline]
    pub(super) fn write(&mut self, x: [f32; 2]) {
        self.head = (self.head + 1) & MASK;
        self.line[self.head] = x[0];
        self.line[LEN + self.head] = x[1];
    }

    /// Channel `c`, `delay` samples behind the newest (≥ 0).
    #[inline]
    pub(super) fn read(&self, c: usize, delay: f64) -> f32 {
        let d = delay.clamp(0.0, self.max_delay);
        let whole = d.floor();
        let frac = (d - whole) as f32;
        let i = (self.head + LEN - whole as usize) & MASK;
        let j = (i + LEN - 1) & MASK;
        let base = c * LEN;
        let (a, b) = (self.line[base + i], self.line[base + j]);
        a + (b - a) * frac
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_delay_reads_what_was_written() {
        let mut w = Warble::new();
        w.prepare(48_000.0);
        for i in 0..100 {
            let x = [i as f32 * 0.01, -(i as f32)];
            w.write(x);
            assert_eq!((w.read(0, 0.0), w.read(1, 0.0)), (x[0], x[1]));
        }
        assert_eq!(w.read(0, 10.0), 0.89);
    }
}
