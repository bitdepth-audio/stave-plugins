//! Splinter's OWN properties: the kit loads whole, every key plays the
//! articulation the map says, velocity walks the recorded layers, and
//! each strip knob does what its legend says. Derived from the samples'
//! measured layers and the declared ranges, not recorded from a run.

use stave::prelude::*;
use stave_splinter_vst3::kit::{self, ARTICULATIONS, COUNT, GM};
use stave_splinter_vst3::{library, Splinter, SplinterTaps, STRIP_NAMES};
use stave_test::PluginHarness;

const RATE: f32 = 48_000.0;

fn harness(set: &[(&str, f64)]) -> PluginHarness<Splinter> {
    let mut b = PluginHarness::<Splinter>::builder().sample_rate(RATE).block_size(256);
    for &(name, value) in set {
        b = b.set(name, value);
    }
    b.build()
}

/// A dry, unvaried kit: what the samples themselves do.
const DRY: &[(&str, f64)] = &[("room", 0.0), ("variation", 0.0)];

fn play(h: &mut PluginHarness<Splinter>, key: i16, velocity: f64, frames: usize) -> Vec<Vec<f32>> {
    h.run(frames, &[Event::note(0, NoteEvent::on(key, velocity))])
}

fn rms_db(x: &[f32]) -> f32 {
    let p = x.iter().map(|s| s * s).sum::<f32>() / x.len().max(1) as f32;
    10.0 * (p + 1e-20).log10()
}

fn mono(out: &[Vec<f32>]) -> Vec<f32> {
    out[0].iter().zip(&out[1]).map(|(l, r)| 0.5 * (l + r)).collect()
}

#[test]
fn the_kit_loads_every_articulation() {
    let set = library::shared().expect("the bundled samples load");
    assert_eq!(set.articulations.len(), COUNT);
    for (i, k) in ARTICULATIONS.iter().enumerate() {
        let layers = set.slots_of(i);
        assert_eq!(&*set.articulations[i].name, k.name);
        assert!(!layers.is_empty(), "{}: no layers", k.id);
        for l in layers {
            assert!(l.takes.len() >= 2, "{}: a layer with one take cannot round-robin", k.id);
        }
    }
    assert!(set.longest_s() <= 2.6, "takes are trimmed: longest {} s", set.longest_s());
}

#[test]
fn a_missing_sample_is_a_load_error() {
    let without = |gone: &str| -> Vec<(&str, &[u8])> {
        library::BUNDLED.iter().copied().filter(|(p, _)| *p != gone).collect()
    };
    let err = library::load(&without("rimtip/rimtip_v1_rr1.wav")).expect_err("a missing first take fails");
    assert!(err.contains("rimtip"), "{err}");
    let err = library::load(&without("bell/bell_v2_rr1.wav")).expect_err("a gap in the numbering fails");
    assert!(err.contains("bell/bell_v2_rr2.wav"), "{err}");
    let mut stray = without("");
    stray.push(("rimshot/rimshot.wav", library::BUNDLED[0].1));
    assert!(library::load(&stray).is_err(), "a stray file fails");
    let mut corrupt = without("sticks/sticks_v1_rr1.wav");
    corrupt.push(("sticks/sticks_v1_rr1.wav", b"RIFF\0\0\0\0WAVE"));
    let err = library::load(&corrupt).expect_err("an undecodable take fails");
    assert!(err.contains("sticks/sticks_v1_rr1.wav"), "{err}");
}

#[test]
fn every_key_in_the_block_plays_its_articulation() {
    for (k, a) in ARTICULATIONS.iter().enumerate() {
        assert_eq!(kit::articulation_for_key(a.key), Some(k));
        assert_eq!(a.key, kit::BLOCK_START + k as i16, "the block is one articulation per key, in order");
        let mut h = harness(DRY);
        let out = play(&mut h, a.key, 0.8, 4_800);
        let level = rms_db(&mono(&out));
        assert!(level > -45.0, "{}: {level:.1} dB", a.id);
        let lit = h.telemetry().value(SplinterTaps::ARTS[k]).unwrap_or(0.0);
        assert!(lit > 0.0, "{}: its lamp stays dark", a.id);
        for (j, other) in SplinterTaps::ARTS.iter().enumerate() {
            if j != k {
                assert_eq!(h.telemetry().value(*other).unwrap_or(0.0), 0.0, "{} lit {}", a.id, ARTICULATIONS[j].id);
            }
        }
    }
}

#[test]
fn the_gm_layout_reaches_the_kit_and_nothing_else_sounds() {
    for &(key, k) in GM {
        assert_eq!(kit::articulation_for_key(key), Some(k));
        assert!(!(kit::BLOCK_START..kit::BLOCK_START + COUNT as i16).contains(&key), "GM keys stay out of the block");
    }
    // Every one of the original twelve keeps a GM-friendly key; the
    // newer articulations with a GM role have one too (KICK SHELL, FLOOR
    // SHELL, RACK RIM, HAT SHANK, CRASH SHANK); the rest are block-only.
    let mut seen = [false; COUNT];
    for &(_, k) in GM {
        seen[k] = true;
    }
    for id in ["rimshot", "xstick", "rimtip", "rimshank", "snshell", "tomrim", "tomshell", "kickhoop", "holder",
        "hatstand", "sticks", "bell", "kickshell", "floorshell", "rackrim", "hatshank", "crashshank"]
    {
        let k = ARTICULATIONS.iter().position(|a| a.id == id).expect("an articulation");
        assert!(seen[k], "{id} has a GM-friendly key");
    }
    for key in [0i16, 30, 52, 54, 58, 83, 127] {
        let mut h = harness(DRY);
        let out = play(&mut h, key, 1.0, 2_400);
        assert!(out.iter().flatten().all(|x| *x == 0.0), "key {key} is unmapped and silent");
    }
}

