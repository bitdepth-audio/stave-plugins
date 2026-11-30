//! `Tube` — BIAS mode's power amp: a push-pull pair of EL84s (the
//! framework's `PushPull`, Koren pentodes on their datasheet load line,
//! antialiased by ADAA at the live bias) whose grid bias the wave pulls
//! colder. A colder pair has less gain, and its crossover region opens,
//! so the level and the grit breathe together: the dip is thinner and
//! grittier, loud notes push back through it (the stage compresses),
//! and a slight mismatch between the halves leaks even harmonics.
//!
//! ```text
//!   wave ─► gain wanted ─► INVERSE table ─► volts colder ─► the pair's bias
//!   x ─► PushPull ─► − its own bias bleed ─► + THUMP·(bias wave, high-passed)
//! ```
//!
//! DEPTH means what it means in every mode: the table maps the gain
//! the wave asks for to the volts that give it (the pair's small-signal
//! slope at that bias, measured once), so 50% depth is a 6 dB dip on a
//! quiet note. BIAS sets the grid drive (how hard the pair is pushed);
//! the output is made up to unity small-signal gain at rest.
//!
//! The mismatch also turns the bias wave itself into a low thump (in a
//! real amp, the output transformer passes its edges): the pair's own
//! bleed is taken out exactly, and THUMP puts back a high-passed copy
//! that rides with the playing, so silence stays silent.

use stave::dsp::circuit::topologies::push_pull::PentodePair;
use stave::dsp::{PushPull, Stage};
use stave::prelude::*;

/// Volts hotter than the EL84 sheet's class-B −14.7 V: a warm class AB.
const CLASS_HOT_V: f64 = 4.0;
/// The pair's mismatch: where the even harmonics come from.
const IMBALANCE: f64 = 0.15;
/// The drive range (dB re 1 V a unit) BIAS 0..100% sweeps.
const DRIVE_DB: [f64; 2] = [12.0, 30.0];
/// The bias table: this many points from rest to the coldest bias.
const TABLE: usize = 64;
/// The coldest bias scanned (volts colder than rest).
const SCAN_V: f64 = 30.0;
/// The small-signal probe (input units, at 0 dB drive).
const PROBE: f64 = 1e-3;
/// THUMP at 100%: the bias wave's edges at this level.
const THUMP_LEVEL: f64 = 0.12;
/// The output transformer's low corner: what passes of the bias wave.
const THUMP_HZ: f64 = 30.0;
/// THUMP follows the playing: its level rises fast, falls this slowly.
const FOLLOW_RELEASE_S: f64 = 0.3;
/// The playing level at which THUMP is fully in.
const FOLLOW_FULL: f64 = 0.05;

#[derive(Clone)]
struct Channel {
    pair: PushPull,
    /// The thump's high-pass state.
    hp_x: f64,
    hp_y: f64,
    level: f64,
}

pub(super) struct Tube {
    ch: [Channel; 2],
    /// `volts[i]`: the volts colder that give gain `i / (TABLE − 1)`.
    volts: [f64; TABLE],
    /// The coldest bias used (gain 0).
    cold: f64,
    /// The pair's small-signal slope at rest at 0 dB drive.
    slope: f64,
    makeup: f64,
    hp: f64,
    release: f64,
}

/// The pair's small-signal slope at its current bias.
fn slope(pair: &PushPull) -> f64 {
    (pair.static_transfer(PROBE) - pair.static_transfer(-PROBE)) / (2.0 * PROBE)
}

impl Tube {
    pub(super) fn new() -> Self {
        let mut pair = PushPull::new();
        pair.set_pentode(PentodePair::EL84);
        pair.set_class_ab(-CLASS_HOT_V);
        pair.set_imbalance(IMBALANCE);
        pair.set_drive(db(0.0));
        pair.set_bias_offset(0.0);
        let rest = slope(&pair).max(1e-12);
        // The relative gain over the scan, then its inverse.
        let n = 512;
        let gain: Vec<f64> = (0..=n)
            .map(|i| {
                pair.set_bias_offset(SCAN_V * i as f64 / n as f64);
                (slope(&pair) / rest).clamp(0.0, 1.0)
            })
            .collect();
        pair.set_bias_offset(0.0);
        let cold_i = gain.iter().position(|g| *g < 0.002).unwrap_or(n);
        let cold = SCAN_V * cold_i as f64 / n as f64;
        let volts = core::array::from_fn(|j| {
            let want = j as f64 / (TABLE - 1) as f64;
            if j == TABLE - 1 {
                return 0.0;
            }
            if j == 0 {
                return cold;
            }
            // The first scan point at or under the wanted gain, interpolated.
            let i = gain.iter().position(|g| *g <= want).unwrap_or(n).max(1);
            let (g0, g1) = (gain[i - 1], gain[i]);
            let t = if (g0 - g1).abs() > 1e-12 { (g0 - want) / (g0 - g1) } else { 0.0 };
            SCAN_V * ((i - 1) as f64 + t) / n as f64
        });
        let channel = Channel { pair, hp_x: 0.0, hp_y: 0.0, level: 0.0 };
        Self { ch: [channel.clone(), channel], volts, cold, slope: rest, makeup: 1.0, hp: 1.0, release: 0.0 }
    }

