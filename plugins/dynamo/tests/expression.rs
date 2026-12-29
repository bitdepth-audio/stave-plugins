//! Dynamo's per-note expression, rendered through the plugin harness.
stave_test::expression_tests!(stave_dynamo_vst3);

use stave::{Event, NoteEvent, NoteExpressionKind as X, NoteRef};
use stave_dynamo_vst3::Dynamo;
use stave_test::PluginHarness;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;

fn render(events: &[(usize, Event)]) -> Vec<f32> {
    let mut h = PluginHarness::<Dynamo>::builder()
        .sample_rate(FS)
        .block_size(BLOCK)
        .set("hum", 0.0)
        .set("bearing", 0.0)
        .set("clank", 0.0)
        .set("crackle", 0.0)
        .set("tension", 0.0)
        .build();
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

fn rms(w: &[f32]) -> f64 {
    (w.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / w.len() as f64).sqrt()
}

#[test]
fn per_note_pitch_moves_the_named_dynamo_voice() {
    let score = [
        (0, Event::note(0, NoteEvent::on(60, 1.0).with_id(1))),
        (4, Event::note_expression(0, NoteRef::id(1), X::Pitch, 2.0)),
    ];
    let bent = render(&score);
    let plain = render(&[(0, Event::note(0, NoteEvent::on(60, 1.0).with_id(1)))]);
    let (c4, d4) = (
        mag(&bent[20_000..], 261.6256),
        mag(&bent[20_000..], 293.6648),
    );
    let base_c4 = mag(&plain[20_000..], 261.6256);
    assert!(d4 > c4, "D4 {d4:.3e} should exceed C4 residual {c4:.3e}");
    assert!(c4 < base_c4 * 0.75, "C4 {c4:.3e} vs unbent {base_c4:.3e}");
}

#[test]
fn per_note_pressure_controls_each_notes_motor_drive() {
    let on = Event::note(0, NoteEvent::on(60, 1.0).with_id(1));
    let plain = render(&[(0, on)]);
    let closed = render(&[
        (0, on),
        (
            0,
            Event::note_expression(0, NoteRef::id(1), X::Pressure, 0.0),
        ),
    ]);
    let (a, b) = (rms(&plain[20_000..]), rms(&closed[20_000..]));
    assert!(a > b * 2.0, "open motor {a:.3e}, valve at floor {b:.3e}");
}

#[test]
fn per_note_timbre_changes_wire_damping() {
    let on = Event::note(0, NoteEvent::on(60, 1.0).with_id(1));
    let plain = render(&[(0, on)]);
    let bright = render(&[
        (0, on),
        (0, Event::note_expression(0, NoteRef::id(1), X::Timbre, 1.0)),
    ]);
    let distance = plain[12_000..]
        .iter()
        .zip(&bright[12_000..])
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f32>()
        .sqrt();
    assert!(distance > 0.1, "timbre rendered null {distance:.3e}");
}

// ---- The approved design's measures (thread m-7b9083b6) ----------

use stave::{ExpressionEvent, ExpressionKind};

/// Every output sample's bits, FNV-1a: a fingerprint that moves if
/// one sample does.
fn fingerprint(w: &[f32]) -> u64 {
    w.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, x| {
        (h ^ u64::from(x.to_bits())).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// A harness at `set` (LIFE quiet unless `set` says), playing `events`
/// (block, event) for `blocks`.
fn play(set: &[(&str, f64)], events: &[(usize, Event)], blocks: usize) -> Vec<f32> {
    let quiet = [
        ("hum", 0.0),
        ("bearing", 0.0),
        ("clank", 0.0),
        ("crackle", 0.0),
        ("tension", 0.0),
    ];
    let mut h = quiet
        .iter()
        .chain(set)
        .fold(
            PluginHarness::<Dynamo>::builder().sample_rate(FS).block_size(BLOCK),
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

fn on(key: i16, velocity: f64, id: i32) -> Event {
    Event::note(0, NoteEvent::on(key, velocity).with_id(id))
}

fn x(id: i32, kind: X, value: f32) -> Event {
    Event::note_expression(0, NoteRef::id(id), kind, value)
}

/// Brightness: the RMS of the first difference over the RMS, in Hz —
/// for a sum of sines, the energy-weighted mean frequency.
fn brightness(w: &[f32]) -> f64 {
    let d: f64 = w.windows(2).map(|p| f64::from(p[1] - p[0]).powi(2)).sum();
    let e: f64 = w.iter().map(|x| f64::from(*x).powi(2)).sum();
    (d / e.max(1e-30)).sqrt() * f64::from(FS) / core::f64::consts::TAU
}

/// The strongest frequency within ±`span` Hz of `near`, by golden
/// section on the single-bin DFT magnitude.
fn peak_hz(w: &[f32], near: f64, span: f64) -> f64 {
    let (mut a, mut b) = (near - span, near + span);
    let g = (5f64.sqrt() - 1.0) / 2.0;
    for _ in 0..60 {
        let (c, d) = (b - g * (b - a), a + g * (b - a));
        if mag(w, c) > mag(w, d) {
            b = d;
        } else {
            a = c;
        }
    }
    0.5 * (a + b)
}

/// The machine with no expression is the machine before it: each
/// contact mode (GRIND, STRIKE, BOW, with the escapement engaged and
/// the LIFE system on), a chord, fingerprinted on the engine before
/// this change (stave-plugins f5e81fc).
#[test]
fn the_machine_without_expression_plays_as_before() {
    const PINNED: [u64; 3] = [0xf342_60fd_9b14_dbcc, 0xa218_1d34_c818_9b6a, 0x5f5e_c048_eb6f_4c14];
    let score = [
        (0, on(48, 0.9, 1)),
        (0, on(55, 0.7, 2)),
        (2, on(64, 1.0, 3)),
        (40, Event::note(0, NoteEvent::off(48, 0.0).with_id(1))),
        (40, Event::note(0, NoteEvent::off(55, 0.0).with_id(2))),
        (40, Event::note(0, NoteEvent::off(64, 0.0).with_id(3))),
    ];
    let seen: Vec<u64> = (0..3)
        .map(|contact| {
            let mut h = PluginHarness::<Dynamo>::builder()
                .sample_rate(FS)
                .block_size(BLOCK)
                .set("contact", f64::from(contact))
                .set("chaos", 0.3)
                .set("sustain", 0.7)
                .set("couple", 0.4)
                .set("steam", 0.2)
                .build();
            let mut out = Vec::new();
            for block in 0..80 {
                let evs: Vec<_> = score
                    .iter()
                    .filter(|(b, _)| *b == block)
                    .map(|(_, e)| *e)
                    .collect();
                h.process(&evs);
                out.extend_from_slice(&h.outputs()[0]);
                out.extend_from_slice(&h.outputs()[1]);
            }
            fingerprint(&out)
        })
        .collect();
    assert_eq!(seen, PINNED);
}

/// KEYS is the same voice path as NOTE: the wheel and aftertouch in
/// KEYS null against the same gesture as one note's own timbre and
/// pressure in NOTE.
#[test]
fn keys_wheel_and_aftertouch_null_against_per_note_expression() {
    let patch = [("sustain", 0.9), ("chaos", 0.2)];
    let mut keys_set = patch.to_vec();
    keys_set.push(("expr source", 1.0));
    let keys = play(
        &keys_set,
        &[(0, on(57, 0.9, 1)), (6, wheel(0.8)), (12, aftertouch(0.6)), (24, wheel(0.1))],
        60,
    );
    let timbre = stave_dynamo_vst3::keys_timbre;
    let per_note = play(
        &patch,
        &[
            (0, on(57, 0.9, 1)),
            (6, x(1, X::Timbre, timbre(0.8))),
            (12, x(1, X::Pressure, 0.6)),
            (24, x(1, X::Timbre, timbre(0.1))),
        ],
        60,
    );
    let worst = keys
        .iter()
        .zip(&per_note)
        .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(worst <= 1e-6, "KEYS vs NOTE worst sample {worst:.3e}");
    let plain = play(&keys_set, &[(0, on(57, 0.9, 1))], 60);
    let moved = keys.iter().zip(&plain).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(moved > 1e-2, "the KEYS controllers must change the sound: {moved:.3e}");
}

/// PRESSURE is the note's own steam valve: in GRIND, a sustained note
/// at pressure 0 sits `press valve` (−18 dB) under pressure 1; the
/// attack is identical (the strike is never cut), and pressure 1 is the
/// untouched note exactly. (MASS 1 ms: the valve also scales the
/// rotor's torque, and a heavy rotor under a light touch is still
/// scooping up to pitch in the window — 4.5 dB more at 60 ms.)
#[test]
fn the_valve_closes_to_its_floor_after_the_attack() {
    let patch = [("sustain", 1.0), ("couple", 0.0), ("memory", 0.0), ("grit", 0.0), ("sag", 0.0), ("steam", 1.0), ("mass", 1.0)];
    let held = |p: Option<f32>| {
        let mut evs = vec![(0, on(57, 0.9, 1))];
        if let Some(p) = p {
            evs.push((0, x(1, X::Pressure, p)));
        }
        play(&patch, &evs, 200)
    };
    let (plain, open, shut) = (held(None), held(Some(1.0)), held(Some(0.0)));
    assert!(
        plain.iter().zip(&open).all(|(a, b)| a.to_bits() == b.to_bits()),
        "pressure 1 must be the untouched note"
    );
    // The default attack is 5 ms: 240 frames identical.
    assert!(
        plain[..240].iter().zip(&shut).all(|(a, b)| a.to_bits() == b.to_bits()),
        "the attack must not hear the valve"
    );
    let window = 24_000..48_000;
    let db = 20.0 * (rms(&shut[window.clone()]) / rms(&open[window])).log10();
    assert!((db + 18.0).abs() <= 0.5, "valve at pressure 0: {db:+.2} dB");
}

/// One boiler, each note's valve on it: leaning on a chord drains the
/// supply, and another note held beside it plays weaker than when the
/// chord's valves are shut.
#[test]
fn leaning_on_some_notes_starves_the_others() {
    let patch = [("sustain", 0.9), ("steam", 0.0), ("ring", 0.05), ("sag", 0.0), ("couple", 0.0), ("grit", 0.0)];
    let b_level = |p: f32| {
        let mut evs: Vec<(usize, Event)> = (0..6).map(|k| (0, on(36 + 2 * k as i16, 1.0, k + 1))).collect();
        evs.extend((0..6).map(|k| (0, x(k + 1, X::Pressure, p))));
        evs.push((0, on(79, 0.8, 99)));
        let out = play(&patch, &evs, 120);
        mag(&out[19_200..30_000], 783.9909)
    };
    let (shut, pressed) = (b_level(0.0), b_level(1.0));
    assert!(pressed < 0.9 * shut, "B with the chord pressed {pressed:.3e} vs shut {shut:.3e}");
}

/// TIMBRE is the wire's damping, felt to steel: brightness climbs
/// strictly across timbre 0 → 0.5 → 1, while the struck wire's
/// fundamental holds within 1 cent.
#[test]
fn timbre_brightens_the_wire_and_holds_its_pitch() {
    let patch = [("contact", 1.0), ("ring", 3.0), ("couple", 0.0), ("grit", 0.0), ("sag", 0.0), ("stiff", 0.0)];
    let at = |t: f32| play(&patch, &[(0, on(57, 1.0, 1)), (0, x(1, X::Timbre, t))], 120);
    let notes = [at(0.0), at(0.5), at(1.0)];
    let b: Vec<f64> = notes.iter().map(|w| brightness(&w[9_600..])).collect();
    assert!(b[0] < b[1] && b[1] < b[2], "{:.1} < {:.1} < {:.1} Hz", b[0], b[1], b[2]);
    let f: Vec<f64> = notes.iter().map(|w| peak_hz(&w[9_600..], 222.0, 8.0)).collect();
    for hz in &f {
        let cents = 1200.0 * (hz / f[1]).log2();
        assert!(cents.abs() < 1.0, "fundamentals {f:?}: {cents:+.3} cents");
    }
}

/// A note-on's own tuning is microtonal: +0.5 st sounds at the quarter
/// tone.
#[test]
fn a_quarter_tone_note_sounds_at_the_quarter_tone() {
    let patch = [("sustain", 1.0), ("couple", 0.0), ("grit", 0.0), ("sag", 0.0), ("stiff", 0.0)];
    let mut note = NoteEvent::on(57, 1.0).with_id(1);
    note.tuning = 0.5;
    let out = play(&patch, &[(0, Event::note(0, note))], 160);
    let want = 220.0 * 2f64.powf(0.5 / 12.0);
    let hz = peak_hz(&out[19_200..], want, 4.0);
    let cents = 1200.0 * (hz / want).log2();
    assert!(cents.abs() < 0.5, "{hz:.4} Hz is {cents:+.3} cents from {want:.4}");
}

/// A glide moves the body, not only the rotor: after a +7 st per-note
/// glide on a struck wire the ringing body sounds where the same wire
/// struck at the fifth does, within 5 cents.
#[test]
fn a_glide_retunes_the_ringing_wire() {
    let patch = [("contact", 1.0), ("ring", 4.0), ("couple", 0.0), ("grit", 0.0), ("sag", 0.0), ("stiff", 0.0)];
    let out = play(&patch, &[(0, on(57, 1.0, 1)), (8, x(1, X::Pitch, 7.0))], 120);
    let struck = play(&patch, &[(0, on(64, 1.0, 1))], 120);
    let fifth = 220.0 * 2f64.powf(7.0 / 12.0);
    let want = peak_hz(&struck[19_200..], fifth, 12.0);
    let hz = peak_hz(&out[19_200..], fifth, 12.0);
    let cents = 1200.0 * (hz / want).log2();
    assert!(cents.abs() < 5.0, "{hz:.3} Hz is {cents:+.2} cents from {want:.3}");
    assert!(mag(&out[19_200..], hz) > 4.0 * mag(&out[19_200..], 220.0), "the fifth must lead the old note");
}
