//! One string's life on the fretboard: what it holds, where it is
//! fretted, how it is gliding, and the pick the strum has scheduled.

use super::string::WaveString;

/// The most keys one string can hold at once (hammer-on stacks).
const STACK: usize = 4;

/// A pick scheduled by the strum.
#[derive(Copy, Clone, Debug)]
pub(super) struct Pending {
    pub(super) countdown: u32,
    pub(super) velocity: f32,
}

/// One string's life on the fretboard.
pub(super) struct Voice {
    pub(super) string: WaveString,
    /// Ticking at all (a silent string costs nothing).
    pub(super) active: bool,
    /// Keys held on this string, oldest first (a hammer-on stacks).
    pub(super) stack: [i16; STACK],
    pub(super) depth: usize,
    pub(super) fret: i16,
    pub(super) started: u64,
    /// The note's frequency at its fret.
    pub(super) hz: f64,
    /// Displacement envelope (for the hand and the face).
    pub(super) level: f32,
    /// A slide's remaining offset (semitones) and its step per sample.
    pub(super) slide_st: f32,
    pub(super) slide_step: f32,
    /// Its filters follow a moving finger (a slide, until it lands).
    pub(super) sliding: bool,
    /// The attack's pitch glide (cents), decaying.
    pub(super) attack_cents: f32,
    /// Let go (the fretting hand damps it).
    pub(super) released: bool,
    /// Last flux per coil (the coil's voltage is its difference).
    pub(super) last_flux: [f32; 2],
    pub(super) pending: Option<Pending>,
    /// The last pick's velocity (legato notes inherit it).
    pub(super) velocity: f32,
    /// When this string was last picked (samples), and whether that
    /// pick was an upstroke (fast picking alternates).
    pub(super) picked_at: u64,
    pub(super) up: bool,
}

impl Voice {
    pub(super) fn new(i: usize) -> Self {
        Self {
            string: WaveString::new(0x9E37_79B9 ^ (i as u32 + 1).wrapping_mul(0x85EB_CA6B)),
            active: false,
            stack: [0; STACK],
            depth: 0,
            fret: 0,
            started: 0,
            hz: 110.0,
            level: 0.0,
            slide_st: 0.0,
            slide_step: 0.0,
            sliding: false,
            attack_cents: 0.0,
            released: true,
            last_flux: [0.0; 2],
            pending: None,
            velocity: 0.0,
            picked_at: 0,
            up: false,
        }
    }

    pub(super) fn held(&self) -> Option<i16> {
        (self.depth > 0).then(|| self.stack[self.depth - 1])
    }

    pub(super) fn reset(&mut self) {
        self.string.reset();
        self.active = false;
        self.depth = 0;
        self.level = 0.0;
        self.slide_st = 0.0;
        self.slide_step = 0.0;
        self.sliding = false;
        self.attack_cents = 0.0;
        self.released = true;
        self.last_flux = [0.0; 2];
        self.pending = None;
    }

    pub(super) fn push(&mut self, key: i16) {
        if self.depth == STACK {
            self.stack.copy_within(1.., 0);
            self.depth -= 1;
        }
        self.stack[self.depth] = key;
        self.depth += 1;
    }

    /// Take `key` off the stack; true when it was the sounding (top) one.
    pub(super) fn remove(&mut self, key: i16) -> bool {
        let Some(i) = self.stack[..self.depth].iter().rposition(|k| *k == key) else { return false };
        let top = i + 1 == self.depth;
        self.stack.copy_within(i + 1..self.depth, i);
        self.depth -= 1;
        top
    }
}

