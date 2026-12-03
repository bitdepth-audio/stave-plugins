//! Round robin: which take of several plays. Bitdepth's own mode never
//! plays the same take twice in a row and is a pure function of the
//! trigger's seed; SFZ's sequence (`seq_position`) cycles in order; SFZ's
//! random ranges (`lorand`/`hirand`) draw from the seed.

use super::seed::{stream, unit};

/// How a slot chooses among its takes.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RrMode {
    /// Seeded and uniform over every take but the last one played.
    NoRepeat,
    /// In order, wrapping (SFZ `seq_length`/`seq_position`).
    Cycle,
    /// The take whose `[lo, hi)` range holds the seed's draw (SFZ
    /// `lorand`/`hirand`); none when the draw falls in a gap.
    Random,
}

const RAND_SALT: u32 = 0x0052_414E;

/// The take among `ranges` (each `[lo, hi)` over 0..1) that the draw of
/// `seed` lands in.
pub fn random_take(ranges: &[(f32, f32)], seed: u32) -> Option<usize> {
    let r = unit(stream(seed, RAND_SALT));
    ranges.iter().position(|&(lo, hi)| lo <= r && r < hi)
}

const SALT: u32 = 0x0052_5252;

/// One articulation's take memory.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct RoundRobin {
    last: Option<u16>,
}

impl RoundRobin {
    pub const fn new() -> Self {
        Self { last: None }
    }

    /// The take for a hit with `seed` among `takes`: uniform over every
    /// take except the previous one (so two in a row never match when
    /// there are two or more), and a pure function of `seed` and the
    /// previous choice.
    pub fn next(&mut self, takes: usize, seed: u32) -> usize {
        debug_assert!(takes > 0, "an articulation layer with no takes");
        let pick = match (self.last, takes) {
            (_, 0 | 1) => 0,
            (None, n) => stream(seed, SALT) as usize % n,
            (Some(last), n) => {
                let last = usize::from(last) % n;
                let r = stream(seed, SALT) as usize % (n - 1);
                if r >= last {
                    r + 1
                } else {
                    r
                }
            }
        };
        self.last = Some(pick as u16);
        pick
    }

    /// The next take of `takes` in order (SFZ's sequence).
    pub fn cycle(&mut self, takes: usize) -> usize {
        let pick = match self.last {
            Some(last) if takes > 0 => (usize::from(last) + 1) % takes,
            _ => 0,
        };
        self.last = Some(pick as u16);
        pick
    }

    /// Record that `take` played (a choice made elsewhere, e.g. random
    /// ranges).
    pub fn chose(&mut self, take: usize) {
        self.last = Some(take as u16);
    }

    /// The take played last, if any.
    pub fn last(&self) -> Option<usize> {
        self.last.map(usize::from)
    }

    pub fn reset(&mut self) {
        self.last = None;
    }
}
