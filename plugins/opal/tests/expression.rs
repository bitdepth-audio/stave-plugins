//! Opal's per-note expression, rendered through the plugin harness.
stave_test::expression_tests!(stave_opal_vst3);

use stave::{Event, NoteEvent, NoteExpressionKind as X, NoteRef};
use stave_opal_vst3::Opal;
use stave_test::PluginHarness;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;

fn render(events: &[(usize, Event)]) -> Vec<f32> {
    render_set(&[], events)
}

fn render_set(set: &[(&str, f64)], events: &[(usize, Event)]) -> Vec<f32> {
    let builder = set.iter().fold(
        PluginHarness::<Opal>::builder()
            .sample_rate(FS)
            .block_size(BLOCK)
            .set("algo", 7.0)
            .set("level 1", 1.0)
            .set("level 2", 0.0)
            .set("level 3", 0.0)
            .set("level 4", 0.0)
            .set("sustain 1", 0.9)
            .set("sustain 4", 0.9)
            .set("feedback", 0.25),
        |b, (name, value)| b.set(name, *value),
    );
    let mut h = builder.build();
    let mut out = Vec::new();
    for block in 0..100 {
        let evs: Vec<_> = events
            .iter()
            .filter(|(b, _)| *b == block)
            .map(|(_, e)| *e)
            .collect();
        h.process(&evs);
        out.extend_from_slice(&h.outputs()[0]);
    }
    out
}

fn mag(w: &[f32], hz: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, &v) in w.iter().enumerate() {
        let phase = core::f64::consts::TAU * hz * i as f64 / f64::from(FS);
        re += f64::from(v) * phase.cos();
        im += f64::from(v) * phase.sin();
    }
    (re * re + im * im).sqrt() / w.len() as f64
}

#[test]
fn per_note_pitch_moves_only_the_named_fm_voice() {
    let on = |key, id| Event::note(0, NoteEvent::on(key, 1.0).with_id(id));
    let score = [
        (0, on(60, 1)),
        (0, on(67, 2)),
        (4, Event::note_expression(0, NoteRef::id(1), X::Pitch, 2.0)),
    ];
    let chord = render(&score);
    let late = &chord[20_000..];
    let (c4, d4, g4) = (
        mag(late, 261.6256),
        mag(late, 293.6648),
        mag(late, 391.9954),
    );
    assert!(d4 > 0.01 && g4 > 0.01, "D4 {d4:.3e}, G4 {g4:.3e}");
    let unbent = render(&[(0, on(60, 1)), (0, on(67, 2))]);
    let base_c4 = mag(&unbent[20_000..], 261.6256);
    assert!(c4 < base_c4 * 0.1, "C4 {c4:.3e} vs unbent {base_c4:.3e}");
    assert!(d4 > c4 * 10.0, "D4 {d4:.3e} vs residual C4 {c4:.3e}");
}

#[test]
fn timbre_and_pressure_open_opal_feedback() {
    let on = Event::note(0, NoteEvent::on(69, 1.0).with_id(1));
    let patch = [
        ("algo", 3.0),
        ("ratio 2", 2.0),
        ("level 2", 0.7),
        ("level 4", 0.0),
        ("sustain 2", 0.9),
    ];
    let plain = render_set(&patch, &[(0, on)]);
    let bright = render_set(
        &patch,
        &[
            (0, on),
            (4, Event::note_expression(0, NoteRef::id(1), X::Timbre, 1.0)),
        ],
    );
    let pressure_patch = [("level 1", 0.0), ("level 4", 1.0)];
    let pressure_plain = render_set(&pressure_patch, &[(0, on)]);
    let pressed = render_set(
        &pressure_patch,
        &[
            (0, on),
            (
                4,
                Event::note_expression(0, NoteRef::id(1), X::Pressure, 1.0),
            ),
        ],
    );
    let window = 12_000..25_600;
    let distance = |a: &[f32], b: &[f32]| {
        a[window.clone()]
            .iter()
            .zip(&b[window.clone()])
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f32>()
            .sqrt()
    };
    let timbre_change = distance(&plain, &bright);
    let pressure_change = distance(&pressure_plain, &pressed);
    assert!(timbre_change > 0.1, "timbre null {timbre_change:.3e}");
    assert!(pressure_change > 0.1, "pressure null {pressure_change:.3e}");
}

