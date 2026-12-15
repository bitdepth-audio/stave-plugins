//! Lodestone's OWN properties — what a ball on a spring over magnets
//! promises, measured through the whole plugin (follower → 4× region →
//! the ball → back down → mix). Everything arrives LATENCY late.
//! * MIX 0 is the dry, bit-exact (delayed); silence stays silent.
//! * With no magnet the ball is a clean resonant low-pass.
//! * A fixed field holds a quiet note at zero and lets a loud one through.
//! * A slow wave comes out a staircase on the wells.
//! * Silence after a note brings the ball home: no held offset.
//! * FOLLOW 100% gives the same level change at any input level.
//! * The grit is oversampled (8×): little lands off the harmonics.
//! * Everything maxed stays bounded.

use stave_lodestone_vst3::{Lodestone, LATENCY};
use stave_test::PluginHarness;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;
const LAT: usize = LATENCY as usize;

fn render(set: &[(&str, f64)], input: &[f32]) -> Vec<f32> {
    let mut h = set
        .iter()
        .fold(PluginHarness::<Lodestone>::builder().sample_rate(FS).block_size(BLOCK), |b, (n, v)| b.set(n, *v))
        .build();
    let mut out = Vec::with_capacity(input.len());
    for chunk in input.chunks(BLOCK) {
        for ch in h.inputs_mut() {
            ch[..chunk.len()].copy_from_slice(chunk);
            ch[chunk.len()..].fill(0.0);
        }
        h.process(&[]);
        out.extend_from_slice(&h.outputs()[0][..chunk.len()]);
    }
    out
}

fn secs(s: f32) -> usize {
    (s * FS) as usize
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-12).log10()
}

fn tone(n: usize, hz: f32, amp: f32) -> Vec<f32> {
    (0..n).map(|i| (std::f32::consts::TAU * hz * i as f32 / FS).sin() * amp).collect()
}

/// A plucked-string note: a decaying saw-ish tone, `amp` at its start.
fn pluck(n: usize, hz: f32, amp: f32) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let t = i as f32 / FS;
            let ph = (hz * t).fract();
            amp * (2.0 * ph - 1.0) * (-t * 3.0).exp()
        })
        .collect()
}

#[test]
fn mix_zero_is_the_dry_bit_exact() {
    let input = pluck(secs(0.5), 110.0, 0.8);
    let out = render(&[("mix", 0.0), ("magnet", 1.0), ("wobble", 6.0)], &input);
    for i in LAT..input.len() {
        assert!(out[i].to_bits() == input[i - LAT].to_bits(), "sample {i}");
    }
}

#[test]
fn silence_is_silent() {
    let out = render(&[("magnet", 1.0), ("drift", 1.0), ("follow", 1.0)], &vec![0.0f32; secs(1.0)]);
    assert!(out.iter().all(|x| *x == 0.0), "the ball moved with nothing pulling it");
}

#[test]
fn with_no_magnet_the_ball_is_a_clean_low_pass() {
    // PULL 16 kHz, damped: 200 Hz and 2 kHz pass at unity, and 200 Hz
    // arrives in time (the two-pole's phase lag there is a hair).
    for hz in [200.0, 2_000.0] {
        let input = tone(secs(0.5), hz, 0.5);
        let out = render(&[("magnet", 0.0), ("pull", 16_000.0), ("wobble", 0.7)], &input);
        let (a, b) = (secs(0.1), secs(0.5));
        let gain = db(rms(&out[a..b]) / rms(&input[a..b]));
        assert!(gain.abs() < 0.3, "{hz} Hz through an unmagnetised ball: {gain:+.2} dB");
    }
    let input = tone(secs(0.5), 200.0, 0.5);
    let out = render(&[("magnet", 0.0), ("pull", 16_000.0), ("wobble", 0.7)], &input);
    let (a, b) = (secs(0.1), secs(0.5));
    let err: Vec<f32> = (a..b).map(|i| out[i] - input[i - LAT]).collect();
    let e = db(rms(&err) / rms(&input[a..b]));
    assert!(e < -30.0, "200 Hz arrived changed: error {e:.1} dB");
}

#[test]
fn a_fixed_field_holds_a_quiet_note_and_lets_a_loud_one_through() {
    // Wells −20 dBFS apart (0.1), full strength: the hold is ±0.072.
    let set = [("magnet", 1.0), ("grid", -20.0), ("follow", 0.0), ("pull", 8_000.0), ("wobble", 0.7)];
    let level = |amp: f32| {
        let input = tone(secs(0.4), 220.0, amp);
        let out = render(&set, &input);
        db(rms(&out[secs(0.1)..]) / rms(&input[secs(0.1)..]))
    };
    let (quiet, loud) = (level(0.04), level(0.5));
    assert!(quiet < -24.0, "a note under the hold came through at {quiet:.1} dB");
    assert!(loud.abs() < 3.0, "a loud note came out at {loud:+.1} dB");
}

