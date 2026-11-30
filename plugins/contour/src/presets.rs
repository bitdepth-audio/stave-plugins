//! Factory presets — each states the FULL face: every slot (unlisted
//! slots are emptied) and every resonance and output setting.

use stave::prelude::*;

use crate::params::{ContourParams, BANDS};

/// A band in a preset: type index, frequency, gain, Q, stereo index,
/// and its dynamics (range, threshold); slope, attack and release
/// default unless set with the builders.
#[derive(Copy, Clone)]
struct B {
    kind: u32,
    freq: f64,
    gain: f64,
    q: f64,
    slope: u32,
    stereo: u32,
    range: f64,
    threshold: f64,
    attack: f64,
    release: f64,
}

const fn b(kind: u32, freq: f64, gain: f64, q: f64) -> B {
    B { kind, freq, gain, q, slope: 1, stereo: 0, range: 0.0, threshold: -30.0, attack: 8.0, release: 140.0 }
}

impl B {
    const fn slope(mut self, s: u32) -> B {
        self.slope = s;
        self
    }
    const fn stereo(mut self, s: u32) -> B {
        self.stereo = s;
        self
    }
    const fn dynamic(mut self, range: f64, threshold: f64, attack: f64, release: f64) -> B {
        (self.range, self.threshold, self.attack, self.release) = (range, threshold, attack, release);
        self
    }
}

// Type and stereo indices.
const BELL: u32 = 0;
const LO_SHELF: u32 = 1;
const HI_SHELF: u32 = 2;
const NOTCH: u32 = 3;
const LO_CUT: u32 = 4;
const HI_CUT: u32 = 5;
const MID: u32 = 3;
const SIDE: u32 = 4;

/// Resonance control: on, depth, sharpness, selectivity, attack,
/// release, focus low, focus high.
type Res = (bool, f64, f64, f64, f64, f64, f64, f64);

fn preset(name: &'static str, p: &ContourParams, bands: &[B], res: Res, output: f64) -> Preset {
    let mut pairs: Vec<(ParamId, f64)> = Vec::new();
    for k in 0..BANDS {
        let s = &p.bands[k];
        let used = bands.get(k);
        let x = used.copied().unwrap_or(b(BELL, [110.0, 700.0, 1_400.0, 5_000.0, 250.0, 2_500.0, 8_000.0, 60.0][k], 0.0, 1.0));
        pairs.extend([
            (s.used.id(), f64::from(u8::from(used.is_some()))),
            (s.on.id(), 1.0),
            (s.kind.id(), f64::from(x.kind)),
            (s.freq.id(), x.freq),
            (s.gain.id(), x.gain),
            (s.q.id(), x.q),
            (s.slope.id(), f64::from(x.slope)),
            (s.stereo.id(), f64::from(x.stereo)),
            (s.solo.id(), 0.0),
            (s.range.id(), x.range),
            (s.threshold.id(), x.threshold),
            (s.attack.id(), x.attack),
            (s.release.id(), x.release),
        ]);
    }
    let (on, depth, sharpness, selectivity, attack, release, low, high) = res;
    pairs.extend([
        (p.resonance.id(), f64::from(u8::from(on))),
        (p.depth.id(), depth),
        (p.sharpness.id(), sharpness),
        (p.selectivity.id(), selectivity),
        (p.res_mix.id(), 1.0),
        (p.res_attack.id(), attack),
        (p.res_release.id(), release),
        (p.focus_low.id(), low),
        (p.focus_high.id(), high),
        (p.delta.id(), 0.0),
        (p.output.id(), output),
    ]);
    Preset::from_pairs(name, &pairs)
}

const RES_OFF: Res = (false, 0.5, 0.6, 0.35, 5.0, 80.0, 400.0, 12_000.0);

pub fn presets(p: &ContourParams) -> Vec<Preset> {
    vec![
        // The opening curve: a rumble cut, a dynamic dip in the mud, a
        // little presence and air on the sides, resonances tamed.
        preset(
            "STARTING POINT",
            p,
            &[
                b(LO_CUT, 38.0, 0.0, 0.71),
                b(BELL, 240.0, -2.5, 1.3).dynamic(-5.0, -34.0, 8.0, 140.0),
                b(BELL, 2_900.0, 1.5, 0.9),
                b(HI_SHELF, 9_500.0, 2.5, 0.71).stereo(SIDE),
            ],
            (true, 0.5, 0.6, 0.35, 5.0, 80.0, 400.0, 12_000.0),
            0.0,
        ),
        // Nothing: every slot empty, resonance control out.
        preset("FLAT", p, &[], RES_OFF, 0.0),
        // A vocal: low cut, dynamic de-boom, harshness and sibilance
        // ducked only when they flare, resonance control in the upper mids.
        preset(
            "VOCAL TAMER",
            p,
            &[
                b(LO_CUT, 90.0, 0.0, 0.71).slope(2),
                b(BELL, 300.0, -1.5, 1.4).dynamic(-4.0, -30.0, 10.0, 160.0),
                b(BELL, 3_200.0, 0.0, 2.5).dynamic(-5.0, -32.0, 3.0, 90.0),
                b(HI_SHELF, 6_500.0, 1.5, 0.71),
                b(BELL, 7_500.0, 0.0, 3.0).dynamic(-7.0, -36.0, 1.0, 70.0),
            ],
            (true, 0.45, 0.65, 0.4, 4.0, 70.0, 1_000.0, 9_000.0),
            0.0,
        ),
        // Distorted guitar: tight lows, fizz rolled off, the 2–5 kHz
        // whistle handled by resonance control.
        preset(
            "GUITAR DE-HARSH",
            p,
            &[
                b(LO_CUT, 85.0, 0.0, 0.71).slope(1),
                b(BELL, 180.0, 0.0, 1.2).dynamic(-4.0, -24.0, 15.0, 120.0),
                b(BELL, 550.0, -2.0, 1.6),
                b(HI_CUT, 9_000.0, 0.0, 0.71).slope(1),
            ],
            (true, 0.6, 0.7, 0.3, 3.0, 60.0, 1_500.0, 7_000.0),
            0.0,
        ),
        // A mix bus: a gentle tilt, mono lows, a soft air lift.
        preset(
            "MIX POLISH",
            p,
            &[
                b(LO_CUT, 25.0, 0.0, 0.71).slope(3),
                b(LO_SHELF, 120.0, 1.0, 0.71).stereo(MID),
                b(LO_CUT, 120.0, 0.0, 0.71).stereo(SIDE),
                b(BELL, 400.0, -1.0, 0.8).dynamic(-2.0, -26.0, 20.0, 200.0),
                b(HI_SHELF, 12_000.0, 1.5, 0.6),
            ],
            (true, 0.25, 0.55, 0.45, 8.0, 120.0, 800.0, 14_000.0),
            -0.5,
        ),
        // A kick and bass held steady: the low end lifts when it drops
        // out and dips when it booms.
        preset(
            "STEADY LOW END",
            p,
            &[
                b(LO_CUT, 30.0, 0.0, 0.71).slope(2),
                b(BELL, 60.0, 0.0, 1.0).dynamic(-5.0, -20.0, 12.0, 180.0),
                b(BELL, 140.0, 1.5, 1.5).dynamic(3.0, -40.0, 20.0, 250.0),
                b(NOTCH, 250.0, 0.0, 6.0),
            ],
            RES_OFF,
            0.0,
        ),
        // Only resonance control: soothe on its own, broad and gentle.
        preset("RESONANCE ONLY", p, &[], (true, 0.55, 0.5, 0.3, 5.0, 100.0, 200.0, 16_000.0), 0.0),
    ]
}
