//! Fracture's OWN laws — the promises only this instrument can state,
//! each expectation derived from what the knob claims:
//! * SILENCE: no notes in, bit-zero out;
//! * a note sounds on both sides, at its pitch;
//! * the CEILING: the densest, hottest chord never leaves above 0 dBFS;
//! * VOWEL moves the formants: A's energy sits high in the low-mids, I's
//!   F1 drops and its F2 climbs;
//! * STUTTER chops at RATE (and at 0 it does not);
//! * SCATTER rings on after the voices stop (and at 0 it does not);
//! * DRIVE folds the wave denser without leaping in level;
//! * RELEASE rings for the time it says;
//! * every knob at either end, every note: finite output.

use stave::{Event, NoteEvent};
use stave_fracture_vst3::{Fracture, FractureParams};
use stave_measure::spectrum::goertzel;
use stave_test::PluginHarness;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;
/// The soft ceiling's knee (engine/mod.rs): below it, output is unity.
const KNEE: f32 = 0.7;

fn harness(set: &[(&str, f64)]) -> PluginHarness<Fracture> {
    set.iter()
        .fold(PluginHarness::<Fracture>::builder().sample_rate(FS).block_size(BLOCK), |b, (n, v)| b.set(n, *v))
        .build()
}

fn frames(s: f64) -> usize {
    (s * f64::from(FS)) as usize
}

fn on(at: f64, key: i16, vel: f64) -> Event {
    Event::note(frames(at), NoteEvent::on(key, vel))
}

fn off(at: f64, key: i16) -> Event {
    Event::note(frames(at), NoteEvent::off(key, 0.0))
}

/// Render `seconds` with `set` and `events`: both channels.
fn render(set: &[(&str, f64)], events: &[Event], seconds: f64) -> Vec<Vec<f32>> {
    harness(set).run(frames(seconds), events)
}

fn rms(w: &[f32]) -> f64 {
    (w.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / w.len().max(1) as f64).sqrt()
}

fn peak(w: &[f32]) -> f32 {
    w.iter().fold(0.0f32, |m, x| m.max(x.abs()))
}

/// Energy (Goertzel magnitude summed) over the harmonics of `hz` in a band.
fn band_energy(w: &[f32], f0: f64, lo: f64, hi: f64) -> f64 {
    let mut e = 0.0;
    let mut h = f0;
    while h < hi {
        if h >= lo {
            e += goertzel(w, h / f64::from(FS));
        }
        h += f0;
    }
    e
}

/// The plain voice: no chop, no echoes, no fold, no shimmer, no sub.
const PLAIN: &[(&str, f64)] = &[("stutter", 0.0), ("scatter", 0.0), ("drive", 0.0), ("shimmer", 0.0), ("sub", 0.0), ("detune", 0.0)];

#[test]
fn no_notes_is_bit_silence() {
    let out = render(&[], &[], 1.0);
    for ch in &out {
        assert!(ch.iter().all(|x| *x == 0.0), "an idle choir is silent");
    }
}

#[test]
fn a_note_sounds_on_both_sides_at_its_pitch() {
    let out = render(PLAIN, &[on(0.0, 57, 0.9)], 0.6);
    for ch in &out {
        let held = &ch[frames(0.1)..];
        assert!(rms(held) > 0.01, "the note sounds: rms {}", rms(held));
        // A3 = 220 Hz: its fundamental stands far above a quarter-tone off.
        let at = goertzel(held, 220.0 / f64::from(FS));
        let beside = goertzel(held, 226.4 / f64::from(FS));
        assert!(at > 8.0 * beside, "220 Hz {at:.3e} vs a quarter tone up {beside:.3e}");
    }
}

