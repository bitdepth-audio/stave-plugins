//! `ChoirVoice` — one note of the choir: a saw on the note, two saws
//! DETUNE either side of it (one panned to each side), a sine an octave
//! below (SUB) and a saw an octave above (SHIMMER), through its own
//! envelope. The engine hands every voice the same [`Controls`]; the
//! values are already smoothed, so the voice never glides them again.

use stave::dsp::{Adsr, AdsrConfig, Voice};
use stave::prelude::*;

use super::osc::Saw;

/// The block of settings every voice shares.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Controls {
    /// The player's pitch: the bend as a frequency ratio.
    pub bend: f32,
    /// The detuned pair's ratio above the note (and its inverse below).
    pub spread: f32,
    pub sub: f32,
    pub shimmer: f32,
}

impl Default for Controls {
    fn default() -> Self {
        Self { bend: 1.0, spread: 1.0, sub: 0.0, shimmer: 0.0 }
    }
}

/// The note saw's share of each side, the detuned saw's, the sub's and
/// the shimmer's (at full).
const CENTRE: f32 = 0.55;
const SIDE: f32 = 0.45;
const SUB: f32 = 0.8;
const SHIMMER: f32 = 0.5;

pub struct ChoirVoice {
    sample_rate: f32,
    hz: f32,
    /// The note's loudness from its velocity.
    gain: f32,
    env: Adsr,
    centre: Saw,
    up: Saw,
    down: Saw,
    octave: Saw,
    sub_phase: f32,
    pub controls: Controls,
}

impl ChoirVoice {
    pub fn new() -> Self {
        Self {
            sample_rate: 48_000.0,
            hz: 440.0,
            gain: 0.0,
            env: Adsr::new(),
            centre: Saw::default(),
            up: Saw::default(),
            down: Saw::default(),
            octave: Saw::default(),
            sub_phase: 0.0,
            controls: Controls::default(),
        }
    }

    /// New envelope times (block rate; a sounding note keeps its level).
    pub fn set_envelope(&mut self, config: &AdsrConfig) {
        self.env.set(config);
    }

    /// The oscillators at their starting phases.
    fn restart(&mut self) {
        self.centre = Saw::at(0.0);
        self.up = Saw::at(0.31);
        self.down = Saw::at(0.67);
        self.octave = Saw::at(0.5);
        self.sub_phase = 0.0;
    }
}

impl Default for ChoirVoice {
    fn default() -> Self {
        Self::new()
    }
}

impl Voice for ChoirVoice {
    fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.env.prepare(sample_rate);
        self.restart();
    }

    fn reset(&mut self) {
        self.env.reset();
        self.restart();
    }

    /// The rack calls this on an idle voice, or on a stolen one once its
    /// fade has landed on silence: either way the envelope starts from
    /// zero, so the new note never jumps in at the old one's level.
    fn note_on(&mut self, hz: f32, velocity: f32) {
        self.hz = hz;
        self.gain = 0.25 + 0.75 * velocity.clamp(0.0, 1.0);
        self.restart();
        self.env.choke();
        self.env.gate_on();
    }

    fn note_off(&mut self) {
        self.env.gate_off();
    }

    fn choke(&mut self) {
        self.env.choke();
    }

    fn active(&self) -> bool {
        self.env.active()
    }

    fn level(&self) -> f32 {
        self.env.level() * self.gain
    }

    #[inline]
    fn tick(&mut self) -> (f32, f32) {
        let level = self.env.tick(0.0);
        if !self.env.active() {
            return (0.0, 0.0);
        }
        let c = self.controls;
        let inc = self.hz * c.bend / self.sample_rate;
        let centre = CENTRE * self.centre.tick(inc);
        let up = SIDE * self.up.tick(inc * c.spread);
        let down = SIDE * self.down.tick(inc / c.spread);
        let shimmer = SHIMMER * c.shimmer * self.octave.tick(2.0 * inc);
        let sub = SUB * c.sub * (core::f32::consts::TAU * self.sub_phase).sin();
        self.sub_phase += 0.5 * inc;
        if self.sub_phase >= 1.0 {
            self.sub_phase -= 1.0;
        }
        let both = centre + sub + shimmer;
        let amp = level * self.gain;
        ((both + up) * amp, (both + down) * amp)
    }
}
