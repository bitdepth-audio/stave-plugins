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
