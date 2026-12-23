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
