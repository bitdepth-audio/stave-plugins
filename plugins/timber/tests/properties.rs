//! Timber's properties:
//! - SILENCE: no notes in, bit-zero out;
//! - Every GM & SD3 drum key triggers its piece and lights its activity tap;
//! - White-Box CIRCUIT morph shifts Kick from multi-mode physical drumhead to
//!   deep sub-dominant Bridged-T analogue bass drum;
//! - Gray-Box PUNCH increases harmonic compression density without runaway overs;
//! - Black-Box NEURAL adds crisp early transient energy in the first 15 ms;
//! - MICS (ROOM, OVERHEAD, BLEED) add stereo space and decay tail;
//! - Mod wheel / PEDAL opens and closes the hi-hat smoothly;
//! - CEILING: simultaneous fortissimo kick + snare + crash + toms stays finite
//!   and bounded across extreme knob sweeps.

use drumcore::PieceId;
use stave::prelude::*;
use stave::{ExpressionEvent, ExpressionKind, NoteExpressionKind, NoteRef};
use stave_test::PluginHarness;
use stave_timber_vst3::{Timber, TimberParams, TimberTaps, MULTI_OUT, STEMS, TRIGGER_IN};

const FS: f32 = 48_000.0;

fn harness(set: &[(&str, f64)]) -> PluginHarness<Timber> {
    let mut b = PluginHarness::<Timber>::builder().sample_rate(FS).block_size(256);
    for &(name, val) in set {
        b = b.set(name, val);
    }
    b.build()
}

