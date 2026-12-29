//! Factory presets — the machine played by the finger: three voicings
//! made for per-note controllers, each with a KEYS twin for a keyboard's
//! wheel and aftertouch. Every preset states the FULL surface (each
//! param's default, then the preset's own values), so applying one is
//! a known place, not a diff.

use stave::prelude::*;

use crate::params::DynamoParams;

pub fn presets(p: &DynamoParams) -> Vec<Preset> {
    // Enum values are step indices: CONTACT GRIND 0 / STRIKE 1 / BOW 2.
    // STEAM BOW: a bowed machine the valve sustains — press to keep a
    // note singing, lift to let the escapement run down; timbre turns
    // felt to steel.
    let steam_bow: &[(&dyn AnyParam, f64)] = &[
        (&p.contact, 2.0),
        (&p.attack, 60.0),
        (&p.decay, 1_500.0),
        (&p.sustain, 0.85),
        (&p.release, 900.0),
        (&p.mass, 120.0),
        (&p.ring, 2.5),
        (&p.chaos, 0.25),
        (&p.steam, 0.4),
        (&p.press_valve, -18.0),
        (&p.timbre_bright, 1.0),
    ];
    // STRUCK RAIL: hammered wires that ring; timbre is the damping,
    // pressure barely touches a struck note (a gentle valve).
    let struck_rail: &[(&dyn AnyParam, f64)] = &[
        (&p.contact, 1.0),
        (&p.ring, 4.0),
        (&p.stiff, 0.3),
        (&p.couple, 0.35),
        (&p.press_valve, -6.0),
        (&p.timbre_bright, 1.0),
    ];
    // PRESSURE ENGINE: a grinding machine whose escapement pressure
    // throttles — lean on one note and the shared boiler starves the
    // others.
    let pressure_engine: &[(&dyn AnyParam, f64)] = &[
        (&p.contact, 0.0),
        (&p.attack, 20.0),
        (&p.sustain, 0.9),
        (&p.release, 600.0),
        (&p.chaos, 0.3),
        (&p.steam, 0.15),
        (&p.mass, 300.0),
        (&p.press_valve, -24.0),
        (&p.timbre_bright, 0.6),
    ];
    let mut out = Vec::new();
    for (name, keys_name, voice) in [
        ("STEAM BOW", "STEAM BOW KEYS", steam_bow),
        ("STRUCK RAIL", "STRUCK RAIL KEYS", struck_rail),
        ("PRESSURE ENGINE", "PRESSURE ENGINE KEYS", pressure_engine),
    ] {
        out.push(preset(p, name, voice, 0.0));
        out.push(preset(p, keys_name, voice, 1.0));
    }
    out
}

/// Every param at its default (but the output trim and bypass), then
/// `voice`, then `expr source` (NOTE 0, KEYS 1).
fn preset(
    p: &DynamoParams,
    name: &'static str,
    voice: &[(&dyn AnyParam, f64)],
    source: f64,
) -> Preset {
    let skip = [p.output.meta().id, p.bypass.meta().id];
    let mut values: Vec<(ParamId, f64)> = (0..p.count())
        .filter_map(|i| p.by_index(i))
        .filter(|q| !skip.contains(&q.meta().id))
        .map(|q| (q.meta().id, q.denormalize(q.default_normalized())))
        .collect();
    let mut set = |id: ParamId, value: f64| {
        values
            .iter_mut()
            .find(|(q, _)| *q == id)
            .expect("a table param")
            .1 = value;
    };
    for (q, value) in voice {
        set(q.meta().id, *value);
    }
    set(p.expr_source.meta().id, source);
    Preset { name, values }
}
