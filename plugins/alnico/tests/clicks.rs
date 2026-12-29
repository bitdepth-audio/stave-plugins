//! No clicks when a string is reused: a pick on a ringing string, a
//! new fret stealing a string, a release, a slide, a hammer-on. The coil's voltage is the
//! flux's derivative, so any step in the string's displacement comes
//! out as an impulse — broadband, most audible above 10 kHz, where a
//! guitar string has almost nothing of its own a few milliseconds in.
//!
//! The measure is the energy above 10 kHz in the 3 ms after the event,
//! against the same pick on a silent string: a re-pick, a steal or a
//! hammer may not add more than 1 dB; a release or a slide, which
//! strike nothing, must sit 40 dB under it.

use stave::{Event, NoteEvent};
use stave_alnico_vst3::Alnico;
use stave_test::PluginHarness;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;

fn on(key: i16, vel: f64) -> Event {
    Event::note(0, NoteEvent::on(key, vel))
}
fn off(key: i16) -> Event {
    Event::note(0, NoteEvent::off(key, 0.0))
}

/// Render `seconds` with round robin off (every pick alike); `events`
/// are (time in seconds, event).
fn render(set: &[(&str, f64)], events: &[(f64, Event)], seconds: f64) -> Vec<f32> {
    let mut h = set
        .iter()
        .fold(PluginHarness::<Alnico>::builder().sample_rate(FS).block_size(BLOCK).set("vary", 0.0), |b, (n, v)| {
            b.set(n, *v)
        })
        .build();
    let total = (seconds * f64::from(FS)) as usize;
    let mut out = Vec::with_capacity(total + BLOCK);
    let mut k = 0;
    for b in 0..total.div_ceil(BLOCK) {
        let mut now = Vec::new();
        while k < events.len() && at(events[k].0) < (b + 1) * BLOCK {
            let mut e = events[k].1;
            e.frame = at(events[k].0) - b * BLOCK;
            now.push(e);
            k += 1;
        }
        h.process(&now);
        out.extend_from_slice(&h.outputs()[0]);
    }
    out.truncate(total);
    out
}

fn at(s: f64) -> usize {
    (s * f64::from(FS)) as usize
}

/// Energy above 10 kHz in `[from, from + 3 ms)`: an eighth-order
/// Butterworth highpass (four biquads) run over the whole render, so
/// the window holds no filter start-up.
fn hf_energy(w: &[f32], from: usize) -> f64 {
    let fc = 10_000.0f64;
    let k = (core::f64::consts::PI * fc / f64::from(FS)).tan();
    let mut y: Vec<f64> = w.iter().map(|x| f64::from(*x)).collect();
    for i in 0..4 {
        let q = 1.0 / (2.0 * (core::f64::consts::PI * (2.0 * i as f64 + 1.0) / 16.0).sin());
        let norm = 1.0 / (1.0 + k / q + k * k);
        let (b0, b1, b2) = (norm, -2.0 * norm, norm);
        let (a1, a2) = (2.0 * (k * k - 1.0) * norm, (1.0 - k / q + k * k) * norm);
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        for s in &mut y {
            let x0 = *s;
            let y0 = b0 * x0 + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
            (x2, x1, y2, y1) = (x1, x0, y1, y0);
            *s = y0;
        }
    }
    y[from..from + at(0.003)].iter().map(|s| s * s).sum()
}

fn db(ratio: f64) -> f64 {
    10.0 * ratio.log10()
}

/// E2 picked again while it rings, against E2 picked on a silent string.
#[test]
fn a_pick_on_a_ringing_string_adds_no_click() {
    for (name, set) in [("pick", &[][..]), ("finger", &[("attack", 1.0)][..])] {
        let fresh = render(set, &[(0.0, on(40, 0.8))], 0.1);
        let again = render(set, &[(0.0, on(40, 0.8)), (0.5, on(40, 0.8))], 0.6);
        let excess = db(hf_energy(&again, at(0.5)) / hf_energy(&fresh, 0));
        assert!(excess <= 1.0, "{name}: re-picking a ringing E2 adds {excess:.1} dB above 10 kHz");
    }
}

/// F2 takes the low string from a ringing E2 (it fits nowhere else;
/// legato off, so it is a new pick), against F2 on a silent string.
#[test]
fn a_new_fret_stealing_a_string_adds_no_click() {
    let fresh = render(&[("legato", 0.0)], &[(0.0, on(41, 0.8))], 0.1);
    let stolen = render(&[("legato", 0.0)], &[(0.0, on(40, 0.8)), (0.5, on(41, 0.8))], 0.6);
    let excess = db(hf_energy(&stolen, at(0.5)) / hf_energy(&fresh, 0));
    assert!(excess <= 1.0, "stealing the E string for F2 adds {excess:.1} dB above 10 kHz");
}

/// Letting go of a ringing note damps it (the loss glides in): the
/// change itself has nothing above 10 kHz, 40 dB under a pick.
#[test]
fn a_release_adds_no_click() {
    let pick = hf_energy(&render(&[], &[(0.0, on(45, 0.8))], 0.1), 0);
    let out = render(&[], &[(0.0, on(45, 0.8)), (0.5, off(45))], 0.6);
    let level = db(hf_energy(&out, at(0.5)) / pick);
    assert!(level <= -40.0, "releasing a ringing A2: {level:.1} dB above 10 kHz against a pick");
}

/// A slide (E2 to A2 on the low string, no pick) moves the finger: the
/// pitch, where the pickup sits along the length and the string's
/// filters glide together, so its start is 40 dB under a pick above
/// 10 kHz.
#[test]
fn a_slide_adds_no_click() {
    let pick = hf_energy(&render(&[], &[(0.0, on(40, 0.8))], 0.1), 0);
    let out = render(&[("legato", 2.0)], &[(0.0, on(40, 0.8)), (0.5, on(45, 0.8))], 0.6);
    let level = db(hf_energy(&out, at(0.5)) / pick);
    assert!(level <= -40.0, "sliding E2 to A2: {level:.1} dB above 10 kHz against a pick");
}

/// A hammer-on (E2 to F#2) is a tap, no harder above 10 kHz than a
/// pick: the finger's landing glides the length over 2 ms.
#[test]
fn a_hammer_on_is_no_brighter_than_a_pick() {
    let pick = hf_energy(&render(&[], &[(0.0, on(40, 0.8))], 0.1), 0);
    let out = render(&[("legato", 1.0)], &[(0.0, on(40, 0.8)), (0.5, on(42, 0.8))], 0.6);
    let excess = db(hf_energy(&out, at(0.5)) / pick);
    assert!(excess <= 1.0, "hammering E2 to F#2 adds {excess:.1} dB above 10 kHz over a pick");
}
