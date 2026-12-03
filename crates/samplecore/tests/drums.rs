//! The drum voice's own laws (moved here from Splinter's engine/, which
//! drumcore builds on): round robin never repeats and is a function of the seed,
//! micro-variation is seeded and bounded, velocity layers crossfade at
//! equal power, and the pool chokes and steals without dropping a hit.
//! Properties run over thousands of seeds; the set is synthetic so the
//! laws are the engine's, not the samples'.

use std::sync::Arc;

use samplecore::{layer_mix, stream, Hit, Instrument, KitArticulation, NoteTag, Pool, RoundRobin, Sample, Variation, Voicing};

const RATE: f32 = 48_000.0;

/// Takes that are told apart by their pitch: take t of layer l is a
/// decaying sine at 300·(1 + t) + 37·l Hz, `len` frames.
fn synthetic(layer: usize, takes: usize, len: usize) -> Vec<Sample> {
    (0..takes)
        .map(|t| {
            let hz = 300.0 * (1 + t) as f32 + 37.0 * layer as f32;
            Sample::mono(
                RATE,
                (0..len)
                    .map(|n| {
                        let x = n as f32 / RATE;
                        (core::f32::consts::TAU * hz * x).sin() * (-x * 20.0).exp()
                    })
                    .collect(),
            )
        })
        .collect()
}

/// A kit of `(layers, takes)` articulations in choke `groups`.
fn kit(spec: &[(usize, usize)], groups: &[u8]) -> Arc<Instrument> {
    let arts = spec
        .iter()
        .zip(groups)
        .enumerate()
        .map(|(i, (&(layers, takes), &choke))| KitArticulation {
            name: "test".into(),
            piece: i as u16,
            choke,
            layers: (0..layers).map(|l| synthetic(l, takes, 4_800)).collect(),
        })
        .collect();
    Arc::new(Instrument::kit("test", arts).expect("a valid kit"))
}

fn set(spec: &[(usize, usize)]) -> Arc<Instrument> {
    kit(spec, &vec![0; spec.len()])
}

fn hit(articulation: u16, velocity: f32, seed: u32) -> Hit {
    Hit { piece: articulation, articulation, velocity, position: 0.0, seed }
}

fn render<const V: usize>(d: &mut Pool<V>, frames: usize) -> Vec<f32> {
    (0..frames).map(|_| d.tick().0).collect()
}

#[test]
fn round_robin_never_repeats_immediately() {
    for takes in 2..=8 {
        let mut rr = RoundRobin::new();
        let mut last = None;
        for i in 0..20_000u32 {
            let pick = rr.next(takes, stream(i, takes as u32));
            assert!(pick < takes);
            assert_ne!(Some(pick), last, "{takes} takes: hit {i} repeated take {pick}");
            last = Some(pick);
        }
    }
}

#[test]
fn round_robin_plays_every_take_evenly() {
    for takes in [2usize, 3, 4, 6] {
        let mut rr = RoundRobin::new();
        let mut counts = vec![0u32; takes];
        let n = 60_000u32;
        for i in 0..n {
            counts[rr.next(takes, stream(i, 7))] += 1;
        }
        let expect = n as f32 / takes as f32;
        for (t, c) in counts.iter().enumerate() {
            assert!((*c as f32 - expect).abs() < 0.03 * expect, "{takes} takes: take {t} played {c} times, ~{expect}");
        }
    }
}

#[test]
fn round_robin_is_a_function_of_the_seeds() {
    let seeds: Vec<u32> = (0..5_000).map(|i| stream(i, 99)).collect();
    let run = || {
        let mut rr = RoundRobin::new();
        seeds.iter().map(|&s| rr.next(4, s)).collect::<Vec<_>>()
    };
    assert_eq!(run(), run());
    let mut one = RoundRobin::new();
    assert!(seeds.iter().all(|&s| one.next(1, s) == 0), "a single take is always take 0");
}

