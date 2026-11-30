//! Factory presets — each states every control but bypass.

use stave::prelude::*;

use crate::params::LucidParams;

/// recover, tame, bias, brighten, boost (dB), speed (ms), low, high (Hz), mix.
type Setting = (f64, f64, f64, f64, f64, f64, f64, f64, f64);

fn preset(name: &'static str, p: &LucidParams, s: Setting) -> Preset {
    let (recover, tame, bias, brighten, boost, speed, low, high, mix) = s;
    Preset::from_pairs(
        name,
        &[
            (p.recover.id(), recover),
            (p.tame.id(), tame),
            (p.bias.id(), bias),
            (p.brighten.id(), brighten),
            (p.boost.id(), boost),
            (p.speed.id(), speed),
            (p.low.id(), low),
            (p.high.id(), high),
            (p.mix.id(), mix),
            (p.delta.id(), 0.0),
            (p.level_match.id(), 1.0),
            (p.output.id(), 0.0),
        ],
    )
}

pub fn presets(p: &LucidParams) -> Vec<Preset> {
    vec![
        // The defaults: half and half, full range.
        preset("START HERE", p, (0.5, 0.5, 0.0, 0.0, 0.0, 250.0, 20.0, 20_000.0, 1.0)),
        // A light touch for a finished mix: slow, a little of each.
        preset("GENTLE MASTER", p, (0.35, 0.3, 0.0, 0.0, 0.0, 500.0, 20.0, 20_000.0, 1.0)),
        // Pull the parts together: lean on taming what pokes out, slowly.
        preset("MIX GLUE", p, (0.3, 0.55, 0.25, 0.0, 0.0, 700.0, 30.0, 18_000.0, 1.0)),
        // Bring up what the band covers in the voice's range.
        preset("VOCAL FORWARD", p, (0.75, 0.3, -0.3, 0.15, 0.0, 200.0, 180.0, 9_000.0, 1.0)),
        // Calm the upper mids and highs when they bite, and only there.
        preset("TAME HARSH", p, (0.1, 0.85, 0.4, -0.2, 0.0, 120.0, 1_500.0, 14_000.0, 1.0)),
        // Darker and rounder: tilt down, settle the top.
        preset("DARK & WARM", p, (0.3, 0.5, 0.2, -0.6, 0.0, 400.0, 20.0, 20_000.0, 1.0)),
        // Everything heard: strong recovery, a brighter target.
        preset("FULL CLARITY", p, (0.85, 0.6, -0.2, 0.3, 0.0, 200.0, 20.0, 20_000.0, 1.0)),
    ]
}
