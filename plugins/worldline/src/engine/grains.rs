//! `History` and `Grains` — the recording of the recent past, and the
//! grains that read it where the worldline says.
//!
//! A grain is a short windowed read of the history that starts where the
//! playhead is and then moves at its own rate. Four overlap at any time;
//! the output is their WEIGHTED AVERAGE (window-weighted, per channel),
//! so it is never louder than the loudest thing the grains are reading,
//! and grains reading the same place at the same rate reproduce it
//! exactly. That is what makes the tape end of DOPPLER a true varispeed
//! and the other end a time stretch.
//!
//! When the line JUMPS (a stutter step, the end of a cycle) the live
//! grains are let go over a few milliseconds and one is STRUCK at the
//! new place with a fast attack, so repeats land on the step.

use core::f32::consts::TAU;

use stave::dsp::Xorshift32;

use super::kernel::{Kernel, LATENCY};

/// The closest a grain reads to NOW: the read kernel needs newer samples.
pub(super) const MIN_DELAY: f64 = LATENCY;
/// Grains overlapping at any time.
const OVERLAP: f32 = 4.0;
/// Each grain comes this much early or late (a fraction of the spacing):
/// evenly spaced grains would ring at their spacing, a pitch of the
/// machine's own.
const SCATTER: f32 = 0.3;
/// Voices: the overlap, twice over, for the grains a jump lets go.
const VOICES: usize = 14;
/// A struck grain's attack and a released grain's decay.
const STRIKE_S: f32 = 0.002;
const RELEASE_S: f32 = 0.003;
/// SPRAY 1: how much further back a grain may start.
const SPRAY_S: f32 = 0.12;
/// Under this much total window the average fades out, not up.
const WEIGHT_FLOOR: f32 = 1e-3;
/// Grains reading further apart than this hear unrelated moments of
/// most material (the sum of unrelated reads adds in power, not in
/// amplitude): the scale over which the average turns from one to the
/// other.
const CORRELATION_S: f32 = 0.002;

/// The last stretch of input, newest at the write head.
pub(super) struct History {
    cells: [Vec<f32>; 2],
    mask: usize,
    head: usize,
}

impl History {
    pub(super) fn new() -> Self {
        Self { cells: [vec![0.0; 16], vec![0.0; 16]], mask: 15, head: 0 }
    }

    /// Room for at least `samples` of past.
    pub(super) fn prepare(&mut self, samples: usize) {
        let len = (samples + 16).next_power_of_two();
        self.cells = [vec![0.0; len], vec![0.0; len]];
        self.mask = len - 1;
        self.head = 0;
    }

    pub(super) fn clear(&mut self) {
        for c in &mut self.cells {
            c.fill(0.0);
        }
    }

    /// The furthest back a grain may read.
    pub(super) fn reach(&self) -> f64 {
        (self.mask - 128) as f64
    }

    #[inline]
    pub(super) fn write(&mut self, x: [f32; 2]) {
        self.head = (self.head + 1) & self.mask;
        self.cells[0][self.head] = x[0];
        self.cells[1][self.head] = x[1];
    }

    /// Both channels `delay` samples behind the write head, through the
    /// band-limited kernel. Taps newer than the write head (a fast grain
    /// arriving at NOW) read the newest sample.
    #[inline]
    fn read(&self, delay: f64, kernel: &Kernel) -> [f32; 2] {
        let reach = f64::from(kernel.reach());
        let (near, far) = ((delay - reach).ceil().max(0.0) as usize, (delay + reach).floor() as usize);
        let (mut acc, mut total) = ([0.0f32; 2], 0.0f32);
        for back in near..=far {
            let w = kernel.weight((back as f64 - delay) as f32);
            let i = self.head.wrapping_sub(back) & self.mask;
            acc[0] += w * self.cells[0][i];
            acc[1] += w * self.cells[1][i];
            total += w;
        }
        let total = if total.abs() > 1e-6 { total } else { 1.0 };
        [acc[0] / total, acc[1] / total]
    }
}

/// What the grains are asked to play this frame.
#[derive(Copy, Clone)]
pub(super) struct Play {
    /// Where the playhead is: samples behind NOW.
    pub(super) depth: f64,
    /// How fast every grain moves through the history (1 = as recorded).
    pub(super) rate: f32,
    /// How fast the playhead itself moves (new grains start where it is).
    pub(super) speed: f32,
    /// A new grain's length in samples, and its scatter (0..1).
    pub(super) size: f32,
    pub(super) spray: f32,
    /// The playhead just jumped: let go and strike.
    pub(super) jump: bool,
}

#[derive(Copy, Clone, Default)]
struct Grain {
    live: bool,
    /// Samples behind the write head.
    delay: f64,
    /// 0..1 through the window, and how fast.
    phase: f32,
    step: f32,
    /// Samples since the grain began (a struck grain's attack).
    age: f32,
    struck: bool,
    /// 1 until released, then decaying.
    hold: f32,
    released: bool,
    /// Each channel's share of the grain.
    pan: [f32; 2],
}