#[test]
fn variation_is_seeded_and_bounded() {
    let mut cents = Vec::new();
    for i in 0..10_000u32 {
        let seed = stream(i, 3);
        let v = Variation::of(seed, 1.0);
        assert_eq!(v, Variation::of(seed, 1.0), "the same seed varies the same way");
        assert!(v.cents.abs() <= Variation::MAX_CENTS);
        assert!((0.0..=Variation::MAX_ONSET_S).contains(&v.onset_s));
        assert!(v.tilt_db.abs() <= Variation::MAX_TILT_DB);
        assert!((v.decay - 1.0).abs() <= Variation::MAX_DECAY);
        assert!(v.gain_db.abs() <= Variation::MAX_GAIN_DB);
        assert_eq!(Variation::of(seed, 0.0), Variation::NONE, "depth 0 is the take as recorded");
        let half = Variation::of(seed, 0.5);
        assert!((half.cents - 0.5 * v.cents).abs() < 1e-5, "depth scales every axis");
        cents.push(v.cents.to_bits());
    }
    cents.sort_unstable();
    cents.dedup();
    assert!(cents.len() > 9_900, "seeds vary: {} distinct pitches of 10000", cents.len());
    // Each axis spans its range (no stuck stream).
    let span = |f: fn(&Variation) -> f32| {
        let xs: Vec<f32> = (0..2_000).map(|i| f(&Variation::of(stream(i, 11), 1.0))).collect();
        xs.iter().cloned().fold(f32::MIN, f32::max) - xs.iter().cloned().fold(f32::MAX, f32::min)
    };
    assert!(span(|v| v.cents) > 1.8 * Variation::MAX_CENTS);
    assert!(span(|v| v.onset_s) > 0.9 * Variation::MAX_ONSET_S);
    assert!(span(|v| v.tilt_db) > 1.8 * Variation::MAX_TILT_DB);
}

#[test]
fn velocity_layers_crossfade_at_equal_power() {
    for layers in 1..=7usize {
        let mut prev = layer_mix(layers, 0.0);
        let mut v = 0.0f32;
        while v <= 1.0 {
            let m = layer_mix(layers, v);
            assert!(m.upper == m.lower || m.upper == m.lower + 1);
            assert!(m.lower >= prev.lower, "layers never step down as velocity rises");
            let first = 1.0 / layers as f32;
            if v >= first {
                let power = m.lower_gain.powi(2) + m.upper_gain.powi(2);
                assert!((power - 1.0).abs() < 1e-4, "{layers} layers at {v}: power {power}");
            } else {
                assert!(m.lower == 0 && m.lower_gain <= 1.0);
            }
            // Continuity: what each layer contributes moves smoothly.
            let contrib = |m: &samplecore::LayerMix, l: usize| {
                (if m.lower == l { m.lower_gain } else { 0.0 }) + (if m.upper == l && m.upper != m.lower { m.upper_gain } else { 0.0 })
            };
            for l in 0..layers {
                assert!((contrib(&m, l) - contrib(&prev, l)).abs() < 0.02, "{layers} layers jump at {v}");
            }
            prev = m;
            v += 0.0005;
        }
        let top = layer_mix(layers, 1.0);
        assert_eq!((top.lower, top.lower_gain), (layers - 1, 1.0), "full velocity is the hardest layer alone");
    }
}

#[test]
fn the_same_performance_renders_identically() {
    let s = set(&[(3, 3), (2, 4)]);
    let play = || {
        let mut d = Pool::<8>::new(s.clone());
        d.prepare(RATE);
        let mut out = Vec::new();
        for i in 0..40u32 {
            d.trigger(hit((i % 2) as u16, 0.2 + 0.02 * i as f32, stream(i, 1)), NoteTag::NONE);
            out.extend(render(&mut d, 900));
        }
        out
    };
    let (a, b) = (play(), play());
    assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));
    assert!(a.iter().any(|x| x.abs() > 0.01));
}

