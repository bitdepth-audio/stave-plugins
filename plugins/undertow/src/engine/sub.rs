//! `Sub` — the sub, divided out of the input's own fundamental.
//!
//! First the harmonics are taken out of the way, because any left in the
//! band wobble the phase that gets divided (a saw's 2nd harmonic alone
//! puts the octave-down at −15 dB distortion):
//! * a COMB, `(1 − z^−T/2)(1 − z^−T/3)` with T the tracked period,
//!   cancels every harmonic that is a multiple of 2 or of 3 exactly (the
//!   2nd, 3rd, 4th, 6th, 8th, 9th…) and keeps the fundamental;
//! * a band-pass on the note thins what is left (the 5th, the 7th).
//!
//! Then a state-variable band-pass on the note: its band and
//! low-pass outputs are exactly 90° apart at EVERY frequency (the
//! trapezoidal SVF keeps the analog filter's `bp = (s/ω)·lp`), and equal
//! at the centre, so together they are the fundamental as a rotating
//! phasor: its length is the note's envelope, its angle the note's
//! phase, sample by sample.
//!
//! The sub is that rotation at a ratio of its rate: each sample the
//! phasor turns by Δ, the sub's oscillator turns by `ratio · Δ`, and
//! the sub is `|phasor| · cos(sub phase)`. So it is in tune with the
//! note as played (bends, vibrato, a slide), takes its envelope from
//! the note (pick attack, palm mute, the release), adds no latency, and
//! stops when the note does. Δ is held to between half and twice the
//! tracked note's step, so noise between notes cannot spin it.
//!
//! Then DRIVE: a 12AX7 (Koren, ADAA'd, cathode bias, calibrated to
//! unity small-signal gain), always running so its bias is settled
//! whenever DRIVE comes up, and blended in over the knob's first few
//! percent, so DRIVE 0 is the clean phasor exactly.

use core::f32::consts::{PI, TAU};

use stave::dsp::{Bias, Coupler, Koren, Triode};
use stave::prelude::*;

/// FOCUS 0 … 1: the bands' Q.
const FOCUS_Q: [f32; 2] = [0.7, 4.0];
/// The longest delay the comb reads (5/6 of the lowest note's period).
const COMB_S: f32 = 5.0 / 6.0 / super::tracker::LOW_HZ;
/// The comb's gain on the fundamental, `|1 − e^−jπ|·|1 − e^−j2π/3|`.
const COMB_GAIN: f32 = 2.0 * 1.732_050_8;
/// Grid volts per unit of input: clean at 0, singing by 50%.
const CLEAN_VOLTS: f64 = 0.4;
const SPAN_VOLTS: f64 = 40.0;

pub(super) struct Sub {
    comb: Vec<f32>,
    mask: usize,
    head: usize,
    period: f32,
    pre: Svf,
    band: Svf,
    q: f32,
    phase_in: f32,
    phase_out: f32,
    tube: Triode,
    coupler: Coupler,
    drive: f32,
    sample_rate: f32,
}

impl Sub {
    pub(super) fn new() -> Self {
        Self {
            comb: vec![0.0; 16],
            mask: 15,
            head: 0,
            period: 8.0,
            pre: Svf::new(hz(55.0), 1.0),
            band: Svf::new(hz(55.0), 1.0),
            q: 1.0,
            phase_in: 0.0,
            phase_out: 0.0,
            tube: Triode::with_tube(Koren::T12AX7),
            coupler: Coupler::new(hz(10.0)),
            drive: 0.0,
            sample_rate: 48_000.0,
        }
    }

    pub(super) fn prepare(&mut self, sample_rate: f32) {
        self.comb = vec![0.0; ((COMB_S * sample_rate) as usize + 8).next_power_of_two()];
        self.mask = self.comb.len() - 1;
        self.sample_rate = sample_rate;
        self.pre.prepare(sample_rate);
        self.band.prepare(sample_rate);
        self.tube.prepare(sample_rate);
        // Rk is the one the stage solves under cathode bias: switch, then
        // size the cap from it, so the RC is 22 ms from the first prepare
        // on (a VST3 host prepares at setup and again at activation).
        for _ in 0..2 {
            let bypass_farads = 22e-3 / self.tube.cathode_ohms();
            self.tube.set_bias(Bias::Cathode { bypass_farads });
        }
        self.coupler.prepare(sample_rate);
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        self.comb.fill(0.0);
        self.head = 0;
        self.pre.reset();
        self.band.reset();
        self.tube.reset();
        self.coupler.reset();
        self.phase_in = 0.0;
        self.phase_out = 0.0;
    }

    /// FOCUS and DRIVE for a block.
    pub(super) fn set(&mut self, focus: f32, drive: f32) {
        self.q = FOCUS_Q[0] * (FOCUS_Q[1] / FOCUS_Q[0]).powf(focus);
        self.drive = drive;
        let volts = CLEAN_VOLTS + SPAN_VOLTS * (10f64.powf(1.6 * f64::from(drive)) - 1.0) / (10f64.powf(1.6) - 1.0);
        self.tube.set_grid_drive(volts);
    }

    /// Put the band on `note` Hz.
    #[inline]
    pub(super) fn tune(&mut self, note: f32) {
        self.period = (self.sample_rate / note).clamp(2.0, (self.mask - 4) as f32 * 6.0 / 5.0);
        self.pre.set(hz(note), self.q);
        self.band.set(hz(note), self.q);
    }

    /// The comb ring `delay` samples back (cubic).
    #[inline]
    fn late(&self, delay: f32) -> f32 {
        let back = delay.ceil();
        let f = back - delay;
        let i = self.head.wrapping_sub(back as usize);
        let at = |k: usize| self.comb[i.wrapping_add(k).wrapping_sub(1) & self.mask];
        let (xm1, x0, x1, x2) = (at(0), at(1), at(2), at(3));
        let c1 = 0.5 * (x1 - xm1);
        let c2 = xm1 - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
        let c3 = 0.5 * (x2 - xm1) + 1.5 * (x0 - x1);
        ((c3 * f + c2) * f + c1) * f + x0
    }

    /// The comb: the fundamental at its own level, no harmonic that is a
    /// multiple of 2 or 3.
    #[inline]
    fn comb(&mut self, x: f32) -> f32 {
        self.head = (self.head + 1) & self.mask;
        self.comb[self.head] = x;
        let t = self.period;
        (x - self.late(t / 2.0) - self.late(t / 3.0) + self.late(t * 5.0 / 6.0)) / COMB_GAIN
    }

    /// One sample of the input (mono) in; the sub out. `step` is the
    /// tracked note's phase step (radians a sample), `ratio` the
    /// interval.
    #[inline]
    pub(super) fn tick(&mut self, x: f32, step: f32, ratio: f32) -> f32 {
        let k = 1.0 / self.q;
        let combed = self.comb(x);
        let thinned = k * self.pre.taps(combed).bp;
        let t = self.band.taps(thinned);
        let (re, im) = (k * t.bp, k * t.lp);
        let length = re.hypot(im);
        let angle = im.atan2(re);
        let mut turn = angle - self.phase_in;
        if turn > PI {
            turn -= TAU;
        } else if turn <= -PI {
            turn += TAU;
        }
        self.phase_in = angle;
        let turn = turn.clamp(0.5 * step, 2.0 * step);
        self.phase_out += ratio * turn;
        if self.phase_out >= TAU {
            self.phase_out -= TAU;
        }
        let sub = length * self.phase_out.cos();
        let warm = self.coupler.tick(self.tube.tick(sub));
        sub + (warm - sub) * (self.drive * 10.0).min(1.0)
    }
}

