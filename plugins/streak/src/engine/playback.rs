//! `Playback` — the output side: a cursor through a closed window,
//! rendering it sorted by overlap-add of its grains.
//!
//! **Joins.** Grains are two hops long under a Hann window and overlap
//! by half, so every output sample is the rising half of one slot's
//! grain plus the falling half of the slot before: `sin² + cos² = 1`,
//! and a grain moved next to any other crossfades into it over a whole
//! hop — a reordering never clicks. Where both slots hold their own
//! grain the sample is the source sample itself, bit for bit. Window
//! edges are half-grains that never move, so consecutive windows join
//! as the source did.
//!
//! **Where the cursor goes.** Both models run a constant `delay`
//! behind the input (the reported latency). SYNC plays the newest window
//! closed by then, from its close (one window late on top: a beat
//! repeat); LIVE plays the window holding the sample `delay` behind. Past a
//! window's end a cursor keeps reading the source in order (the same
//! audio, so the next window enters seamlessly). Anything else — a
//! transport jump, a mode switch, FREEZE looping or letting go — is a
//! JUMP: the old cursor keeps playing on and fades out under the new
//! one over a few milliseconds.
//!
//! **FREEZE** copies the window that just finished (with margins for
//! glue and the fade) into its own buffer and loops it, re-sorting it
//! every pass; the capture keeps running, so letting go returns to the
//! live stream.

use super::arrange::{Arrangement, Rules};
use super::capture::{Capture, Window};
use super::keys::GrainKeys;

/// How grains meet. Streak always plays `Hann`; `Butt` (rectangular
/// splices, no overlap) exists so the click test can show what the
/// windows prevent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joins {
    Hann,
    Butt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Ring,
    Frozen,
}

#[derive(Clone, Copy, Debug)]
struct Cursor {
    win: Window,
    src: Source,
    /// Read origin: the window's source time (Ring), or its index in the
    /// freeze buffer (Frozen).
    base: i64,
    slot: usize,
    /// Samples into the window; past `len` reads on in order.
    offset: i64,
}

impl Cursor {
    fn continues(&self, next: &Cursor) -> bool {
        self.src == Source::Ring && next.src == Source::Ring && self.base + self.offset == next.base + next.offset
    }
}

/// The time model, as the playback sees it. Both run this many
/// samples behind the input (the plugin's one, constant latency).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Follow {
    /// SYNC: the newest window closed by then, from its close — a beat
    /// repeat, delayed by the latency.
    Latest(i64),
    /// LIVE: the window holding the sample this far behind the input.
    Delay(i64),
}

impl Follow {
    fn delay(self) -> i64 {
        match self {
            Follow::Latest(d) | Follow::Delay(d) => d,
        }
    }
}

pub struct Playback {
    slots: [Arrangement; 3],
    cur: Option<Cursor>,
    fade: Option<(Option<Cursor>, u32)>,
    fade_len: u32,
    frozen: [Vec<f32>; 2],
    frozen_keys: Vec<GrainKeys>,
    /// Samples of margin before and after a frozen window.
    margin: i64,
    is_frozen: bool,
    passes: u64,
    joins: Joins,
    /// A new arrangement started playing since the last `take_fresh`.
    fresh: bool,
}

impl Playback {
    pub fn new() -> Self {
        Self {
            slots: [Arrangement::new(), Arrangement::new(), Arrangement::new()],
            cur: None,
            fade: None,
            fade_len: 1,
            frozen: [Vec::new(), Vec::new()],
            frozen_keys: Vec::new(),
            margin: 0,
            is_frozen: false,
            passes: 0,
            joins: Joins::Hann,
            fresh: false,
        }
    }

    /// Room for windows of up to `max_window` samples and `max_grains`
    /// grains, `margin` samples either side of a frozen window, and a
    /// jump fade of `fade_len` samples.
    pub fn prepare(&mut self, max_window: usize, max_grains: usize, margin: usize, fade_len: u32) {
        for s in &mut self.slots {
            s.prepare(max_grains);
        }
        let frozen = max_window + 2 * margin;
        self.frozen = [vec![0.0; frozen], vec![0.0; frozen]];
        self.frozen_keys = vec![GrainKeys::default(); max_grains];
        self.margin = margin as i64;
        self.fade_len = fade_len.max(1);
        self.reset();
    }

    pub fn reset(&mut self) {
        self.cur = None;
        self.fade = None;
        self.is_frozen = false;
        self.passes = 0;
        self.fresh = false;
        for f in &mut self.frozen {
            f.fill(0.0);
        }
    }

    pub fn set_joins(&mut self, joins: Joins) {
        self.joins = joins;
    }

    pub fn frozen(&self) -> bool {
        self.is_frozen
    }

    /// The arrangement playing now and the window it belongs to.
    pub fn playing(&self) -> Option<(&Arrangement, Window, i64)> {
        self.cur.map(|c| (&self.slots[c.slot], c.win, c.offset))
    }

    /// True once after each new arrangement starts playing.
    pub fn take_fresh(&mut self) -> bool {
        core::mem::take(&mut self.fresh)
    }

