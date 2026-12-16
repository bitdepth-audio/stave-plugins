//! `Clock` — where the cycle is. It follows the host's bar position
//! while the host plays, and runs free otherwise (at the host's tempo
//! when it gives one, at TEMPO when it does not).

use stave::prelude::*;

/// The longest cycle the history holds (2 bars at 40 bpm).
pub(super) const MAX_CYCLE_S: f64 = 12.0;
const MIN_CYCLE_S: f64 = 0.05;
/// The clock is moved to the host's position when it is further off
/// than this (cycles): float drift stays, a locate or a loop does not.
const LOCATE: f64 = 1e-4;

pub(super) struct Clock {
    phase: f64,
    step: f64,
    cycle: f64,
}

impl Clock {
    pub(super) fn new() -> Self {
        Self { phase: 0.0, step: 0.0, cycle: 1.0 }
    }

    pub(super) fn reset(&mut self) {
        self.phase = 0.0;
    }

    /// Set the block's cycle: `beats` long, at the host's tempo or
    /// `free_bpm`.
    pub(super) fn bind(&mut self, transport: Option<&Transport>, beats: f64, free_bpm: f64, sample_rate: f64) {
        let bpm = transport.and_then(|t| t.tempo_bpm).filter(|b| b.is_finite() && *b > 0.0).unwrap_or(free_bpm);
        let seconds = beats * 60.0 / bpm;
        self.cycle = seconds.clamp(MIN_CYCLE_S, MAX_CYCLE_S) * sample_rate;
        self.step = 1.0 / self.cycle;
        // A cycle the history cannot hold runs at its limit, unlocked.
        let fits = (MIN_CYCLE_S..=MAX_CYCLE_S).contains(&seconds);
        let host = transport.filter(|t| t.playing && fits).and_then(|t| t.ppq_position).filter(|p| p.is_finite());
        if let Some(ppq) = host {
            let at = (ppq / beats).rem_euclid(1.0);
            let off = (at - self.phase + 0.5).rem_euclid(1.0) - 0.5;
            if off.abs() > LOCATE {
                self.phase = at;
            }
        }
    }

    /// The cycle's length in samples.
    pub(super) fn cycle(&self) -> f64 {
        self.cycle
    }

    /// This frame's phase (0..1); the clock moves on.
    #[inline]
    pub(super) fn tick(&mut self) -> f64 {
        let now = self.phase;
        self.phase += self.step;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        now
    }
}