#[test]
fn velocity_walks_the_recorded_layers() {
    for a in &ARTICULATIONS {
        let levels: Vec<f32> = [0.2, 0.4, 0.6, 0.8, 1.0]
            .iter()
            .map(|&v| {
                let mut h = harness(DRY);
                rms_db(&mono(&play(&mut h, a.key, v, 4_800)))
            })
            .collect();
        for w in levels.windows(2) {
            assert!(w[1] > w[0] - 0.5, "{}: louder velocity, quieter hit: {levels:?}", a.id);
        }
        assert!(levels[4] - levels[0] > 8.0, "{}: velocity spans only {:.1} dB", a.id, levels[4] - levels[0]);
    }
}

#[test]
fn level_is_decibels_and_minus_sixty_is_silence() {
    let base = rms_db(&mono(&play(&mut harness(DRY), 60, 1.0, 4_800)));
    let up = rms_db(&mono(&play(&mut harness(&[("room", 0.0), ("variation", 0.0), (STRIP_NAMES[0][0], 6.0)]), 60, 1.0, 4_800)));
    assert!((up - base - 6.0).abs() < 0.2, "+6 dB knob: {:.2} dB", up - base);
    let off = play(&mut harness(&[("room", 0.0), (STRIP_NAMES[0][0], -60.0)]), 60, 1.0, 4_800);
    assert!(off.iter().flatten().all(|x| *x == 0.0));
}

#[test]
fn pitch_up_an_octave_halves_the_ring() {
    let length = |pitch: f64| {
        let out = mono(&play(&mut harness(&[("room", 0.0), ("variation", 0.0), (STRIP_NAMES[5][1], pitch)]), 65, 1.0, 96_000));
        let peak = out.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        out.iter().rposition(|x| x.abs() > peak * 1e-3).unwrap_or(0) as f32
    };
    let ratio = length(12.0) / length(0.0);
    assert!((ratio - 0.5).abs() < 0.08, "an octave up rings {ratio:.2}× as long");
}

#[test]
fn decay_closes_the_ring() {
    let tail = |decay: f64| {
        let out = mono(&play(&mut harness(&[("room", 0.0), ("variation", 0.0), (STRIP_NAMES[5][2], decay)]), 65, 1.0, 48_000));
        rms_db(&out[9_600..19_200])
    };
    assert!(tail(1.0) - tail(0.2) > 20.0, "decay 20% leaves {:.1} dB of the tail", tail(0.2) - tail(1.0));
}

#[test]
fn pan_places_the_strip() {
    let out = play(&mut harness(&[("room", 0.0), (STRIP_NAMES[0][3], -1.0)]), 60, 1.0, 4_800);
    assert!(rms_db(&out[0]) > -40.0 && out[1].iter().all(|x| x.abs() < 1e-6), "hard left");
}

#[test]
fn the_room_rings_past_the_take() {
    let after = |room: f64| {
        let out = mono(&play(&mut harness(&[("room", room), ("size", 1.0), (STRIP_NAMES[10][2], 1.0)]), 70, 1.0, 72_000));
        rms_db(&out[48_000..])
    };
    assert!(after(0.0) < -120.0, "dry, the sticks are over in a second");
    assert!(after(1.0) > -80.0, "the room keeps ringing: {:.1} dB", after(1.0));
}

#[test]
fn choke_groups_are_bodies() {
    // Two articulations share a choke group exactly when they are played
    // on the same body (a body with one articulation may still damp its
    // own repeats; cymbals and the stand ring over each other).
    for (i, a) in ARTICULATIONS.iter().enumerate() {
        for b in &ARTICULATIONS[i + 1..] {
            if a.choke != 0 && a.choke == b.choke {
                assert_eq!(a.piece, b.piece, "{} and {} share choke group {}", a.id, b.id, a.choke);
            }
            if a.piece == b.piece {
                assert_eq!(a.choke, b.choke, "{} and {} are one body", a.id, b.id);
            }
        }
    }
}

#[test]
fn a_new_stroke_damps_the_old_one_on_the_same_body() {
    let key = |id: &str| ARTICULATIONS.iter().find(|a| a.id == id).expect("an articulation").key;
    let idx = |id: &str| ARTICULATIONS.iter().position(|a| a.id == id).expect("an articulation");
    // The 18" floor tom's rim, then its shell; the snare's stick shot,
    // then a buzz; the kick's hoop, then its shell.
    for (first, then) in [("tomrim", "floorshell"), ("stickshot", "buzz"), ("kickhoop", "kickshell"), ("rackrim", "tomshell")] {
        let mut h = harness(DRY);
        h.run(2_400, &[Event::note(0, NoteEvent::on(key(first), 1.0))]);
        h.run(2_400, &[Event::note(0, NoteEvent::on(key(then), 1.0))]);
        assert_eq!(h.telemetry().value(SplinterTaps::ARTS[idx(first)]), Some(0.0), "{then} damped {first}");
        assert!(h.telemetry().value(SplinterTaps::ARTS[idx(then)]).unwrap_or(0.0) > 0.0, "{then} sounds");
    }
}

#[test]
fn strokes_on_one_body_damp_each_other() {
    // RIMSHOT then SNARE SHELL: the same 14x8 snare (choke group 1).
    let mut h = harness(DRY);
    h.run(2_400, &[Event::note(0, NoteEvent::on(60, 1.0))]);
    h.run(2_400, &[Event::note(0, NoteEvent::on(64, 1.0))]);
    assert_eq!(h.telemetry().value(SplinterTaps::ARTS[0]), Some(0.0), "the rimshot was choked");
    assert!(h.telemetry().value(SplinterTaps::ARTS[4]).unwrap_or(0.0) > 0.0);
}
