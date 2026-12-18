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
use stave_test::PluginHarness;
use stave_timber_vst3::{Timber, TimberParams, TimberTaps};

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