#[test]
fn the_densest_hottest_chord_stays_under_0_dbfs() {
    let hot = [("output", 12.0), ("drive", 1.0), ("shimmer", 1.0), ("sub", 1.0), ("scatter", 1.0), ("focus", 1.0), ("detune", 1.0)];
    let chord: Vec<Event> = [36i16, 43, 48, 55, 60, 64, 67, 72, 76, 79].iter().map(|k| on(0.0, *k, 1.0)).collect();
    for vowel in [0.0, 0.5, 1.0] {
        let mut set = hot.to_vec();
        set.push(("vowel", vowel));
        let out = render(&set, &chord, 1.5);
        for ch in &out {
            assert!(peak(ch) <= 1.0, "vowel {vowel}: peak {}", peak(ch));
            assert!(rms(ch) > 0.05, "and it is loud");
        }
    }
}

#[test]
fn a_moderate_chord_sits_below_the_ceiling() {
    // Gain staging: a four-note chord, mezzo, at the defaults, is well
    // under the knee — the ceiling is a safety, not the sound.
    let chord: Vec<Event> = [48i16, 55, 60, 64].iter().map(|k| on(0.0, *k, 0.7)).collect();
    let out = render(&[], &chord, 1.0);
    let p = peak(&out[0]).max(peak(&out[1]));
    assert!(p > 0.05 && p < KNEE, "peak {p}");
}

#[test]
fn vowel_moves_the_formants() {
    let f0 = 110.0;
    let sing = |vowel: f64| {
        let mut set = PLAIN.to_vec();
        set.extend([("vowel", vowel), ("focus", 0.8)]);
        let out = render(&set, &[on(0.0, 45, 0.9)], 0.8);
        out[0][frames(0.2)..].to_vec()
    };
    let a = sing(0.0);
    let i = sing(0.5);
    // F1: A at 730 Hz, I at 270 Hz.
    let low_a = band_energy(&a, f0, 200.0, 350.0) / band_energy(&a, f0, 600.0, 900.0);
    let low_i = band_energy(&i, f0, 200.0, 350.0) / band_energy(&i, f0, 600.0, 900.0);
    assert!(low_i > 3.0 * low_a, "I's first formant sits low: A {low_a:.3}, I {low_i:.3}");
    // F2: I at 2290 Hz, A at 1090 Hz.
    let high_a = band_energy(&a, f0, 2000.0, 2600.0) / band_energy(&a, f0, 950.0, 1250.0);
    let high_i = band_energy(&i, f0, 2000.0, 2600.0) / band_energy(&i, f0, 950.0, 1250.0);
    assert!(high_i > 3.0 * high_a, "I's second formant sits high: A {high_a:.3}, I {high_i:.3}");
}

/// The level in 5 ms windows: the gate's shape.
fn envelope(w: &[f32]) -> Vec<f64> {
    w.chunks(frames(0.005)).map(rms).collect()
}

#[test]
fn stutter_chops_at_rate() {
    let rate = 8.0;
    let chop = |depth: f64| {
        let mut set = PLAIN.to_vec();
        set.extend([("stutter", depth), ("rate", rate), ("edge", 0.6)]);
        let out = render(&set, &[on(0.0, 57, 0.9)], 1.2);
        envelope(&out[0][frames(0.2)..])
    };
    let full = chop(1.0);
    let (lo, hi) = full.iter().fold((f64::MAX, 0.0f64), |(a, b), v| (a.min(*v), b.max(*v)));
    assert!(lo < 0.05 * hi, "full stutter closes the gate: {lo:.2e} of {hi:.2e}");
    // It closes RATE times a second: count the falls through half.
    let mid = 0.5 * hi;
    let falls = full.windows(2).filter(|w| w[0] >= mid && w[1] < mid).count();
    let expected = (rate * 1.0) as usize; // one second of windows
    assert!(falls.abs_diff(expected) <= 1, "{falls} chops in a second at {rate} Hz");
    let none = chop(0.0);
    let (lo, hi) = none.iter().fold((f64::MAX, 0.0f64), |(a, b), v| (a.min(*v), b.max(*v)));
    assert!(lo > 0.7 * hi, "no stutter, no chop: {lo:.2e} of {hi:.2e}");
}

