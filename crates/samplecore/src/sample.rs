//! Decoded audio: one recording, mono or stereo, as f32 frames at the
//! recording's rate (interleaved when stereo). A resident sample holds
//! every frame; a streamed one ([`Sample::file`]) holds its head and the
//! spans its loops need, and the rest streams (streaming.rs).

use std::io::{Read, Seek, SeekFrom};

use crate::interp;
use crate::streaming::SampleFile;
use crate::wav;

/// Frames of a streamed sample held in memory: `start..start + len`.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub start: usize,
    /// Interleaved.
    pub frames: Box<[f32]>,
}

/// One recording.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    pub rate: f32,
    /// 1 or 2.
    pub channels: u8,
    /// The resident head: frames `0..frames.len() / channels`,
    /// interleaved (every frame, when the sample is resident).
    pub frames: Box<[f32]>,
    /// Frames in the recording.
    total: usize,
    /// Further resident frames (loop spans), sorted, not overlapping.
    spans: Vec<Span>,
    /// Where the frames past the resident ones stream from.
    pub file: Option<SampleFile>,
}

impl Sample {
    /// A mono recording.
    pub fn mono(rate: f32, frames: Vec<f32>) -> Self {
        let total = frames.len();
        Self { rate, channels: 1, frames: frames.into_boxed_slice(), total, spans: Vec::new(), file: None }
    }

    /// A stereo recording from interleaved L R frames.
    ///
    /// # Panics
    /// If `interleaved` holds an odd number of values.
    pub fn stereo(rate: f32, interleaved: Vec<f32>) -> Self {
        assert!(interleaved.len() & 1 == 0, "stereo frames come in pairs");
        let total = interleaved.len() / 2;
        Self { rate, channels: 2, frames: interleaved.into_boxed_slice(), total, spans: Vec::new(), file: None }
    }

    /// A streamed recording: `head` (interleaved) resident, the rest of
    /// `file`'s frames streamed.
    pub fn streamed(file: SampleFile, head: Vec<f32>) -> Self {
        let channels = file.info.channels as u8;
        Self {
            rate: file.info.rate as f32,
            channels,
            total: file.info.frames as usize,
            frames: head.into_boxed_slice(),
            spans: Vec::new(),
            file: Some(file),
        }
    }

    /// Frames (not values).
    pub fn len(&self) -> usize {
        self.total
    }

    pub fn is_empty(&self) -> bool {
        self.total == 0
    }

    /// Seconds.
    pub fn seconds(&self) -> f32 {
        self.total as f32 / self.rate
    }

    /// Frames of the head (all of them when resident).
    pub fn resident_frames(&self) -> usize {
        self.frames.len() / usize::from(self.channels.max(1))
    }

    /// Whether every frame is in memory.
    pub fn is_resident(&self) -> bool {
        self.resident_frames() >= self.total
    }

    /// The first frame at or after `j` that is not in memory, scanning
    /// through the resident spans that run on from it.
    pub fn resident_until(&self, j: usize) -> usize {
        let ch = usize::from(self.channels.max(1));
        let mut at = j;
        if at < self.resident_frames() {
            at = self.resident_frames();
        }
        for s in &self.spans {
            let end = s.start + s.frames.len() / ch;
            if s.start <= at && at < end {
                at = end;
            }
        }
        at.min(self.total)
    }

    /// Bytes of audio held in memory.
    pub fn resident_bytes(&self) -> usize {
        4 * (self.frames.len() + self.spans.iter().map(|s| s.frames.len()).sum::<usize>())
    }

    /// Channel `c` of frame `j` when it is in memory (silence outside the
    /// recording); `None` when it streams.
    #[inline]
    pub fn resident(&self, j: isize, c: usize) -> Option<f32> {
        if j < 0 || j as usize >= self.total {
            return Some(0.0);
        }
        let (j, ch) = (j as usize, usize::from(self.channels));
        if let Some(v) = self.frames.get(j * ch + c) {
            return Some(*v);
        }
        for s in &self.spans {
            if j >= s.start {
                if let Some(v) = s.frames.get((j - s.start) * ch + c) {
                    return Some(*v);
                }
            }
        }
        None
    }

    /// Frames `first..first + n` held in one piece in memory: the buffer
    /// and the frame it starts at.
    #[inline]
    pub fn contiguous(&self, first: isize, n: usize) -> Option<(isize, &[f32])> {
        if first < 0 {
            return None;
        }
        let (first, ch) = (first as usize, usize::from(self.channels));
        if (first + n) * ch <= self.frames.len() {
            return Some((0, &self.frames));
        }
        self.spans
            .iter()
            .find(|s| s.start <= first && (first + n - s.start) * ch <= s.frames.len())
            .map(|s| (s.start as isize, &*s.frames))
    }

    /// Channel `c` of frame `j` of a resident sample; silence outside it.
    #[inline]
    pub fn frame(&self, j: isize, c: usize) -> f32 {
        let ch = usize::from(self.channels);
        if j < 0 || j as usize >= self.total {
            0.0
        } else {
            self.frames.get(j as usize * ch + c).copied().unwrap_or(0.0)
        }
    }

    /// Channel `c` at fractional frame `pos` of a resident sample, read at
    /// `step` frames per output frame ([`interp`]); silence outside the
    /// recording.
    #[inline]
    pub fn at(&self, pos: f64, c: usize, step: f64) -> f32 {
        interp::read_strided(&self.frames, usize::from(self.channels), c, pos, step)
            .unwrap_or_else(|| interp::read(|j| self.frame(j, c), pos, step))
    }

    /// Read frames `start..end` of a streamed sample into memory (a loop's
    /// span), merging with what is already there. Off the audio thread.
    pub fn make_resident(&mut self, start: usize, end: usize) -> Result<(), String> {
        let end = end.min(self.total);
        let head = self.resident_frames();
        let start = start.max(head);
        if start >= end {
            return Ok(());
        }
        let Some(file) = self.file.as_ref() else { return Ok(()) };
        // Merge with every span it touches.
        let (mut lo, mut hi) = (start, end);
        for s in &self.spans {
            let s_end = s.start + s.frames.len() / usize::from(self.channels);
            if s.start <= hi && lo <= s_end {
                lo = lo.min(s.start);
                hi = hi.max(s_end);
            }
        }
        let frames = read_frames(file, lo as u64, (hi - lo) as u64)?;
        let ch = usize::from(self.channels);
        self.spans.retain(|s| {
            let s_end = s.start + s.frames.len() / ch;
            !(s.start <= hi && lo <= s_end)
        });
        self.spans.push(Span { start: lo, frames: frames.into_boxed_slice() });
        self.spans.sort_by_key(|s| s.start);
        Ok(())
    }
}

/// `count` frames of `file` from frame `from`, as interleaved f32.
pub fn read_frames(file: &SampleFile, from: u64, count: u64) -> Result<Vec<f32>, String> {
    let info = &file.info;
    let frame_bytes = u64::from(info.channels) * u64::from(info.width);
    let mut f = std::fs::File::open(&file.path).map_err(|e| format!("{}: {e}", file.path.display()))?;
    f.seek(SeekFrom::Start(info.data_offset + from * frame_bytes)).map_err(|e| e.to_string())?;
    let mut bytes = vec![0u8; (count * frame_bytes) as usize];
    f.read_exact(&mut bytes).map_err(|e| format!("{}: {e}", file.path.display()))?;
    let mut out = vec![0.0f32; (count * u64::from(info.channels)) as usize];
    wav::convert(info, &bytes, &mut out);
    Ok(out)
}
