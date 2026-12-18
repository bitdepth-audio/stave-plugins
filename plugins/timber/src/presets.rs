//! Eight factory kits spanning acoustic studio drums, dry tight booths,
//! white-box analogue 808/909 circuit machines, and electro-acoustic hybrids.

use drumcore::PieceId;
use stave::prelude::*;

use crate::params::TimberParams;

struct KitRecipe {
    circuit: f64,
    punch: f64,
    neural: f64,
    close: f64,
    overhead: f64,
    room: f64,
    size: f64,
    bleed: f64,
    pedal: f64,
    variation: f64,
    tone: f64,
    smash: f64,
    space: f64,
    sympathy: f64,
    kick_tune: f64,
    kick_decay: f64,
    snare_tune: f64,
    snare_decay: f64,
    snare_snap: f64,
    tom_tune: f64,
    hat_decay: f64,
}

const STUDIO: KitRecipe = KitRecipe {
    circuit: 0.12,
    punch: 1.0,
    neural: 1.0,
    close: 1.0,
    overhead: 0.48,
    room: 0.24,
    size: 0.38,
    bleed: 0.35,
    pedal: 0.88,
    variation: 0.60,
    tone: 0.0,
    smash: 0.24,
    space: 1.0,
    sympathy: 0.45,
    kick_tune: 0.0,
    kick_decay: 1.0,
    snare_tune: 0.0,
    snare_decay: 1.0,
    snare_snap: 0.58,
    tom_tune: 0.0,
    hat_decay: 1.0,
};

fn build_preset(name: &'static str, p: &TimberParams, r: KitRecipe) -> Preset {
    let mut pairs = vec![
        (p.output.id(), 0.0),
        (p.circuit.id(), r.circuit),
        (p.punch.id(), r.punch),
        (p.neural.id(), r.neural),
        (p.close.id(), r.close),
        (p.overhead.id(), r.overhead),
        (p.room.id(), r.room),
        (p.size.id(), r.size),
        (p.bleed.id(), r.bleed),
        (p.pedal.id(), r.pedal),
        (p.variation.id(), r.variation),
        (p.tone.id(), r.tone),
        (p.smash.id(), r.smash),
        (p.space.id(), r.space),
        (p.sympathy.id(), r.sympathy),
        (p.groove.id(), 8.0),
    ];
    for (k, piece) in PieceId::ALL.iter().enumerate() {
        let s = &p.strips[k];
        let (tune, decay, snap) = match piece {
            PieceId::Kick => (r.kick_tune, r.kick_decay, 0.55),
            PieceId::Snare => (r.snare_tune, r.snare_decay, r.snare_snap),
            PieceId::TomLow | PieceId::TomMid | PieceId::TomHigh => (r.tom_tune, 1.0, 0.55),
            PieceId::HiHat => (0.0, r.hat_decay, 0.55),
            _ => (0.0, 1.0, 0.55),
        };
        pairs.push((s.level.id(), 0.0));
        pairs.push((s.tune.id(), tune));
        pairs.push((s.decay.id(), decay));
        pairs.push((s.snap.id(), snap));
        pairs.push((s.pan.id(), f64::from(piece.default_pan())));
    }
    Preset::from_pairs(name, &pairs)
}

pub fn presets(p: &TimberParams) -> Vec<Preset> {
    vec![
        build_preset("STUDIO MAPLE", p, STUDIO),
        build_preset(
            "DRY TIGHT BOOTH",
            p,
            KitRecipe {
                circuit: 0.05,
                punch: 1.15,
                neural: 1.0,
                overhead: 0.25,
                room: 0.04,
                size: 0.15,
                bleed: 0.10,
                smash: 0.10,
                space: 0.0,
                sympathy: 0.20,
                kick_decay: 0.65,
                snare_decay: 0.70,
                snare_snap: 0.72,
                hat_decay: 0.70,
                ..STUDIO
            },
        ),
        build_preset(
            "ANALOGUE 808",
            p,
            KitRecipe {
                circuit: 1.0,
                punch: 1.10,
                neural: 0.45,
                close: 1.15,
                overhead: 0.12,
                room: 0.0,
                bleed: 0.0,
                smash: 0.0,
                space: 0.0,
                sympathy: 0.0,
                variation: 0.15,
                kick_tune: -3.5,
                kick_decay: 1.85,
                snare_tune: 1.5,
                snare_decay: 0.80,
                snare_snap: 0.80,
                tom_tune: -2.0,
                hat_decay: 0.85,
                ..STUDIO
            },
        ),
        build_preset(
            "DRIVEN 909",
            p,
            KitRecipe {
                circuit: 0.82,
                punch: 1.55,
                neural: 0.85,
                close: 1.15,
                overhead: 0.25,
                room: 0.12,
                size: 0.28,
                bleed: 0.05,
                smash: 0.35,
                space: 0.0,
                sympathy: 0.05,
                variation: 0.22,
                tone: 0.18,
                kick_tune: -1.0,
                kick_decay: 1.15,
                snare_tune: 2.0,
                snare_snap: 0.90,
                ..STUDIO
            },
        ),
        build_preset(
            "BIG ROCK ROOM",
            p,
            KitRecipe {
                circuit: 0.08,
                punch: 1.35,
                neural: 1.15,
                close: 0.95,
                overhead: 0.68,
                room: 0.65,
                size: 0.78,
                bleed: 0.55,
                smash: 0.78,
                space: 2.0,
                sympathy: 0.72,
                kick_tune: -1.5,
                snare_tune: -1.0,
                snare_decay: 1.25,
                snare_snap: 0.75,
                ..STUDIO
            },
        ),
        build_preset(
            "JAZZ OPEN KIT",
            p,
            KitRecipe {
                circuit: 0.0,
                punch: 0.70,
                neural: 0.95,
                close: 0.75,
                overhead: 0.85,
                room: 0.36,
                size: 0.52,
                bleed: 0.65,
                smash: 0.08,
                space: 1.0,
                sympathy: 0.80,
                pedal: 0.55,
                variation: 0.80,
                kick_tune: 4.5,
                kick_decay: 1.35,
                snare_tune: 3.0,
                snare_snap: 0.40,
                tom_tune: 3.5,
                ..STUDIO
            },
        ),
        build_preset(
            "ELECTRO-ACOUSTIC",
            p,
            KitRecipe {
                circuit: 0.50,
                punch: 1.25,
                neural: 1.10,
                close: 1.05,
                overhead: 0.40,
                room: 0.28,
                size: 0.45,
                bleed: 0.22,
                tone: 0.12,
                kick_tune: -2.0,
                kick_decay: 1.30,
                ..STUDIO
            },
        ),
        build_preset(
            "IMPOSSIBLE METAL",
            p,
            KitRecipe {
                circuit: 0.38,
                punch: 1.85,
                neural: 1.35,
                close: 1.0,
                overhead: 0.75,
                room: 0.72,
                size: 0.88,
                bleed: 0.60,
                smash: 0.88,
                space: 2.0,
                sympathy: 0.65,
                tone: -0.15,
                kick_tune: -5.0,
                snare_tune: -4.0,
                snare_decay: 1.65,
                snare_snap: 0.95,
                tom_tune: -4.5,
                hat_decay: 1.50,
                ..STUDIO
            },
        ),
    ]
}
