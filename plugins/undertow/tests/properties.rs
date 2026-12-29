//! Undertow's OWN properties — what a sub divided out of the note
//! promises, measured through the whole plugin:
//! * MIX 0 is bit-exact dry; silence stays silent.
//! * The tracker names the note of a rich bass tone within 3 cents, and
//!   a new note within four of its periods.
//! * The sub lands on the INTERVAL: an octave down, two, a fifth, an
//!   octave up — exact ratios of the note.
//! * From a sawtooth (every harmonic) the octave down is as loud as the
//!   fundamental and as pure as from a sine.
//! * It follows a new note quickly and a bend continuously.
//! * It is the input's, not a synth's: it stops when the note stops,
//!   and a chord (no one note) draws it at least 20 dB under.
//! * ROOT is its dB on the note, boost or cut, and spares the harmonics.
//! * FLOOR is a 4-pole Butterworth: −3 dB at its corner, −36 dB an
//!   octave and a half under, flat above.
//! * Everything maxed on noise stays bounded.
//! * The output is the same however the host splits the blocks (a VST3
//!   host splits them at its automation points), and however many times
//!   it prepares the plugin first (a VST3 host prepares it at setup and
//!   again at activation).

use stave_test::PluginHarness;
use stave_undertow_vst3::{Undertow, UndertowTaps};

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;

