//! The melodic engine's laws over synthetic instruments: selection is
//! exactly the slots a brute-force oracle picks, round robins follow
//! their modes, loops wrap without a step and crossfade at constant
//! level, sustain loops exit on release, release triggers fade with the
//! time held, groups choke, the pedal holds, and buses stay apart.

use std::sync::Arc;

use samplecore::{
    stream, Ahdsr, Amp, ArticulationSpec, Instrument, Layering, Loop, Note, NoteTag, Off, Pool, RrMode, Sample, Slot,
    Trigger, VelXfade, Zone,
};

const RATE: f32 = 48_000.0;

fn sine(hz: f32, frames: usize) -> Sample {
    Sample::mono(RATE, (0..frames).map(|n| (core::f32::consts::TAU * hz * n as f32 / RATE).sin() * 0.5).collect())
}

fn zone(sample: u32, frames: u32) -> Zone {
    Zone {
        root: 60.0,
        keytrack: 100.0,
        one_shot: false,
        amp: Amp::Envelope(Ahdsr { release: 0.01, ..Ahdsr::SFZ }),
        off: Off::Fade(0.006),
        ..Zone::one_shot(sample, frames)
    }
}

fn slot(keys: (u8, u8), vel: (f32, f32), takes: &[u32], rr: RrMode) -> Slot {
    Slot {
        keys,
        vel,
        xfade: VelXfade::NONE,
        trigger: Trigger::Attack,
        rr,
        takes: takes.into(),
        rand: Box::new([]),
    }
}

fn melodic(samples: Vec<Sample>, zones: Vec<Zone>, slots: Vec<Slot>) -> Arc<Instrument> {
    let spec = ArticulationSpec { name: "keys".into(), piece: 0, layering: Layering::Ranges, slots };
    Arc::new(Instrument::build("test", samples, zones, vec![spec]).expect("a valid instrument"))
}

fn tag(key: u8) -> NoteTag {
    NoteTag { id: -1, channel: 0, key: i16::from(key) }
}

fn run<const V: usize>(p: &mut Pool<V>, frames: usize) -> Vec<f32> {
    (0..frames).map(|_| p.tick().0).collect()
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|s| s * s).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

#[test]
fn selection_is_exactly_the_answering_slots() {
    for trial in 0..200u32 {
        let r = |k: u32| stream(trial, k);
        let n = 1 + (r(0) % 12) as usize;
        let mut slots = Vec::new();
        for i in 0..n as u32 {
            let a = (r(10 + i) % 128) as u8;
            let b = (r(40 + i) % 128) as u8;
            let v0 = (r(70 + i) % 100) as f32 / 100.0;
            let v1 = v0 + (r(90 + i) % 100) as f32 / 100.0 * (1.0 - v0);
            slots.push(slot((a.min(b), a.max(b)), (v0, v1), &[i], RrMode::NoRepeat));
        }
        let samples: Vec<Sample> = (0..n).map(|_| sine(440.0, 64)).collect();
        let zones: Vec<Zone> = (0..n as u32).map(|i| zone(i, 64)).collect();
        let inst = melodic(samples, zones, slots.clone());
        for key in 0..128u8 {
            let listed = inst.articulations[0].slots_for_key(key);
            let oracle: Vec<u32> = (0..n as u32).filter(|&i| (slots[i as usize].keys.0..=slots[i as usize].keys.1).contains(&key)).collect();
            assert_eq!(listed, &oracle[..], "trial {trial} key {key}");
        }
        // The pool starts one voice per answering slot.
        for probe in 0..20u32 {
            let key = (r(200 + probe) % 128) as u8;
            let vel = 0.01 + (r(300 + probe) % 99) as f32 / 100.0;
            let mut p = Pool::<32>::new(inst.clone());
            p.prepare(RATE);
            p.note_on(Note { key, velocity: vel, seed: probe }, tag(key));
            let expect = slots.iter().filter(|s| s.answers(key, vel)).count();
            assert_eq!(p.active_voices(), expect, "trial {trial}: key {key} vel {vel}");
        }
    }
}