#[test]
fn repeated_strokes_never_machine_gun() {
    // One take only, so every difference is the seeded variation.
    let s = set(&[(1, 1)]);
    let mut d = Pool::<4>::new(s);
    d.prepare(RATE);
    d.set_variation(1.0);
    let mut strokes = Vec::new();
    for i in 0..16u32 {
        d.trigger(hit(0, 1.0, stream(i, 5)), NoteTag::NONE);
        strokes.push(render(&mut d, 4_800));
    }
    for i in 1..strokes.len() {
        let diff: f32 = strokes[i].iter().zip(&strokes[i - 1]).map(|(a, b)| (a - b).abs()).sum();
        assert!(diff > 1.0, "stroke {i} repeats stroke {} (diff {diff})", i - 1);
    }
    // At depth 0 the single take is the recording, every time.
    let mut d = Pool::<4>::new(set(&[(1, 1)]));
    d.prepare(RATE);
    d.set_variation(0.0);
    d.trigger(hit(0, 1.0, 1), NoteTag::NONE);
    let a = render(&mut d, 4_800);
    d.trigger(hit(0, 1.0, 2), NoteTag::NONE);
    let b = render(&mut d, 4_800);
    assert_eq!(a, b);
}

#[test]
fn round_robin_reaches_the_voices() {
    let s = set(&[(1, 3)]);
    let mut d = Pool::<8>::new(s);
    d.prepare(RATE);
    let mut last = None;
    for i in 0..300u32 {
        d.trigger(hit(0, 1.0, stream(i, 8)), NoteTag::NONE);
        let take = d.last_take(0);
        assert_ne!(take, last, "hit {i} reused take {take:?}");
        last = take;
        render(&mut d, 1_000);
    }
}

#[test]
fn a_choke_group_damps_its_other_hits_within_40_ms() {
    let s = kit(&[(1, 1), (1, 1), (1, 1)], &[1, 1, 0]);
    let mut d = Pool::<8>::new(s);
    d.prepare(RATE);
    d.trigger(hit(0, 1.0, 1), NoteTag::NONE);
    d.trigger(hit(2, 1.0, 2), NoteTag::NONE); // not in the group: keeps ringing
    render(&mut d, 480);
    d.trigger(hit(1, 1.0, 3), NoteTag::NONE);
    render(&mut d, (0.041 * RATE) as usize);
    assert_eq!(d.level(0), 0.0, "the choked hit is silent after 40 ms");
    assert!(d.level(1) > 0.0 && d.level(2) > 0.0);
}

#[test]
fn a_full_pool_steals_the_quietest_and_drops_nothing() {
    let s = set(&[(2, 3)]);
    let mut d = Pool::<4>::new(s);
    d.prepare(RATE);
    for (i, v) in [0.9f32, 0.1, 0.8, 0.7].iter().enumerate() {
        d.trigger(hit(0, *v, i as u32 + 1), NoteTag::NONE);
    }
    render(&mut d, 10);
    assert_eq!(d.active_voices(), 4);
    d.trigger(hit(0, 1.0, 9), NoteTag::NONE); // steals the 0.1 hit
    render(&mut d, (0.003 * RATE) as usize);
    assert_eq!(d.active_voices(), 4, "the stolen slot restarted with the new hit");
    assert!(d.level(0) > 0.0);
}

#[test]
fn voicing_shapes_a_sounding_hit() {
    let s = set(&[(1, 1)]);
    let energy = |voicing: Voicing| {
        let mut d = Pool::<2>::new(s.clone());
        d.prepare(RATE);
        d.set_variation(0.0);
        d.set_voicing(0, voicing);
        d.trigger(hit(0, 1.0, 1), NoteTag::NONE);
        let (mut l, mut r) = (0.0f32, 0.0f32);
        for _ in 0..4_800 {
            let (a, b) = d.tick();
            l += a * a;
            r += b * b;
        }
        (l, r)
    };
    let centre = energy(Voicing::default());
    let left = energy(Voicing { pan: -1.0, ..Voicing::default() });
    assert!(left.1 < 1e-9 && (left.0 - centre.0 * 2.0).abs() < 0.01 * centre.0, "constant-power pan");
    let short = energy(Voicing { decay: 0.1, ..Voicing::default() });
    assert!(short.0 < 0.5 * centre.0, "decay closes the ring");
    let quiet = energy(Voicing { gain: 0.5, ..Voicing::default() });
    assert!((quiet.0 / centre.0 - 0.25).abs() < 0.01);
}