// ---- The approved design's measures (thread m-7b9083b6) ----------

use stave::{ExpressionEvent, ExpressionKind, Plugin};
use stave_opal_vst3::OpalParams;

/// Every output sample's bits, FNV-1a: a fingerprint that moves if
/// one sample does.
fn fingerprint(w: &[f32]) -> u64 {
    w.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, x| {
        (h ^ u64::from(x.to_bits())).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// A harness at `set`, playing `events` (block, event) for `blocks`.
fn play(set: &[(&str, f64)], events: &[(usize, Event)], blocks: usize) -> Vec<f32> {
    let mut h = set
        .iter()
        .fold(
            PluginHarness::<Opal>::builder().sample_rate(FS).block_size(BLOCK),
            |b, (name, value)| b.set(name, *value),
        )
        .build();
    let mut out = Vec::new();
    for block in 0..blocks {
        let evs: Vec<_> = events
            .iter()
            .filter(|(b, _)| *b == block)
            .map(|(_, e)| *e)
            .collect();
        h.process(&evs);
        out.extend_from_slice(&h.outputs()[0]);
    }
    out
}

fn wheel(value: f64) -> Event {
    Event::expression(0, ExpressionEvent::new(ExpressionKind::Cc { cc: 1, value }))
}

fn aftertouch(value: f64) -> Event {
    Event::expression(0, ExpressionEvent::new(ExpressionKind::Pressure(value)))
}

/// Brightness: the RMS of the first difference over the RMS, in Hz —
/// for a sum of sines, the energy-weighted mean frequency (a centroid
/// that needs no FFT).
fn brightness(w: &[f32]) -> f64 {
    let d: f64 = w.windows(2).map(|p| f64::from(p[1] - p[0]).powi(2)).sum();
    let e: f64 = w.iter().map(|x| f64::from(*x).powi(2)).sum();
    (d / e.max(1e-30)).sqrt() * f64::from(FS) / core::f64::consts::TAU
}

/// The frequency of a near-pure tone from its positive zero crossings
/// (linearly interpolated), first to last.
fn zero_crossing_hz(w: &[f32]) -> f64 {
    let mut crossings = Vec::new();
    for i in 1..w.len() {
        let (a, b) = (f64::from(w[i - 1]), f64::from(w[i]));
        if a <= 0.0 && b > 0.0 {
            crossings.push(i as f64 - 1.0 + a / (a - b));
        }
    }
    let (first, last) = (crossings[0], crossings[crossings.len() - 1]);
    (crossings.len() - 1) as f64 * f64::from(FS) / (last - first)
}

/// The factory presets that existed before per-note expression, each
/// playing a chord with no expression, fingerprinted on the engine
/// before this change (stave-plugins f5e81fc): a note with no
/// expression plays exactly what Opal always played.
#[test]
fn every_factory_preset_without_expression_plays_as_before() {
    const PINNED: &[(&str, u64)] = &[
        ("INIT", 0x1c1ffb0d2a8d47ad),
        ("E PIANO", 0x6ab3634659477519),
        ("GLASS BELL", 0x6b5d05cc997f4251),
        ("FM BASS", 0x20655a664676bff1),
        ("BRASS", 0x152c6ff8a014c891),
        ("ORGAN", 0x18d2b0b977ac5f99),
        ("PLUCK", 0x2520f574c120d3b9),
        ("SPACE PAD", 0x5ed086d86a341e39),
        ("WOW MACHINE", 0x86da75a9cf291e05),
        ("FM WEATHER", 0x1480a81540751661),
        ("HOT CATHODE", 0x8d689807745fb4c5),
        ("RATCHET", 0x150d8a81062f1451),
        ("SYMPATHY BELLS", 0x5b6fff8052cb5bd1),
    ];
    let params = OpalParams::default();
    let score = [
        (0, Event::note(0, NoteEvent::on(60, 0.8).with_id(1))),
        (0, Event::note(0, NoteEvent::on(64, 0.6).with_id(2))),
        (3, Event::note(0, NoteEvent::on(67, 0.9).with_id(3))),
        (30, Event::note(0, NoteEvent::off(60, 0.0).with_id(1))),
        (30, Event::note(0, NoteEvent::off(64, 0.0).with_id(2))),
        (30, Event::note(0, NoteEvent::off(67, 0.0).with_id(3))),
    ];
    let mut seen = Vec::new();
    for preset in Opal::presets(&params) {
        let mut h = PluginHarness::<Opal>::builder()
            .sample_rate(FS)
            .block_size(BLOCK)
            .build();
        for (id, value) in &preset.values {
            h.set(*id, *value);
        }
        let mut out = Vec::new();
        for block in 0..60 {
            let evs: Vec<_> = score
                .iter()
                .filter(|(b, _)| *b == block)
                .map(|(_, e)| *e)
                .collect();
            h.process(&evs);
            out.extend_from_slice(&h.outputs()[0]);
            out.extend_from_slice(&h.outputs()[1]);
        }
        seen.push((preset.name, fingerprint(&out)));
    }
    for (name, want) in PINNED {
        let got = seen.iter().find(|(n, _)| n == name).map(|(_, h)| *h);
        assert_eq!(got, Some(*want), "{name} moved");
    }
}

/// KEYS is the same voice path as NOTE: the mod wheel and aftertouch
/// moved in KEYS null against the same gesture sent as one note's own
/// timbre (`keys_timbre`) and pressure in NOTE.
#[test]
fn keys_wheel_and_aftertouch_null_against_per_note_expression() {
    let patch = [("algo", 1.0), ("level 2", 0.6), ("level 4", 0.5), ("sustain 2", 0.8)];
    let on = Event::note(0, NoteEvent::on(57, 0.9).with_id(1));
    let mut keys_set = patch.to_vec();
    keys_set.push(("expr source", 1.0));
    let keys = play(
        &keys_set,
        &[(0, on), (6, wheel(0.7)), (12, aftertouch(0.8)), (20, wheel(0.2))],
        40,
    );
    let note = |kind, value| Event::note_expression(0, NoteRef::id(1), kind, value);
    let per_note = play(
        &patch,
        &[
            (0, on),
            (6, note(X::Timbre, stave_opal_vst3::keys_timbre(0.7))),
            (12, note(X::Pressure, 0.8)),
            (20, note(X::Timbre, stave_opal_vst3::keys_timbre(0.2))),
        ],
        40,
    );
    let worst = keys
        .iter()
        .zip(&per_note)
        .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(worst <= 1e-6, "KEYS vs NOTE worst sample {worst:.3e}");
    // And the wheel did move it (not two silent paths).
    let plain = play(&keys_set, &[(0, on)], 40);
    let moved = keys.iter().zip(&plain).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(moved > 1e-2, "the KEYS wheel must change the sound: {moved:.3e}");
}

/// A held note in KEYS takes the wheel's place on its note-on frame:
/// wheel first, then the note, sounds as the note with its timbre
/// given from its start.
#[test]
fn a_keys_note_starts_where_the_wheel_is() {
    let patch = [("algo", 1.0), ("level 2", 0.6), ("expr source", 1.0)];
    let on = Event::note(0, NoteEvent::on(57, 0.9).with_id(1));
    let later = play(&patch, &[(0, wheel(1.0)), (2, on)], 20);
    let note = Event::note_expression(0, NoteRef::id(1), X::Timbre, 1.0);
    let from_start = play(&patch[..2], &[(2, on), (2, note)], 20);
    let worst = later
        .iter()
        .zip(&from_start)
        .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(worst <= 1e-6, "worst sample {worst:.3e}");
}

/// A note-on's own tuning (MIDI 2.0, VST3, MPE's per-note pitch at
/// the start) is microtonal: +0.5 st sounds at the quarter tone.
#[test]
fn a_quarter_tone_note_sounds_at_the_quarter_tone() {
    let patch = [("algo", 7.0), ("level 2", 0.0), ("sustain 1", 1.0)];
    let mut on = NoteEvent::on(69, 1.0).with_id(1);
    on.tuning = 0.5;
    let out = play(&patch, &[(0, Event::note(0, on))], 120);
    let hz = zero_crossing_hz(&out[9_600..]);
    let want = 440.0 * 2f64.powf(0.5 / 12.0);
    let cents = 1200.0 * (hz / want).log2();
    assert!(cents.abs() < 0.5, "{hz:.4} Hz is {cents:+.3} cents from {want:.4}");
}

/// TIMBRE is the modulation index: brightness climbs strictly across
/// timbre 0 → 0.5 → 1, and `timbre index` 0 takes timbre out.
#[test]
fn timbre_opens_the_index_and_its_depth_scales_it() {
    let patch = [("algo", 1.0), ("level 2", 0.5), ("level 3", 0.3), ("sustain 2", 0.9)];
    let at = |depth: f64, t: f32| {
        let mut set = patch.to_vec();
        set.push(("timbre index", depth));
        let on = Event::note(0, NoteEvent::on(57, 0.8).with_id(1));
        let x = Event::note_expression(0, NoteRef::id(1), X::Timbre, t);
        brightness(&play(&set, &[(0, on), (0, x)], 60)[9_600..])
    };
    let (dark, voiced, bright) = (at(1.0, 0.0), at(1.0, 0.5), at(1.0, 1.0));
    assert!(dark < voiced && voiced < bright, "{dark:.1} < {voiced:.1} < {bright:.1} Hz");
    let (flat_dark, flat_bright) = (at(0.0, 0.0), at(0.0, 1.0));
    assert!(
        (flat_dark - flat_bright).abs() < 1e-6 * voiced,
        "depth 0: {flat_dark} vs {flat_bright}"
    );
}

/// PRESSURE is op 4's feedback on FORK: brightness climbs strictly
/// across pressure 0 → 0.5 → 1.
#[test]
fn pressure_grows_feedback_harmonics_on_fork() {
    let patch = [("algo", 1.0), ("level 2", 0.4), ("level 4", 0.6), ("feedback", 0.1), ("sustain 4", 0.9)];
    let at = |p: f32| {
        let on = Event::note(0, NoteEvent::on(57, 0.8).with_id(1));
        let x = Event::note_expression(0, NoteRef::id(1), X::Pressure, p);
        brightness(&play(&patch, &[(0, on), (0, x)], 60)[9_600..])
    };
    let (a, b, c) = (at(0.0), at(0.5), at(1.0));
    assert!(a < b && b < c, "{a:.1} < {b:.1} < {c:.1} Hz");
}

/// 16-bit velocity is smooth: 1024 consecutive velocities from MIDI
/// 100 give strictly rising brightness, and no step between neighbours
/// is more than twice its even share of the 7-bit step (one 7-bit step
/// spans 65535/127 ≈ 516 16-bit ones).
#[test]
fn sixteen_bit_velocity_brightens_without_steps() {
    let patch = [("algo", 1.0), ("level 2", 0.6), ("vel mod", 1.0), ("sustain 2", 0.9)];
    let at = |v: f64| {
        let on = Event::note(0, NoteEvent::on(57, v).with_id(1));
        brightness(&play(&patch, &[(0, on)], 12)[1_024..])
    };
    let (lo, hi) = (100.0 / 127.0, 101.0 / 127.0);
    let seven_bit_step = at(hi) - at(lo);
    assert!(seven_bit_step > 0.0, "a 7-bit step brightens: {seven_bit_step}");
    let first = (lo * 65_535.0).ceil() as u32;
    let mut last = at(f64::from(first) / 65_535.0);
    let mut largest = 0.0f64;
    for v in first + 1..first + 1024 {
        let now = at(f64::from(v) / 65_535.0);
        assert!(now > last, "velocity {v}/65535: {now} after {last}");
        largest = largest.max(now - last);
        last = now;
    }
    let share = seven_bit_step * 127.0 / 65_535.0;
    assert!(
        largest <= 2.0 * share,
        "largest 16-bit step {largest:.3e} vs 7-bit {seven_bit_step:.3e}"
    );
}