#[test]
fn sequence_round_robin_cycles_in_order() {
    let inst = melodic(
        (0..3).map(|i| sine(200.0 * (i + 1) as f32, 480)).collect(),
        (0..3).map(|i| zone(i, 480)).collect(),
        vec![slot((0, 127), (0.0, 1.0), &[0, 1, 2], RrMode::Cycle)],
    );
    let mut p = Pool::<8>::new(inst);
    p.prepare(RATE);
    let mut order = Vec::new();
    for i in 0..9u32 {
        p.note_on(Note { key: 60, velocity: 1.0, seed: i }, tag(60));
        order.push(p.last_take_of_slot(0).expect("a take played"));
        p.note_off(tag(60));
        run(&mut p, 2_000);
    }
    assert_eq!(order, vec![0, 1, 2, 0, 1, 2, 0, 1, 2]);
    p.reset();
    p.note_on(Note { key: 60, velocity: 1.0, seed: 0 }, tag(60));
    assert_eq!(p.last_take_of_slot(0), Some(0), "reset replays the sequence from its start");
}

#[test]
fn random_ranges_pick_by_the_seed_and_leave_gaps_silent() {
    let mut s = slot((0, 127), (0.0, 1.0), &[0, 1], RrMode::Random);
    s.rand = Box::new([(0.0, 0.4), (0.6, 1.0)]);
    let inst = melodic(vec![sine(300.0, 480), sine(500.0, 480)], vec![zone(0, 480), zone(1, 480)], vec![s]);
    let (mut silent, mut played) = (0, [0u32; 2]);
    for i in 0..3_000u32 {
        let mut p = Pool::<4>::new(inst.clone());
        p.prepare(RATE);
        p.note_on(Note { key: 60, velocity: 1.0, seed: stream(i, 4) }, tag(60));
        match p.last_take_of_slot(0) {
            _ if p.active_voices() == 0 => silent += 1,
            Some(t) => played[t] += 1,
            None => unreachable!(),
        }
    }
    let frac = |n: u32| n as f32 / 3_000.0;
    assert!((frac(silent) - 0.2).abs() < 0.04 && (frac(played[0]) - 0.4).abs() < 0.04 && (frac(played[1]) - 0.4).abs() < 0.04);
}

/// A sine whose period divides the loop exactly, so a correct loop is
/// seamless; `jump` measures the largest step between frames.
fn looped(xfade: u32, sustain: bool) -> Arc<Instrument> {
    let mut z = zone(0, 48_000);
    z.looping = Some(Loop { start: 12_000, end: 24_000, xfade, sustain });
    melodic(vec![sine(400.0, 48_000)], vec![z], vec![slot((0, 127), (0.0, 1.0), &[0], RrMode::NoRepeat)])
}