#[test]
fn a_slow_wave_comes_out_a_staircase() {
    // A 5 Hz wave across ±0.5 over wells 0.1 apart: the ball spends its
    // time near the wells, not spread evenly between them.
    let input = tone(secs(1.0), 5.0, 0.5);
    let d = 0.1f32;
    let grid = 20.0 * d.log10();
    let out = render(&[("magnet", 1.0), ("grid", f64::from(grid)), ("follow", 0.0), ("pull", 8_000.0), ("wobble", 0.7), ("drift", 0.0)], &input);
    let near = |x: &[f32]| x.iter().filter(|v| ((*v / d) - (*v / d).round()).abs() < 0.15).count() as f32 / x.len() as f32;
    let (wells, plain) = (near(&out[secs(0.2)..]), near(&input[secs(0.2)..]));
    assert!(wells > 0.8, "only {:.0}% of the ball's time sat near a well", 100.0 * wells);
    assert!(plain < 0.4, "the input itself already clusters ({plain})");
}

#[test]
fn silence_after_a_note_brings_the_ball_home() {
    for follow in [0.0, 1.0] {
        let mut input = pluck(secs(0.3), 82.0, 0.9);
        input.extend(vec![0.0f32; secs(0.2)]);
        let out = render(&[("magnet", 1.0), ("grid", -12.0), ("follow", follow), ("wobble", 0.6)], &input);
        let rest = out[secs(0.42)..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(rest < 1e-4, "FOLLOW {follow}: the ball stayed at {rest} after the note");
    }
}

#[test]
fn follow_keeps_the_texture_at_any_level() {
    // FOLLOW 100%: the wells scale with the playing, so the plugin's
    // level change is the same for a note at −30 and at −6 dBFS.
    let set = [("magnet", 0.9), ("grid", -18.0), ("follow", 1.0)];
    let change = |amp: f32| {
        let input = tone(secs(0.5), 220.0, amp);
        let out = render(&set, &input);
        db(rms(&out[secs(0.15)..]) / rms(&input[secs(0.15)..]))
    };
    let (quiet, loud) = (change(0.0316), change(0.5));
    assert!((quiet - loud).abs() < 1.5, "−30 dBFS changed by {quiet:+.1} dB, −6 dBFS by {loud:+.1} dB");
}

/// Power at `hz` in `x` (Hann-windowed DFT bin).
fn power(x: &[f32], hz: f64) -> f64 {
    let n = x.len();
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate() {
        let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
        let ph = std::f64::consts::TAU * hz * i as f64 / f64::from(FS);
        re += f64::from(*v) * w * ph.cos();
        im += f64::from(*v) * w * ph.sin();
    }
    re * re + im * im
}

#[test]
fn the_grit_lands_on_the_harmonics() {
    // A 3.1 kHz tone stuck hard (a high note, the worst case: its slips
    // are fastest). Every bin off the tone's harmonics — aliases folding
    // back, or the ball's own wandering — stays 45 dB under the tone, and
    // all of them together (every bin from 100 Hz to 22 kHz) 30 dB under it.
    let f0 = 3_100.0f64;
    let input = tone(secs(0.6), f0 as f32, 0.5);
    let set = [("magnet", 1.0), ("grid", -14.0), ("follow", 0.0), ("pull", 16_000.0), ("wobble", 0.7), ("drift", 0.0)];
    let out = render(&set, &input);
    let x = &out[secs(0.2)..secs(0.2) + 16_384];
    let tone_power = power(x, f0);
    let (mut worst, mut off) = (0.0f64, 0.0f64);
    let mut f = 100.0f64;
    while f < 22_000.0 {
        let k = f / f0;
        if (k - k.round()).abs() * f0 > 60.0 {
            let p = power(x, f);
            worst = worst.max(p);
            off += p;
        }
        f += 3.0;
    }
    let (spur, floor) = (10.0 * (worst / tone_power).log10(), 10.0 * (off / tone_power).log10());
    assert!(spur < -45.0, "an inharmonic spur at {spur:.1} dB");
    assert!(floor < -30.0, "the inharmonic floor sums to {floor:.1} dB");
}

#[test]
fn everything_maxed_is_bounded() {
    let input: Vec<f32> = pluck(secs(1.0), 55.0, 1.0).iter().zip(tone(secs(1.0), 2_600.0, 0.5)).map(|(a, b)| a + b).collect();
    let out = render(&[("magnet", 1.0), ("grid", -6.0), ("follow", 0.0), ("pull", 2_600.0), ("wobble", 6.0), ("drift", 1.0)], &input);
    let peak = out.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(out.iter().all(|x| x.is_finite()) && peak < 2.0, "peak {peak}");
}