    /// One output frame: advance, follow the time model, render.
    /// `lanes` is 1 (mono) or 2.
    pub fn tick(&mut self, cap: &Capture, follow: Follow, freeze: bool, rules: &Rules, lanes: usize) -> [f32; 2] {
        if let Some(c) = &mut self.cur {
            c.offset += 1;
        }
        if let Some((Some(c), _)) = &mut self.fade {
            c.offset += 1;
        }
        self.steer(cap, follow, freeze, rules);

        // With no window to play yet, the stream is the source itself
        // at the model's delay (SYNC hears the first window as it is
        // captured, as a beat repeat does).
        let now = cap.pos() - 1;
        let idle = |ch: usize| cap.at(ch, now - follow.delay());
        let mut out = [0.0f32; 2];
        for (ch, o) in out.iter_mut().enumerate().take(lanes) {
            let now = self.cur.map_or_else(|| idle(ch), |c| self.render(cap, &c, ch));
            *o = match self.fade {
                Some((old, left)) => {
                    let then = old.map_or_else(|| idle(ch), |c| self.render(cap, &c, ch));
                    // Raised cosine: the old cursor out, the new one in.
                    let g = 0.5 - 0.5 * (core::f32::consts::PI * (self.fade_len - left) as f32 / self.fade_len as f32).cos();
                    now * g + then * (1.0 - g)
                }
                None => now,
            };
        }
        if let Some((_, left)) = &mut self.fade {
            *left -= 1;
            if *left == 0 {
                self.fade = None;
            }
        }
        out
    }

    fn steer(&mut self, cap: &Capture, follow: Follow, freeze: bool, rules: &Rules) {
        let ended = self.cur.is_some_and(|c| c.offset == i64::from(c.win.len));
        if self.is_frozen {
            if !ended {
                return;
            }
            if freeze {
                self.passes += 1;
                let next = self.frozen_entry(rules);
                self.jump(Some(next));
                return;
            }
            self.is_frozen = false;
        } else if freeze && ended {
            if let Some(c) = self.cur.filter(|c| c.src == Source::Ring && self.can_freeze(&c.win)) {
                self.engage(cap, &c);
                self.passes = 0;
                let next = self.frozen_entry(rules);
                self.jump(Some(next));
                return;
            }
        }
        let now = cap.pos() - 1;
        let idle_at = now - follow.delay();
        let target = match follow {
            Follow::Latest(_) => {
                // The playback's clock runs `delay` behind: the newest
                // window closed by then.
                let Some(w) = Self::closed_by(cap, idle_at) else { return self.go(None, idle_at) };
                if self.cur.is_some_and(|c| c.src == Source::Ring && c.win.id == w.id) {
                    return;
                }
                Some((w, idle_at - (w.start + i64::from(w.len))))
            }
            Follow::Delay(d) => {
                let u = now - d;
                if let Some(c) = self.cur.filter(|c| c.src == Source::Ring) {
                    if u >= c.win.start && u < c.win.start + i64::from(c.win.len) && c.base + c.offset == u {
                        return;
                    }
                }
                self.find(cap, u).map(|w| (w, u - w.start))
            }
        };
        match target {
            Some((w, offset)) => {
                let slot = self.free_slot();
                let a = &mut self.slots[slot];
                let n = w.grains().min(a.keys.len());
                for k in 0..n {
                    a.keys[k] = cap.grain(w.first_grain + k as u64);
                }
                a.arrange(n, rules, w.id);
                self.fresh = true;
                self.go(Some(Cursor { win: w, src: Source::Ring, base: w.start, slot, offset }), idle_at);
            }
            None => self.go(None, idle_at),
        }
    }

    /// Move to `next`: seamlessly when it continues the cursor's audio,
    /// else as a jump. (No cursor plays the source in order, see `tick`.)
    fn go(&mut self, next: Option<Cursor>, idle_at: i64) {
        match (self.cur, next) {
            (None, None) => {}
            (Some(c), Some(n)) if c.continues(&n) => self.cur = Some(n),
            (None, Some(n)) if n.src == Source::Ring && n.base + n.offset == idle_at => self.cur = Some(n),
            _ => self.jump(next),
        }
    }

    /// A jump fades: the old cursor (or silence) out, the new one in.
    fn jump(&mut self, next: Option<Cursor>) {
        self.fade = Some((self.cur, self.fade_len));
        self.cur = next;
    }

    /// The newest window whose last sample is before source time `u`.
    fn closed_by(cap: &Capture, u: i64) -> Option<Window> {
        let mut id = cap.latest()?.id;
        loop {
            let w = cap.window(id)?;
            if w.start + i64::from(w.len) <= u {
                return Some(w);
            }
            if id == 0 {
                return None;
            }
            id -= 1;
        }
    }

    /// The closed window holding source time `u`.
    fn find(&self, cap: &Capture, u: i64) -> Option<Window> {
        let latest = cap.latest()?;
        let mut id = latest.id;
        loop {
            let w = cap.window(id)?;
            if u >= w.start && u < w.start + i64::from(w.len) {
                return Some(w);
            }
            if u >= w.start || id == 0 {
                return None;
            }
            id -= 1;
        }
    }