fn jump(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

#[test]
fn a_loop_wraps_without_a_step_at_unity_and_transposed() {
    for key in [60u8, 83] {
        let mut p = Pool::<4>::new(looped(0, false));
        p.prepare(RATE);
        p.note_on(Note { key, velocity: 1.0, seed: 1 }, tag(key));
        let out = run(&mut p, 96_000);
        assert!(p.active_voices() == 1, "a continuous loop rings while held");
        let ratio = 2f32.powf(f32::from(key - 60) / 12.0);
        // The source's own largest step at this rate, plus interpolation slack.
        let own = 0.5 * (core::f32::consts::TAU * 400.0 * ratio / RATE).sin() * 2.0;
        assert!(jump(&out[200..]) <= own * 1.05, "key {key}: jump {} vs {own}", jump(&out[200..]));
    }
}

#[test]
fn a_crossfaded_loop_holds_its_level_across_the_wrap() {
    let mut p = Pool::<4>::new(looped(2_400, false));
    p.prepare(RATE);
    p.note_on(Note { key: 60, velocity: 1.0, seed: 1 }, tag(60));
    let out = run(&mut p, 72_000);
    let level = |a: usize| 20.0 * rms(&out[a..a + 480]).log10();
    let reference = level(5_000);
    for w in (24_000..72_000 - 480).step_by(480) {
        assert!((level(w) - reference).abs() < 0.1, "window at {w}: {} dB vs {reference}", level(w));
    }
}

#[test]
fn a_sustain_loop_plays_on_to_the_end_after_release() {
    let mut p = Pool::<4>::new(looped(0, true));
    p.prepare(RATE);
    p.note_on(Note { key: 60, velocity: 1.0, seed: 1 }, tag(60));
    run(&mut p, 40_000);
    assert_eq!(p.active_voices(), 1);
    p.note_off(tag(60));
    // Released, the voice leaves the loop and its release (10 ms) ends it
    // long before the sample would.
    run(&mut p, 2_000);
    assert_eq!(p.active_voices(), 0);
    // A long release instead: the voice plays out the sample and ends at its end.
    let mut z = zone(0, 48_000);
    z.amp = Amp::Envelope(Ahdsr { release: 10.0, ..Ahdsr::SFZ });
    z.looping = Some(Loop { start: 12_000, end: 24_000, xfade: 0, sustain: true });
    let inst = melodic(vec![sine(400.0, 48_000)], vec![z], vec![slot((0, 127), (0.0, 1.0), &[0], RrMode::NoRepeat)]);
    let mut p = Pool::<4>::new(inst);
    p.prepare(RATE);
    p.note_on(Note { key: 60, velocity: 1.0, seed: 1 }, tag(60));
    run(&mut p, 30_000); // at 18 000 of the sample, inside the loop
    p.note_off(tag(60));
    let tail = run(&mut p, 31_000);
    let played = tail.iter().rposition(|x| x.abs() > 1e-6).expect("it played on");
    assert!((29_000..30_100).contains(&played), "ended at the sample's end: {played}");
}

#[test]
fn release_triggers_fade_with_the_time_held() {
    let mut rel = slot((0, 127), (0.0, 1.0), &[1], RrMode::NoRepeat);
    rel.trigger = Trigger::Release { decay_db: 6.0 };
    let mut rz = zone(1, 4_800);
    rz.one_shot = true;
    let inst = melodic(vec![sine(300.0, 96_000), sine(900.0, 4_800)], vec![zone(0, 96_000), rz], vec![slot((0, 127), (0.0, 1.0), &[0], RrMode::NoRepeat), rel]);
    let level_after = |held: usize| {
        let mut p = Pool::<8>::new(inst.clone());
        p.prepare(RATE);
        p.note_on(Note { key: 60, velocity: 1.0, seed: 1 }, tag(60));
        run(&mut p, held);
        p.note_off(tag(60));
        run(&mut p, 1_000); // the attack voice's 10 ms release passes
        rms(&run(&mut p, 960))
    };
    let (short, long) = (level_after(4_800), level_after(52_800));
    let db = 20.0 * (long / short).log10();
    assert!((db + 6.0).abs() < 0.3, "a second longer held is 6 dB quieter: {db}");
}

#[test]
fn a_group_chokes_the_voices_it_names() {
    let mut open = zone(0, 48_000);
    open.group = 1;
    open.off_by = 2;
    let mut closed = zone(1, 48_000);
    closed.group = 2;
    let other = zone(2, 48_000);
    let inst = melodic(
        vec![sine(300.0, 48_000), sine(500.0, 48_000), sine(700.0, 48_000)],
        vec![open, closed, other],
        vec![
            slot((60, 60), (0.0, 1.0), &[0], RrMode::NoRepeat),
            slot((61, 61), (0.0, 1.0), &[1], RrMode::NoRepeat),
            slot((62, 62), (0.0, 1.0), &[2], RrMode::NoRepeat),
        ],
    );
    let mut p = Pool::<8>::new(inst);
    p.prepare(RATE);
    p.note_on(Note { key: 60, velocity: 1.0, seed: 1 }, tag(60));
    p.note_on(Note { key: 62, velocity: 1.0, seed: 2 }, tag(62));
    run(&mut p, 480);
    p.note_on(Note { key: 61, velocity: 1.0, seed: 3 }, tag(61));
    run(&mut p, (0.007 * RATE) as usize);
    assert_eq!(p.active_voices(), 2, "the open hat is gone in 6 ms; the closed one and the other remain");
}

#[test]
fn the_pedal_holds_note_offs_until_it_lifts() {
    let inst = melodic(vec![sine(300.0, 96_000)], vec![zone(0, 96_000)], vec![slot((0, 127), (0.0, 1.0), &[0], RrMode::NoRepeat)]);
    let mut p = Pool::<4>::new(inst);
    p.prepare(RATE);
    p.sustain(true);
    p.note_on(Note { key: 60, velocity: 1.0, seed: 1 }, tag(60));
    run(&mut p, 480);
    p.note_off(tag(60));
    run(&mut p, 4_800);
    assert_eq!(p.active_voices(), 1, "held by the pedal");
    p.sustain(false);
    run(&mut p, 4_800);
    assert_eq!(p.active_voices(), 0, "released when it lifts");
}

#[test]
fn buses_carry_only_their_own_zones() {
    let mut b1 = zone(1, 4_800);
    b1.bus = 1;
    let inst = melodic(
        vec![sine(300.0, 4_800), sine(500.0, 4_800)],
        vec![zone(0, 4_800), b1],
        vec![slot((60, 60), (0.0, 1.0), &[0], RrMode::NoRepeat), slot((61, 61), (0.0, 1.0), &[1], RrMode::NoRepeat)],
    );
    assert_eq!(inst.buses, 2);
    let mut p = Pool::<4>::new(inst);
    p.prepare(RATE);
    p.note_on(Note { key: 61, velocity: 1.0, seed: 1 }, tag(61));
    let mut out = [[0.0f32; 2]; 2];
    let (mut main, mut aux) = (0.0f32, 0.0f32);
    for _ in 0..2_000 {
        p.tick_buses(&mut out);
        main += out[0][0].abs() + out[0][1].abs();
        aux += out[1][0].abs();
    }
    assert_eq!(main, 0.0, "bus 0 nulls");
    assert!(aux > 1.0);
}

#[test]
fn velocity_crossfades_hand_over_at_equal_power() {
    let mut soft = slot((0, 127), (0.0, 0.6), &[0], RrMode::NoRepeat);
    soft.xfade = VelXfade { fade_in: (0.0, 0.0), fade_out: (0.4, 0.6), power: true };
    let mut hard = slot((0, 127), (0.4, 1.0), &[1], RrMode::NoRepeat);
    hard.xfade = VelXfade { fade_in: (0.4, 0.6), fade_out: (1.0, 1.0), power: true };
    for v in [0.41f32, 0.45, 0.5, 0.55, 0.59] {
        let power = soft.xfade.gain(v).powi(2) + hard.xfade.gain(v).powi(2);
        assert!((power - 1.0).abs() < 1e-5, "{v}: {power}");
    }
}

#[test]
fn an_invalid_instrument_is_refused_with_its_reason() {
    let mut z = zone(0, 480);
    z.looping = Some(Loop { start: 100, end: 600, xfade: 0, sustain: false });
    let spec = ArticulationSpec {
        name: "keys".into(),
        piece: 0,
        layering: Layering::Ranges,
        slots: vec![slot((0, 127), (0.0, 1.0), &[0], RrMode::NoRepeat)],
    };
    let e = Instrument::build("bad", vec![sine(300.0, 480)], vec![z], vec![spec]).expect_err("a loop past the zone");
    assert!(e.0.contains("loop"), "{e}");
}