#[test]
fn scatter_rings_after_the_voices_stop() {
    let tail = |amount: f64| {
        let mut set = PLAIN.to_vec();
        set.extend([("scatter", amount), ("release", 20.0)]);
        let out = render(&set, &[on(0.0, 57, 0.9), off(0.3, 57)], 1.2);
        // 20 ms τ: the voice is ~−80 dB by 0.5 s; what remains is echo.
        (rms(&out[0][frames(0.55)..frames(0.9)]), rms(&out[1][frames(0.55)..frames(0.9)]))
    };
    let (l, r) = tail(0.8);
    assert!(l > 1e-3 && r > 1e-3, "echoes on both sides: {l:.2e} {r:.2e}");
    let (l, r) = tail(0.0);
    assert!(l < 1e-5 && r < 1e-5, "no scatter, no echoes: {l:.2e} {r:.2e}");
}

/// Peak over RMS: what a saturator lowers.
fn crest(w: &[f32]) -> f64 {
    f64::from(peak(w)) / rms(w).max(1e-12)
}

#[test]
fn drive_folds_the_wave_denser_without_leaping() {
    let play = |drive: f64| {
        let mut set = PLAIN.to_vec();
        set.extend([("drive", drive), ("focus", 0.0)]);
        let out = render(&set, &[on(0.0, 45, 0.9), on(0.0, 52, 0.9), on(0.0, 57, 0.9)], 0.6);
        out[0][frames(0.2)..].to_vec()
    };
    let clean = play(0.0);
    let folded = play(1.0);
    assert!(crest(&folded) < 0.85 * crest(&clean), "folding packs the wave: crest {:.2} vs {:.2}", crest(&folded), crest(&clean));
    let differs = clean.iter().zip(&folded).map(|(a, b)| f64::from(a - b).powi(2)).sum::<f64>().sqrt()
        / clean.iter().map(|a| f64::from(*a).powi(2)).sum::<f64>().sqrt();
    assert!(differs > 0.3, "the wave changes shape: {differs:.2}");
    let jump = 20.0 * (rms(&folded) / rms(&clean)).log10();
    assert!(jump.abs() < 9.0, "DRIVE moves the level {jump:.1} dB");
}

#[test]
fn release_rings_for_its_time() {
    let left = |release_ms: f64| {
        let mut set = PLAIN.to_vec();
        set.push(("release", release_ms));
        let out = render(&set, &[on(0.0, 57, 0.9), off(0.3, 57)], 1.5);
        let held = rms(&out[0][frames(0.2)..frames(0.3)]);
        let after = rms(&out[0][frames(0.5)..frames(0.6)]);
        after / held
    };
    // 50 ms τ: 0.2–0.3 s after the release, e^(−5) ≈ −43 dB.
    assert!(left(50.0) < 0.02, "short release dies: {}", left(50.0));
    // 1 s τ: still e^(−0.25) ≈ 0.78 of the level.
    assert!(left(1000.0) > 0.5, "long release rings: {}", left(1000.0));
}

#[test]
fn every_knob_at_either_end_stays_finite() {
    let table = FractureParams::default();
    let names: Vec<&'static str> = {
        use stave::prelude::Params;
        (0..table.count()).filter_map(|i| table.by_index(i)).map(|q| q.meta().name).filter(|n| *n != "bypass").collect()
    };
    let chord: Vec<Event> = [24i16, 60, 96, 127].iter().map(|k| on(0.0, *k, 1.0)).collect();
    for (i, name) in names.iter().enumerate() {
        for end in [0.0, 1.0] {
            let mut h = harness(&[]);
            let v = {
                use stave::prelude::Params;
                table.by_name(name).expect("declared").denormalize(end)
            };
            h.set(*name, v);
            let out = h.run(frames(0.3), &chord);
            for ch in &out {
                assert!(ch.iter().all(|x| x.is_finite() && x.abs() <= 1.0), "{name} (#{i}) at {end}: not finite or over");
            }
        }
    }
}