    /// A slot neither the cursor nor a fading cursor is reading.
    fn free_slot(&self) -> usize {
        let busy = |s: usize| {
            self.cur.is_some_and(|c| c.slot == s) || matches!(self.fade, Some((Some(c), _)) if c.slot == s)
        };
        (0..3).find(|&s| !busy(s)).expect("three slots, at most two in use")
    }

    /// A window fits the freeze buffer with its margins captured.
    fn can_freeze(&self, w: &Window) -> bool {
        i64::from(w.len) >= self.margin && (w.len as usize) + 2 * (self.margin as usize) <= self.frozen[0].len()
    }

    /// Copy window `c` (and its margins) into the freeze buffer.
    fn engage(&mut self, cap: &Capture, c: &Cursor) {
        let from = c.win.start - self.margin;
        let n = c.win.len as usize + 2 * self.margin as usize;
        for ch in 0..2 {
            for (i, x) in self.frozen[ch][..n].iter_mut().enumerate() {
                *x = cap.at(ch, from + i as i64);
            }
        }
        let g = c.win.grains().min(self.frozen_keys.len());
        self.frozen_keys[..g].copy_from_slice(&self.slots[c.slot].keys[..g]);
        self.is_frozen = true;
        self.cur = Some(Cursor { src: Source::Frozen, base: self.margin, ..*c });
    }

    /// The frozen window from its top, freshly arranged.
    fn frozen_entry(&mut self, rules: &Rules) -> Cursor {
        let c = self.cur.expect("frozen cursor");
        let slot = self.free_slot();
        let g = c.win.grains().min(self.frozen_keys.len());
        let a = &mut self.slots[slot];
        a.keys[..g].copy_from_slice(&self.frozen_keys[..g]);
        a.arrange(g, rules, c.win.id ^ (self.passes << 40));
        self.fresh = true;
        Cursor { slot, offset: 0, ..c }
    }

    #[inline]
    fn read(&self, cap: &Capture, src: Source, ch: usize, at: i64) -> f32 {
        match src {
            Source::Ring => cap.at(ch, at),
            Source::Frozen => self.frozen[ch][at as usize],
        }
    }

    /// A grain's sample: grain `p` at local position `q` (0..2·hop),
    /// resampled about its centre by `rate`.
    #[inline]
    fn grain(&self, cap: &Capture, c: &Cursor, ch: usize, p: i64, q: i64, rate: f32) -> f32 {
        let hop = i64::from(c.win.hop);
        let at = c.base + p * hop;
        if rate == 1.0 {
            return self.read(cap, c.src, ch, at + q);
        }
        let pos = hop as f32 + (q - hop) as f32 * rate;
        let i = pos.floor();
        let t = pos - i;
        let i = at + i as i64;
        let (y0, y1, y2, y3) = (
            self.read(cap, c.src, ch, i - 1),
            self.read(cap, c.src, ch, i),
            self.read(cap, c.src, ch, i + 1),
            self.read(cap, c.src, ch, i + 2),
        );
        // Catmull–Rom.
        let a = -0.5 * y0 + 1.5 * y1 - 1.5 * y2 + 0.5 * y3;
        let b = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let d = -0.5 * y0 + 0.5 * y2;
        ((a * t + b) * t + d) * t + y1
    }

    fn render(&self, cap: &Capture, c: &Cursor, ch: usize) -> f32 {
        let o = c.offset;
        let w = &c.win;
        let hop = i64::from(w.hop);
        let segments = i64::from(w.segments);
        let grains = w.grains() as i64;
        if o < 0 || o >= i64::from(w.len) || grains == 0 || o >= segments * hop {
            return self.read(cap, c.src, ch, c.base + o);
        }
        let (j, i) = (o / hop, o % hop);
        let a = &self.slots[c.slot];
        // Slot j's grain rises here; slot j−1's falls. The window's
        // first and last half-grains are their own (never moved).
        let (pa, ra) = if j < grains { (i64::from(a.perm[ch][j as usize]), a.rate[ch][j as usize]) } else { (j, 1.0) };
        let (pb, rb) =
            if j >= 1 { (i64::from(a.perm[ch][(j - 1) as usize]), a.rate[ch][(j - 1) as usize]) } else { (j - 1, 1.0) };
        if pa == j && pb == j - 1 && ra == 1.0 && rb == 1.0 {
            return self.read(cap, c.src, ch, c.base + o);
        }
        match self.joins {
            Joins::Hann => {
                let rise = 0.5 - 0.5 * (core::f32::consts::PI * (i as f32 + 0.5) / hop as f32).cos();
                let xa = self.grain(cap, c, ch, pa, i, ra);
                let xb = self.grain(cap, c, ch, pb, i + hop, rb);
                xa * rise + xb * (1.0 - rise)
            }
            Joins::Butt => self.grain(cap, c, ch, pa, i, ra),
        }
    }
}
