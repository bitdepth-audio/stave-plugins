//! `Capture` — the input side: every sample goes into a ring (the
//! source the playback reads grains from), is measured (`Analyzer`),
//! and is cut into WINDOWS of hop-long segments. When a window closes,
//! its record (where it starts, how long, its hop, where its grains'
//! keys live) is published for the playback.
//!
//! Source time is the sample count since the last reset; the ring holds
//! the newest `capacity` samples of it, enough for every read the
//! playback can make (two of the longest windows plus margins).

use super::keys::{Analyzer, GrainKeys};

/// A closed window: everything the playback needs to play it sorted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Window {
    /// Serial number (0 = the first since reset).
    pub id: u64,
    /// Source time of its first sample.
    pub start: i64,
    pub len: u32,
    pub hop: u32,
    /// Hop-long segments; the sortable grains are segments k, k+1 for
    /// k in 0..segments-1. Samples past `segments · hop` pass untouched.
    pub segments: u32,
    /// Absolute index of its first grain in the key ring.
    pub first_grain: u64,
}

impl Window {
    /// Sortable grains (two segments each).
    pub fn grains(&self) -> usize {
        self.segments.saturating_sub(1) as usize
    }
}

/// How the next window is cut (decided per block from the params and
/// the transport).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub len: u32,
    pub hop: u32,
    /// Bumps when the time model changes (mode switch): the open window
    /// closes at once and the next opens under the new model.
    pub epoch: u32,
}

/// Windows kept for the playback to find (LIVE holds ≤ 25 in flight).
pub const WINDOWS: usize = 64;

struct Open {
    start: i64,
    len: u32,
    hop: u32,
    segments: u32,
    seg: u32,
    seg_pos: u32,
    first_grain: u64,
    epoch: u32,
}

pub struct Capture {
    ring: [Vec<f32>; 2],
    mask: usize,
    /// Source time of the next sample.
    pos: i64,
    analyzer: Analyzer,
    open: Option<Open>,
    windows: [Window; WINDOWS],
    next_id: u64,
    keys: Vec<GrainKeys>,
    next_grain: u64,
}

impl Capture {
    pub fn new() -> Self {
        Self {
            ring: [Vec::new(), Vec::new()],
            mask: 0,
            pos: 0,
            analyzer: Analyzer::new(),
            open: None,
            windows: [Window::default(); WINDOWS],
            next_id: 0,
            keys: Vec::new(),
            next_grain: 0,
        }
    }

    /// Size for `ring_samples` of history and `grain_slots` grain keys.
    pub fn prepare(&mut self, sample_rate: f32, ring_samples: usize, grain_slots: usize) {
        let cap = ring_samples.next_power_of_two();
        self.ring = [vec![0.0; cap], vec![0.0; cap]];
        self.mask = cap - 1;
        self.keys = vec![GrainKeys::default(); grain_slots];
        self.analyzer.prepare(sample_rate);
        self.reset();
    }

    pub fn reset(&mut self) {
        for r in &mut self.ring {
            r.fill(0.0);
        }
        self.pos = 0;
        self.analyzer.reset();
        self.open = None;
        self.windows = [Window::default(); WINDOWS];
        self.next_id = 0;
        self.next_grain = 0;
    }

    /// Source time of the next sample (= samples captured since reset).
    #[inline]
    pub fn pos(&self) -> i64 {
        self.pos
    }

    /// Source sample `t` of channel `ch` (zero before the first sample).
    #[inline]
    pub fn at(&self, ch: usize, t: i64) -> f32 {
        self.ring[ch][(t as usize) & self.mask]
    }

    /// The open window's start and length, if any.
    pub fn open_span(&self) -> Option<(i64, u32)> {
        self.open.as_ref().map(|o| (o.start, o.len))
    }

    /// The newest closed window.
    pub fn latest(&self) -> Option<Window> {
        (self.next_id > 0).then(|| self.windows[((self.next_id - 1) as usize) % WINDOWS])
    }

    /// Window `id`, if still held.
    pub fn window(&self, id: u64) -> Option<Window> {
        if id >= self.next_id || self.next_id - id > WINDOWS as u64 {
            return None;
        }
        Some(self.windows[(id as usize) % WINDOWS])
    }

    /// The keys of grain `abs`.
    #[inline]
    pub fn grain(&self, abs: u64) -> GrainKeys {
        self.keys[(abs as usize) % self.keys.len()]
    }

    /// Close the open window now (a transport jump, a model change): it
    /// is published with the segments it completed.
    pub fn close_now(&mut self) {
        if let Some(mut o) = self.open.take() {
            let len = (self.pos - o.start) as u32;
            o.segments = o.seg;
            if len > 0 {
                self.publish(&o, len);
            }
        }
    }

    /// One frame in. `cut` shapes the window that opens if none is open;
    /// a pending `lead` shortens that window (a lead-in to the host's
    /// grid) and is used up.
    #[inline]
    pub fn push(&mut self, l: f32, r: f32, cut: Cut, lead: &mut Option<u32>) {
        if self.open.as_ref().is_some_and(|o| o.epoch != cut.epoch) {
            self.close_now();
        }
        if self.open.is_none() {
            let len = lead.take().unwrap_or(cut.len).max(1);
            // A window always holds at least three grains (four hops):
            // a grain longer than that shortens to fit.
            let hop = cut.hop.min(len / 4).max(1);
            self.analyzer.start_window();
            self.open = Some(Open {
                start: self.pos,
                len,
                hop,
                segments: len / hop,
                seg: 0,
                seg_pos: 0,
                first_grain: self.next_grain,
                epoch: cut.epoch,
            });
        }
        let i = (self.pos as usize) & self.mask;
        self.ring[0][i] = l;
        self.ring[1][i] = r;
        self.pos += 1;

        let o = self.open.as_mut().expect("a window is open");
        if o.seg < o.segments {
            self.analyzer.push(0.5 * (l + r));
            o.seg_pos += 1;
            if o.seg_pos == o.hop {
                let k = self.analyzer.close_segment();
                if o.seg >= 1 {
                    let slots = self.keys.len();
                    self.keys[(self.next_grain as usize) % slots] = k;
                    self.next_grain += 1;
                }
                o.seg += 1;
                o.seg_pos = 0;
            }
        }
        if self.pos - o.start == i64::from(o.len) {
            let o = self.open.take().expect("open");
            self.publish(&o, o.len);
        }
    }

    fn publish(&mut self, o: &Open, len: u32) {
        // Grains of a window closed early stop at its last whole segment.
        let segments = o.segments.min(o.seg);
        self.windows[(self.next_id as usize) % WINDOWS] = Window {
            id: self.next_id,
            start: o.start,
            len,
            hop: o.hop,
            segments,
            first_grain: o.first_grain,
        };
        self.next_id += 1;
        // Every window's grains are contiguous in the key ring: the
        // next window starts after this one's.
        self.next_grain = o.first_grain + u64::from(segments.saturating_sub(1));
    }
}