type Set = Vec<(&'static str, f64)>;

/// Only the sub on the dry: no tube, bell or growl, the floor out of
/// the way.
fn clean() -> Set {
    vec![("sub", 1.0), ("drive", 0.0), ("root", 0.0), ("growl", 0.0), ("floor", 10.0), ("mix", 1.0), ("interval", 2.0)]
}

fn with(mut base: Set, more: &[(&'static str, f64)]) -> Set {
    for (n, v) in more {
        base.retain(|(m, _)| m != n);
        base.push((*n, *v));
    }
    base
}

fn harness(set: &Set) -> PluginHarness<Undertow> {
    set.iter().fold(PluginHarness::<Undertow>::builder().sample_rate(FS).block_size(BLOCK), |b, (n, v)| b.set(n, *v)).build()
}

/// The output, and the note tap after each block.
fn run(set: &Set, input: &[f32]) -> (Vec<f32>, Vec<f64>) {
    let mut h = harness(set);
    let (mut out, mut notes) = (Vec::with_capacity(input.len()), Vec::new());
    for chunk in input.chunks(BLOCK) {
        for ch in h.inputs_mut() {
            ch[..chunk.len()].copy_from_slice(chunk);
            ch[chunk.len()..].fill(0.0);
        }
        h.process(&[]);
        out.extend_from_slice(&h.outputs()[0][..chunk.len()]);
        notes.push(h.telemetry().value(UndertowTaps::NOTE_HZ).unwrap_or(0.0));
    }
    (out, notes)
}

/// What the sub (and anything else `set` adds) puts on the dry: the
/// output with SUB at its setting, less the output with SUB at 0.
fn added(set: &Set, input: &[f32]) -> Vec<f32> {
    let (a, _) = run(set, input);
    let (b, _) = run(&with(set.clone(), &[("sub", 0.0)]), input);
    a.iter().zip(&b).map(|(x, y)| x - y).collect()
}

fn secs(s: f32) -> usize {
    (s * FS) as usize
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// A bass-like tone: eight harmonics at 1/n, frequency `hz(t)`.
fn bass(n: usize, amp: f32, hz: impl Fn(f32) -> f32) -> Vec<f32> {
    let mut phase = 0.0f32;
    (0..n)
        .map(|i| {
            phase += hz(i as f32 / FS) / FS;
            phase -= phase.floor();
            let tau = std::f32::consts::TAU;
            amp * (1..=8).map(|k| (tau * k as f32 * phase).sin() / k as f32).sum::<f32>() * 0.6
        })
        .collect()
}

fn noise(n: usize, amp: f32) -> Vec<f32> {
    let mut s = 0x1234_5678u32;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s as f32 / u32::MAX as f32 * 2.0 - 1.0) * amp
        })
        .collect()
}

/// The magnitude of `x` at `f` Hz (Hann-windowed).
fn mag(x: &[f32], f: f32) -> f64 {
    let n = x.len();
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate() {
        let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos();
        let ph = 2.0 * std::f64::consts::PI * f64::from(f) * i as f64 / f64::from(FS);
        re += f64::from(*v) * w * ph.cos();
        im += f64::from(*v) * w * ph.sin();
    }
    re.hypot(im)
}

/// The strongest frequency in `x` between `lo` and `hi` Hz.
fn peak_hz(x: &[f32], lo: f32, hi: f32) -> f32 {
    let mut best = (lo, 0.0f64);
    let mut f = lo;
    while f < hi {
        let m = mag(x, f);
        if m > best.1 {
            best = (f, m);
        }
        f *= 1.002;
    }
    best.0
}

#[test]
fn mix_zero_is_bit_exact_dry() {
    let input = bass(24_000, 0.5, |_| 55.0);
    let (out, _) = run(&with(clean(), &[("mix", 0.0), ("drive", 1.0), ("growl", 1.0), ("root", 18.0)]), &input);
    for (i, x) in input.iter().enumerate() {
        assert!(x.to_bits() == out[i].to_bits(), "sample {i}");
    }
}

#[test]
fn silence_is_silent() {
    let (out, _) = run(&with(clean(), &[("growl", 1.0), ("root", 18.0)]), &vec![0.0; 48_000]);
    assert!(out.iter().all(|x| *x == 0.0), "made sound from nothing");
}

#[test]
fn the_tracker_names_the_note() {
    for hz in [31.0f32, 41.2, 55.0, 98.0, 146.8, 220.0, 440.0, 660.0] {
        let (_, notes) = run(&clean(), &bass(secs(0.6), 0.4, |_| hz));
        let heard = *notes.last().unwrap() as f32;
        let cents = 1200.0 * (heard / hz).log2();
        assert!(cents.abs() < 3.0, "{hz} Hz tracked as {heard:.2} Hz ({cents:+.1} cents)");
    }
}

#[test]
fn the_sub_lands_on_the_interval() {
    let input = bass(secs(1.2), 0.4, |_| 110.0);
    for (step, want) in [(0.0, 27.5f32), (1.0, 36.67), (2.0, 55.0), (3.0, 73.33), (6.0, 220.0)] {
        let sub = added(&with(clean(), &[("interval", step)]), &input);
        let hz = peak_hz(&sub[secs(0.5)..secs(1.2)], 20.0, 400.0);
        let cents = 1200.0 * (hz / want).log2();
        assert!(cents.abs() < 8.0, "interval {step}: the sub peaked at {hz:.2} Hz, expected {want}");
    }
}

/// How far below the sub's tone everything else in `x` is (dB).
fn distortion_db(x: &[f32], f: f32) -> f64 {
    // A Hann-windowed tone of amplitude A reads A·N/4 at its bin.
    let tone = mag(x, f) * 4.0 / x.len() as f64 / 2f64.sqrt();
    let all = f64::from(rms(x));
    let rest = (all * all - tone * tone).max(1e-30).sqrt();
    20.0 * (rest / tone).log10()
}

#[test]
fn the_octave_down_from_a_saw_is_as_loud_as_its_fundamental_and_pure() {
    // Eight harmonics at 1/n: the fundamental's amplitude is 0.4 · 0.6.
    let input = bass(secs(1.4), 0.4, |_| 110.0);
    let sub = added(&clean(), &input);
    let x = &sub[secs(0.7)..secs(1.4)];
    let level = mag(x, 55.0) * 4.0 / x.len() as f64;
    assert!((level / 0.24 - 1.0).abs() < 0.1, "the sub's amplitude {level:.3}, the fundamental's 0.24");
    let junk = distortion_db(x, 55.0);
    assert!(junk < -45.0, "everything but the octave down is only {junk:.1} dB under it");
}

#[test]
fn a_chord_draws_little_sub() {
    // Monophonic by nature: on a chord the tracker finds no one note
    // (or half-locks on the implied root) and PRESENCE keeps the sub
    // well under it.
    let (a, b, c) = (bass(secs(1.2), 0.3, |_| 110.0), bass(secs(1.2), 0.3, |_| 138.6), bass(secs(1.2), 0.3, |_| 164.8));
    let chord: Vec<f32> = (0..a.len()).map(|i| a[i] + b[i] + c[i]).collect();
    let sub = added(&clean(), &chord);
    let db = 20.0 * (rms(&sub[secs(0.6)..]) / rms(&chord[secs(0.6)..])).log10();
    assert!(db < -20.0, "a chord drew a sub only {:.1} dB under it", -db);
}

#[test]
fn a_new_note_is_named_within_four_of_its_periods() {
    for (from, to) in [(0.0f32, 110.0f32), (0.0, 220.0), (55.0, 110.0), (110.0, 55.0), (82.4, 123.5), (164.8, 82.4)] {
        let input: Vec<f32> = bass(secs(1.0), 0.4, |t| if t < 0.5 { from.max(1.0) } else { to })
            .into_iter()
            .enumerate()
            .map(|(i, v)| if i < secs(0.5) && from == 0.0 { 0.0 } else { v })
            .collect();
        let (_, notes) = run(&clean(), &input);
        let block = |b: usize| (b * BLOCK + BLOCK) as f32 / FS;
        let at = (0..notes.len())
            .find(|&b| block(b) > 0.5 && (1200.0 * (notes[b] as f32 / to).log2()).abs() < 10.0)
            .map(|b| block(b) - 0.5)
            .unwrap_or(f32::INFINITY);
        let periods = at * to;
        assert!(periods < 4.0 + 0.006 * to, "{from} → {to} Hz named after {:.1} ms ({periods:.1} periods)", at * 1000.0);
    }
}

#[test]
fn a_new_note_moves_the_sub_within_a_sixteenth() {
    // 110 Hz, then 165 Hz: from 40 ms on, the sub is at 82.5.
    let input = bass(secs(1.0), 0.4, |t| if t < 0.5 { 110.0 } else { 165.0 });
    let sub = added(&clean(), &input);
    let hz = peak_hz(&sub[secs(0.54)..secs(0.74)], 40.0, 120.0);
    assert!((hz - 82.5).abs() < 1.0, "after the change the sub was at {hz:.1} Hz, expected 82.5");
}

#[test]
fn a_bend_is_followed_continuously() {
    // A slow bend up a fifth: wherever it is, the sub is an octave under.
    let bend = |t: f32| 80.0 * 1.5f32.powf((t / 1.5).min(1.0));
    let input = bass(secs(1.5), 0.4, bend);
    let sub = added(&clean(), &input);
    for at in [0.6f32, 0.9, 1.2] {
        let x = &sub[secs(at)..secs(at) + 4_096];
        let mid = at + 2_048.0 / FS;
        let (hz, want) = (peak_hz(x, 25.0, 100.0), bend(mid) / 2.0);
        assert!((hz / want - 1.0).abs() < 0.03, "at {at} s the sub was {hz:.1} Hz, the note's half is {want:.1}");
    }
}

#[test]
fn the_sub_stops_when_the_note_does() {
    let mut input = bass(secs(1.5), 0.4, |_| 55.0);
    input[secs(0.8)..].fill(0.0);
    let sub = added(&clean(), &input);
    let (on, after) = (rms(&sub[secs(0.5)..secs(0.8)]), rms(&sub[secs(0.86)..secs(1.5)]));
    let db = 20.0 * (after / on).log10();
    assert!(db < -40.0, "60 ms after the note the sub was only {db:.1} dB down");
}

#[test]
fn root_is_its_db_on_the_note_boost_or_cut_and_spares_the_harmonics() {
    let tone = |hz: f32, i: usize| 0.2 * (std::f32::consts::TAU * hz * i as f32 / FS).sin();
    let input: Vec<f32> = (0..secs(1.2)).map(|i| tone(110.0, i) + tone(880.0, i)).collect();
    let set = with(clean(), &[("sub", 0.0), ("width", 2.0)]);
    let (flat, _) = run(&set, &input);
    let w = secs(0.6)..secs(1.2);
    for db in [12.0f64, -12.0] {
        let (bent, _) = run(&with(set.clone(), &[("root", db)]), &input);
        let gain = |f: f32| 20.0 * (mag(&bent[w.clone()], f) / mag(&flat[w.clone()], f)).log10();
        let (on, up) = (gain(110.0), gain(880.0));
        assert!((on - db).abs() < 0.5, "ROOT {db:+} gave {on:.2} dB on the note");
        assert!(up.abs() < 0.5, "ROOT {db:+} moved the third octave {up:.2} dB");
    }
}

#[test]
fn floor_is_a_four_pole_butterworth() {
    let at = |hz: f32| {
        let input: Vec<f32> = (0..secs(1.5)).map(|i| 0.3 * (std::f32::consts::TAU * hz * i as f32 / FS).sin()).collect();
        let (out, _) = run(&with(clean(), &[("sub", 0.0), ("floor", 60.0)]), &input);
        20.0 * (rms(&out[secs(0.8)..]) / rms(&input[secs(0.8)..])).log10()
    };
    let (corner, under, over) = (at(60.0), at(60.0 / 2.83), at(240.0));
    assert!((corner + 3.0).abs() < 0.3, "{corner:.2} dB at the corner");
    assert!((under + 36.0).abs() < 1.5, "{under:.2} dB an octave and a half under (−36 expected of 24 dB/oct)");
    assert!(over.abs() < 0.1, "{over:.2} dB two octaves over");
}

#[test]
fn everything_maxed_is_bounded() {
    let mut input = noise(secs(2.0), 0.9);
    input.extend(bass(secs(2.0), 0.9, |t| 30.0 + 200.0 * t));
    let set = with(clean(), &[("sub", 2.0), ("drive", 1.0), ("growl", 1.0), ("root", 18.0), ("width", 0.3), ("focus", 1.0), ("interval", 0.0)]);
    let (out, _) = run(&set, &input);
    // ROOT +18 dB is ×8 on the note, SUB 200% twice it again: the
    // ceiling is what those gains honestly reach, nothing runs away.
    let peak = out.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(out.iter().all(|x| x.is_finite()) && peak < 0.9 * 12.0, "peak {peak}");
}

/// The same render in blocks of `sizes` (cycled), each at most BLOCK.
fn run_split(set: &Set, input: &[f32], sizes: &[usize]) -> Vec<f32> {
    let mut h = harness(set);
    let mut out = Vec::with_capacity(input.len());
    let (mut at, mut i) = (0, 0);
    while at < input.len() {
        let n = sizes[i % sizes.len()].min(input.len() - at);
        i += 1;
        for ch in h.inputs_mut() {
            ch[..n].copy_from_slice(&input[at..at + n]);
        }
        h.process_frames(n, &[], &[]);
        out.extend_from_slice(&h.outputs()[0][..n]);
        at += n;
    }
    out
}

#[test]
fn the_output_is_the_same_however_the_blocks_are_split() {
    // A bend, so the tuning moves under every control-rate retune.
    let input = bass(secs(2.0), 0.5, |t| 55.0 * (1.0 + t));
    let set = with(clean(), &[("drive", 0.5), ("root", 6.0), ("growl", 0.5), ("floor", 30.0)]);
    let (whole, _) = run(&set, &input);
    let split = run_split(&set, &input, &[100, 37, 256, 1, 255, 64]);
    let worst = whole.iter().zip(&split).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(worst == 0.0, "split blocks differ from whole ones by up to {:.1} dBFS", 20.0 * worst.log10());
}

#[test]
fn preparing_again_changes_nothing() {
    let input = bass(secs(2.0), 0.5, |t| 55.0 * (1.0 + t));
    let set = with(clean(), &[("drive", 0.15)]);
    let (once, _) = run(&set, &input);
    let mut h = harness(&set);
    h.prepare(44_100.0, BLOCK);
    h.prepare(FS, BLOCK);
    let mut twice = Vec::with_capacity(input.len());
    for chunk in input.chunks(BLOCK) {
        for ch in h.inputs_mut() {
            ch[..chunk.len()].copy_from_slice(chunk);
            ch[chunk.len()..].fill(0.0);
        }
        h.process(&[]);
        twice.extend_from_slice(&h.outputs()[0][..chunk.len()]);
    }
    let worst = once.iter().zip(&twice).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(worst == 0.0, "prepared twice differs from once by up to {:.1} dBFS", 20.0 * worst.log10());
}