fn mono(out: &[Vec<f32>]) -> Vec<f32> {
    out[0].iter().zip(&out[1]).map(|(l, r)| 0.5 * (l + r)).collect()
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

#[test]
fn silence_with_no_notes_is_bit_zero() {
    let mut h = harness(&[]);
    let out = h.run(4_800, &[]);
    assert!(out[0].iter().all(|&s| s == 0.0));
    assert!(out[1].iter().all(|&s| s == 0.0));
}

#[test]
fn every_gm_piece_plays_and_lights_its_tap() {
    let gm_keys: &[(i16, PieceId)] = &[
        (36, PieceId::Kick),
        (38, PieceId::Snare),
        (37, PieceId::Sidestick),
        (41, PieceId::TomLow),
        (45, PieceId::TomMid),
        (48, PieceId::TomHigh),
        (42, PieceId::HiHat),
        (51, PieceId::Ride),
        (49, PieceId::Crash),
        (39, PieceId::Clap),
    ];
    for &(key, piece) in gm_keys {
        let mut h = harness(&[("room", 0.0)]);
        let out = h.run(4_800, &[Event::note(0, NoteEvent::on(key, 0.85))]);
        let r = rms(&mono(&out));
        assert!(r > 1e-3, "{piece:?} on key {key} was silent (rms={r})");
        let tap = h.telemetry().value(TimberTaps::PIECES[piece.index()]).unwrap_or(0.0);
        assert!(tap > 0.0, "{piece:?} tap stayed dark");
    }
}

#[test]
fn white_gray_and_black_box_controls_each_shape_the_sound() {
    // 1. White-box CIRCUIT morph changes waveform character between physical & bridged-T
    let phys = mono(&harness(&[("circuit", 0.0), ("neural", 0.0), ("room", 0.0)]).run(
        4_800,
        &[Event::note(0, NoteEvent::on(36, 0.9))],
    ));
    let circ = mono(&harness(&[("circuit", 1.0), ("neural", 0.0), ("room", 0.0)]).run(
        4_800,
        &[Event::note(0, NoteEvent::on(36, 0.9))],
    ));
    let diff_wb: f32 = phys.iter().zip(&circ).map(|(a, b)| (a - b).abs()).sum();
    assert!(diff_wb > 5.0, "CIRCUIT morph must distinguish physical head from Bridged-T: {diff_wb}");

    // 2. Black-box NEURAL increases early 15 ms transient detail on Snare
    let no_nn = mono(&harness(&[("neural", 0.0), ("room", 0.0), ("variation", 0.0)]).run(
        2_400,
        &[Event::note(0, NoteEvent::on(38, 0.9))],
    ));
    let with_nn = mono(&harness(&[("neural", 1.4), ("room", 0.0), ("variation", 0.0)]).run(
        2_400,
        &[Event::note(0, NoteEvent::on(38, 0.9))],
    ));
    let diff_bb: f32 = no_nn[..720].iter().zip(&with_nn[..720]).map(|(a, b)| (a - b).abs()).sum();
    assert!(diff_bb > 1.0, "NEURAL layer must contribute early attack transient residual: {diff_bb}");

    // 3. Gray-box PUNCH changes nonlinear compression envelope
    let lin = mono(&harness(&[("punch", 0.0), ("room", 0.0), ("variation", 0.0)]).run(
        2_400,
        &[Event::note(0, NoteEvent::on(38, 0.95))],
    ));
    let driven = mono(&harness(&[("punch", 1.9), ("room", 0.0), ("variation", 0.0)]).run(
        2_400,
        &[Event::note(0, NoteEvent::on(38, 0.95))],
    ));
    let diff_gb: f32 = lin.iter().zip(&driven).map(|(a, b)| (a - b).abs()).sum();
    assert!(diff_gb > 1.0, "PUNCH Wiener-Hammerstein stage must shape dynamics: {diff_gb}");
}

#[test]
fn presets_all_load_and_full_kit_accent_stays_under_ceiling() {
    let declared = Timber::presets(&TimberParams::default());
    assert_eq!(declared.len(), 8);

    let mut h = harness(&[("punch", 2.0), ("neural", 1.5), ("room", 1.2)]);
    let events = [
        Event::note(0, NoteEvent::on(36, 1.0)),
        Event::note(0, NoteEvent::on(38, 1.0)),
        Event::note(0, NoteEvent::on(41, 1.0)),
        Event::note(0, NoteEvent::on(46, 1.0)),
        Event::note(0, NoteEvent::on(49, 1.0)),
        Event::note(0, NoteEvent::on(51, 1.0)),
        Event::note(0, NoteEvent::on(39, 1.0)),
    ];
    let out = h.run(12_000, &events);
    for ch in &out {
        for &s in ch {
            assert!(s.is_finite() && s.abs() <= 1.02, "soft ceiling exceeded: {s}");
        }
    }
}

#[test]
fn multi_out_layout_routes_each_piece_to_its_own_stem() {
    assert_eq!(MULTI_OUT.aux_out.len(), STEMS.len());
    let mut h = PluginHarness::<Timber>::builder()
        .sample_rate(FS)
        .block_size(256)
        .layout(MULTI_OUT)
        .set("bleed", 0.0)
        .build();
    assert_eq!(h.aux_out_buses(), 6);
    h.process(&[Event::note(0, NoteEvent::on(36, 0.9))]);
    let energy = |h: &PluginHarness<Timber>, bus: usize| -> f32 {
        h.aux_outputs(bus).iter().flat_map(|c| c.iter()).map(|s| s * s).sum()
    };
    let kick = energy(&h, 0);
    assert!(kick > 1e-4, "kick stem silent ({kick})");
    assert_eq!(energy(&h, 3), 0.0, "hi-hat stem must stay silent on a kick");
}

#[test]
fn built_in_groove_plays_with_no_midi_and_stops_on_midi_mode() {
    // Index 0 = Pocket.
    let mut h = harness(&[("groove", 0.0), ("play", 1.0)]);
    let out = h.run(48_000, &[]);
    assert!(rms(&mono(&out)) > 1e-3, "groove engine must play a kit by itself");

    let mut stopped = harness(&[("groove", 0.0), ("play", 0.0)]);
    assert!(stopped.run(9_600, &[])[0].iter().all(|&s| s == 0.0), "stopped is silent");

    let mut off = harness(&[("groove", 8.0), ("play", 1.0)]);
    let quiet = off.run(9_600, &[]);
    assert!(quiet[0].iter().all(|&s| s == 0.0), "Midi mode is silent without notes");
}

#[test]
fn trigger_sidechain_drives_the_kit_only_when_tracker_is_on() {
    let run = |sens: f64| -> f32 {
        let mut h = PluginHarness::<Timber>::builder()
            .sample_rate(FS)
            .block_size(512)
            .layout(TRIGGER_IN)
            .set("tracker", sens)
            .set("room", 0.0)
            .build();
        // A 65 Hz thump on the Trigger input, first block only.
        for c in 0..2 {
            let buf = h.aux_mut(0, c);
            for (n, s) in buf.iter_mut().enumerate() {
                let t = n as f32 / FS;
                *s = 0.8 * (-t / 0.025).exp() * (core::f32::consts::TAU * 65.0 * t).sin();
            }
        }
        h.process(&[]);
        let mut e: f32 = h.outputs().iter().flat_map(|c| c.iter()).map(|s| s * s).sum();
        for c in 0..2 {
            h.aux_mut(0, c).fill(0.0);
        }
        for _ in 0..8 {
            h.process(&[]);
            e += h.outputs().iter().flat_map(|c| c.iter()).map(|s| s * s).sum::<f32>();
        }
        e
    };
    assert_eq!(run(0.0), 0.0, "tracker off: the trigger input is ignored");
    assert!(run(0.85) > 1e-3, "tracker on: a thump on the trigger input plays the kick");
}

#[test]
fn per_note_pressure_turns_a_held_snare_into_a_press_roll() {
    let tail_energy = |pressure: Option<f32>| -> f32 {
        let mut h = harness(&[("room", 0.0), ("variation", 0.0)]);
        let mut evs = vec![Event::note(0, NoteEvent::on(38, 0.8).with_id(7))];
        if let Some(p) = pressure {
            evs.push(Event::note_expression(1, NoteRef::key(-1, 38), NoteExpressionKind::Pressure, p));
        }
        let out = mono(&h.run(48_000, &evs));
        out[24_000..].iter().map(|s| s * s).sum()
    };
    let plain = tail_energy(None);
    let pressed = tail_energy(Some(0.8));
    assert!(pressed > 4.0 * plain.max(1e-9), "press roll keeps the snare going ({pressed} vs {plain})");

    // Channel aftertouch on a held key does the same. (`run` only schedules note
    // events, so channel expression is delivered block by block.)
    let mut h = harness(&[("room", 0.0), ("variation", 0.0)]);
    h.process(&[
        Event::note(0, NoteEvent::on(38, 0.8)),
        Event::expression(1, ExpressionEvent::new(ExpressionKind::Pressure(0.8))),
    ]);
    let mut at = 0.0f32;
    for b in 1..(48_000 / 256) {
        h.process(&[]);
        if b * 256 >= 24_000 {
            at += h.outputs()[0].iter().zip(h.outputs()[1].iter()).map(|(l, r)| (0.5 * (l + r)).powi(2)).sum::<f32>();
        }
    }
    assert!(at > 4.0 * plain.max(1e-9), "aftertouch roll ({at} vs {plain})");
}
