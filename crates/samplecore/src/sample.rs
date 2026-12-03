//! Decoded audio: one recording, mono or stereo, as f32 frames at the
//! recording's rate (interleaved when stereo).

use crate::interp;

/// One recording.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub rate: f32,
    /// 1 or 2.
    pub channels: u8,
    /// `len() * channels` values, interleaved.
    pub frames: Box<[f32]>,
}

impl Sample {
    /// A mono recording.
    pub fn mono(rate: f32, frames: Vec<f32>) -> Self {
        Self { rate, channels: 1, frames: frames.into_boxed_slice() }
    }

    /// A stereo recording from interleaved L R frames.
    ///
    /// # Panics
    /// If `interleaved` holds an odd number of values.
    pub fn stereo(rate: f32, interleaved: Vec<f32>) -> Self {
        assert!(interleaved.len() & 1 == 0, "stereo frames come in pairs");
        Self { rate, channels: 2, frames: interleaved.into_boxed_slice() }
    }

    /// Frames (not values).
    pub fn len(&self) -> usize {
        self.frames.len() / usize::from(self.channels.max(1))
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// Seconds.
    pub fn seconds(&self) -> f32 {
        self.len() as f32 / self.rate
    }

    /// Channel `c` of frame `j`; silence outside the recording.
    #[inline]
    pub fn frame(&self, j: isize, c: usize) -> f32 {
        let ch = usize::from(self.channels);
        if j < 0 || j as usize >= self.len() {
            0.0
        } else {
            self.frames[j as usize * ch + c]
        }
    }

    /// Channel `c` at fractional frame `pos`, interpolated
    /// ([`interp`]); silence outside the recording.
    #[inline]
    pub fn at(&self, pos: f64, c: usize) -> f32 {
        let i = pos.floor();
        let t = (pos - i) as f32;
        let i = i as isize;
        interp::cubic(self.frame(i - 1, c), self.frame(i, c), self.frame(i + 1, c), self.frame(i + 2, c), t)
    }

    /// As [`at`](Self::at), with frames at or past `end` read from
    /// `len` earlier: the interpolator sees a loop's continuation, not
    /// what follows it in the file.
    #[inline]
    pub fn at_wrapped(&self, pos: f64, c: usize, end: isize, len: isize) -> f32 {
        let i = pos.floor();
        let t = (pos - i) as f32;
        let i = i as isize;
        let f = |j: isize| self.frame(if j >= end { j - len } else { j }, c);
        interp::cubic(f(i - 1), f(i), f(i + 1), f(i + 2), t)
    }
}