impl Grain {
    #[inline]
    fn weight(&self, strike: f32) -> f32 {
        let window = if self.struck && self.phase < 0.5 {
            (self.age * strike).min(1.0)
        } else {
            0.5 - 0.5 * (TAU * self.phase).cos()
        };
        window * self.hold
    }
}

pub(super) struct Grains {
    voices: [Grain; VOICES],
    /// Frames until the next grain is due.
    due: f32,
    started: bool,
    rng: Xorshift32,
    kernel: Kernel,
    sample_rate: f32,
    strike: f32,
    release: f32,
}

impl Grains {
    pub(super) fn new() -> Self {
        Self {
            voices: [Grain::default(); VOICES],
            due: 0.0,
            started: false,
            rng: Xorshift32::new(0x6A1E_0017),
            kernel: Kernel::new(),
            sample_rate: 48_000.0,
            strike: 0.0,
            release: 0.0,
        }
    }

    pub(super) fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.strike = 1.0 / (STRIKE_S * sample_rate);
        self.release = (-1.0 / (RELEASE_S * sample_rate)).exp();
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        self.voices = [Grain::default(); VOICES];
        self.due = 0.0;
        self.started = false;
        self.rng = Xorshift32::new(0x6A1E_0017);
    }

    fn spawn(&mut self, history: &History, play: Play, struck: bool) {
        // A free voice, or the one nearest its end.
        let voice = self
            .voices
            .iter_mut()
            .min_by(|a, b| (a.live, -a.phase).partial_cmp(&(b.live, -b.phase)).unwrap_or(core::cmp::Ordering::Equal))
            .expect("VOICES > 0");
        let size = play.size.max(16.0);
        let (scatter, side) = if play.spray > 0.0 {
            (play.spray * SPRAY_S * self.sample_rate * self.rng.next_unit(), play.spray * self.rng.next_bipolar())
        } else {
            (0.0, 0.0)
        };
        // A grain faster than time would run into NOW before it ends:
        // start it far enough back to finish there.
        let headroom = (play.rate - 1.0).max(0.0) * size;
        *voice = Grain {
            live: true,
            delay: (play.depth + f64::from(scatter + headroom)).clamp(MIN_DELAY, history.reach()),
            phase: 0.0,
            step: 1.0 / size,
            age: 0.0,
            struck,
            hold: 1.0,
            released: false,
            pan: [1.0 - side.max(0.0), 1.0 + side.min(0.0)],
        };
        self.due = size / OVERLAP * (1.0 + SCATTER * self.rng.next_bipolar());
    }

    /// How alike the live grains are (0 reading the same moment, 1
    /// unrelated ones): new grains start where the playhead is and then
    /// move at the grains' rate, so neighbours sit `|speed − rate|` of a
    /// spacing apart, plus what SPRAY scatters.
    #[inline]
    fn apartness(&self, play: Play) -> f32 {
        let apart = (play.speed - play.rate).abs() * play.size / OVERLAP + play.spray * SPRAY_S * self.sample_rate * 0.5;
        1.0 - (-apart / (CORRELATION_S * self.sample_rate)).exp()
    }

    /// One frame of the grains over `history`. The output is the
    /// window-weighted average of the live grains: by their summed
    /// weight while they read the same moment (so they reproduce it
    /// exactly), by the root of their summed squared weight once they
    /// read unrelated moments (so a stretch is as loud as its source).
    #[inline]
    pub(super) fn tick(&mut self, history: &History, play: Play) -> [f32; 2] {
        if play.jump || !self.started {
            for g in &mut self.voices {
                g.released = true;
            }
            self.spawn(history, play, true);
            self.started = true;
        } else {
            self.due -= 1.0;
            if self.due <= 0.0 {
                self.spawn(history, play, false);
            }
        }
        self.kernel.set_rate(play.rate);
        let apart = self.apartness(play);
        let (reach, drift) = (history.reach(), 1.0 - f64::from(play.rate));
        let (mut sum, mut weight, mut power) = ([0.0f32; 2], [0.0f32; 2], [0.0f32; 2]);
        for g in self.voices.iter_mut().filter(|g| g.live) {
            let w = g.weight(self.strike);
            if w > 0.0 {
                let x = history.read(g.delay, &self.kernel);
                for ch in 0..2 {
                    let wc = w * g.pan[ch];
                    sum[ch] += wc * x[ch];
                    weight[ch] += wc;
                    power[ch] += wc * wc;
                }
            }
            g.delay = (g.delay + drift).clamp(MIN_DELAY, reach);
            g.phase += g.step;
            g.age += 1.0;
            if g.released {
                g.hold *= self.release;
            }
            g.live = g.phase < 1.0 && g.hold > 1e-4;
        }
        let norm = |ch: usize| (weight[ch] + apart * (power[ch].sqrt() - weight[ch])).max(WEIGHT_FLOOR);
        [sum[0] / norm(0), sum[1] / norm(1)]
    }
}