    pub(super) fn prepare(&mut self, sample_rate: f64) {
        for c in &mut self.ch {
            c.pair.prepare(sample_rate as f32);
        }
        self.hp = (-core::f64::consts::TAU * THUMP_HZ / sample_rate).exp();
        self.release = (-1.0 / (FOLLOW_RELEASE_S * sample_rate)).exp();
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        for c in &mut self.ch {
            c.pair.reset();
            c.pair.set_bias_offset(0.0);
            c.hp_x = 0.0;
            c.hp_y = 0.0;
            c.level = 0.0;
        }
    }

    /// BIAS (0..1): the pair's drive, and the makeup to unity.
    pub(super) fn set_drive(&mut self, bias: f64) {
        let drive_db = DRIVE_DB[0] + (DRIVE_DB[1] - DRIVE_DB[0]) * bias.clamp(0.0, 1.0);
        for c in &mut self.ch {
            c.pair.set_drive(db(drive_db as f32));
        }
        self.makeup = 1.0 / (self.slope * 10f64.powf(drive_db / 20.0));
    }

    /// The volts colder that give small-signal gain `gain` (0..1).
    #[inline]
    pub(super) fn volts_for(&self, gain: f64) -> f64 {
        let at = gain.clamp(0.0, 1.0) * (TABLE - 1) as f64;
        let i = (at as usize).min(TABLE - 2);
        let t = at - i as f64;
        self.volts[i] + (self.volts[i + 1] - self.volts[i]) * t
    }

    /// One sample of channel `c` at `volts` colder; `thump` 0..1.
    #[inline]
    pub(super) fn tick(&mut self, c: usize, x: f32, volts: f64, thump: f64) -> f32 {
        let (makeup, hp, release, cold) = (self.makeup, self.hp, self.release, self.cold);
        let ch = &mut self.ch[c];
        ch.pair.set_bias_offset(volts);
        let y = f64::from(ch.pair.tick(x));
        // The pair's own bleed at this bias (what it gives with no input).
        let bleed = ch.pair.static_transfer(0.0);
        let mut out = (y - bleed) * makeup;
        // THUMP: the bias wave through the transformer's low corner,
        // riding with the playing.
        let wave = volts / cold.max(1e-9);
        let edge = hp * (ch.hp_y + wave - ch.hp_x);
        ch.hp_x = wave;
        ch.hp_y = edge;
        let a = f64::from(x.abs());
        ch.level = if a > ch.level { a } else { ch.level * release };
        if ch.level < 1e-9 {
            ch.level = 0.0;
        }
        let follow = (ch.level / FOLLOW_FULL).min(1.0);
        out -= THUMP_LEVEL * thump * follow * edge;
        // Table and ADAA arithmetic leave the bleed's cancellation ~1e-9
        // short (−180 dB): under −140 dBFS is silence.
        if out.abs() < 1e-7 {
            out = 0.0;
        }
        out as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_runs_from_rest_to_cutoff() {
        let t = Tube::new();
        assert_eq!(t.volts_for(1.0), 0.0);
        assert!(t.cold > 2.0 && t.cold < SCAN_V, "cold {}", t.cold);
        for w in t.volts.windows(2) {
            assert!(w[0] >= w[1], "the table is not monotone: {:?}", t.volts);
        }
    }

    #[test]
    fn half_gain_halves_a_quiet_note() {
        let mut t = Tube::new();
        t.prepare(48_000.0);
        t.set_drive(0.4);
        let run = |t: &mut Tube, gain: f64| {
            let v = t.volts_for(gain);
            let mut peak = 0.0f32;
            for i in 0..4_800 {
                let x = 0.01 * (core::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin();
                let y = t.tick(0, x, v, 0.0);
                if i > 2_400 {
                    peak = peak.max(y.abs());
                }
            }
            peak
        };
        let (full, half) = (run(&mut t, 1.0), run(&mut t, 0.5));
        assert!((full - 0.01).abs() < 0.0005, "full {full}");
        assert!((half / full - 0.5).abs() < 0.05, "half {half} of {full}");
    }
}
