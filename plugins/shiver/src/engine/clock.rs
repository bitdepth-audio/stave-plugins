//! `Clock` — where the wave is, in cycles (wrapping every [`LOOP`]).
//! SYNC on: a cycle is a note value at the host's tempo (120 bpm when
//! the host gives none), and while the host plays the clock sits on the
//! host's position, so the wave restarts with the song and stays on the
//! beat through loops and locates. SYNC off: it runs free at RATE and
//! restarts when the host starts playing.

use stave::prelude::*;

use super::wave::LOOP;

/// The tempo a synced clock runs at when the host gives none.
pub const FALLBACK_BPM: f64 = 120.0;
/// The clock is moved to the host's position when further off than
/// this (cycles): float drift stays, a locate or a loop does not.
const LOCATE: f64 = 1e-4;

pub(super) struct Clock {
    pos: f64,
    playing: bool,
    /// The synced step a sample (cycles), or 0 when free.
    synced: f64,
}

impl Clock {
    pub(super) fn new() -> Self {
        Self { pos: 0.0, playing: false, synced: 0.0 }
    }

    pub(super) fn reset(&mut self) {
        self.pos = 0.0;
        self.playing = false;
    }

    /// Bind the block to the host: synced cycles of `beats`, or free.
    /// Returns the synced rate (Hz), or `None` when free.
    pub(super) fn bind(&mut self, transport: Option<&Transport>, sync: bool, beats: f64, sample_rate: f64) -> Option<f64> {
        let playing = transport.is_some_and(|t| t.playing);
        let started = playing && !self.playing;
        self.playing = playing;
        if !sync {
            self.synced = 0.0;
            if started {
                self.pos = 0.0;
            }
            return None;
        }
        let bpm = transport.and_then(|t| t.tempo_bpm).filter(|b| b.is_finite() && *b > 0.0).unwrap_or(FALLBACK_BPM);
        let hz = bpm / 60.0 / beats;
        self.synced = hz / sample_rate;
        let host = transport.filter(|t| t.playing).and_then(|t| t.ppq_position).filter(|p| p.is_finite());
        if let Some(ppq) = host {
            let at = (ppq / beats).rem_euclid(LOOP);
            let off = (at - self.pos + 0.5 * LOOP).rem_euclid(LOOP) - 0.5 * LOOP;
            if off.abs() > LOCATE {
                self.pos = at;
            }
        }
        Some(hz)
    }

    /// This frame's position; the clock moves on by the synced step, or
    /// by `free` (cycles a sample) when free.
    #[inline]
    pub(super) fn tick(&mut self, free: f64) -> f64 {
        let now = self.pos;
        let step = if self.synced > 0.0 { self.synced } else { free };
        self.pos += step;
        if self.pos >= LOOP {
            self.pos -= LOOP;
        }
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ppq: f64) -> Transport {
        Transport { playing: true, tempo_bpm: Some(120.0), ppq_position: Some(ppq), song_pos_seconds: None }
    }

    #[test]
    fn a_synced_clock_sits_on_the_host() {
        let mut c = Clock::new();
        // An eighth (0.5 beat) cycle, the host at beat 3.25: 6.5 cycles in.
        assert_eq!(c.bind(Some(&at(3.25)), true, 0.5, 48_000.0), Some(4.0));
        assert!((c.tick(0.0) - 6.5).abs() < 1e-12);
    }

    #[test]
    fn a_free_clock_restarts_with_the_song() {
        let mut c = Clock::new();
        c.bind(None, false, 1.0, 48_000.0);
        for _ in 0..100 {
            c.tick(0.01);
        }
        c.bind(Some(&at(7.0)), false, 1.0, 48_000.0);
        assert_eq!(c.tick(0.01), 0.0);
    }
}
