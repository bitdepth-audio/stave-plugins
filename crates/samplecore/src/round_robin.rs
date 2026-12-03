//! Round robin that never plays the same take twice in a row.

use super::seed::stream;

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

    /// The take played last, if any.
    pub fn last(&self) -> Option<usize> {
        self.last.map(usize::from)
    }

    pub fn reset(&mut self) {
        self.last = None;
    }
}
