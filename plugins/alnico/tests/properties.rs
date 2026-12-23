//! Alnico's OWN laws — what makes it a guitar and not a synth, every
//! expectation measured off the rendered output:
//! * PITCH: note 69 is 440 Hz on the guitar, note 28 is 41.2 Hz on the
//!   bass — equal temperament on a real fretboard;
//! * SILENCE: no notes, BIT-zero out; a note starts at its exact sample;
//! * ONE NOTE PER STRING: a new fret on the same string stops the old
//!   note; a note on another string lets it ring;
//! * STIFFNESS: the upper partials run sharp (`k f₀ √(1 + B k²)`);
//! * THE PICKUP: the bridge pickup is thinner than the neck;
//! * THE HAND: palm mute and the release damp; velocity orders loudness
//!   and brightness; a hammer-on is softer than a pick; repeated picks
//!   differ (round robin) but stay alike.

use stave::{Event, ExpressionEvent, ExpressionKind, NoteEvent};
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

/// Render `seconds`; `events` are (time in seconds, event).
fn render(set: &[(&str, f64)], events: &[(f64, Event)], seconds: f64) -> Vec<f32> {
    let mut h = set
        .iter()
        .fold(PluginHarness::<Alnico>::builder().sample_rate(FS).block_size(BLOCK), |b, (n, v)| b.set(n, *v))
        .build();
    let total = (seconds * f64::from(FS)) as usize;
    let mut evs: Vec<(usize, Event)> = events.iter().map(|(t, e)| ((t * f64::from(FS)) as usize, *e)).collect();
    evs.sort_by_key(|(s, _)| *s);
    let mut out = Vec::with_capacity(total + BLOCK);
    let mut k = 0;
    for b in 0..total.div_ceil(BLOCK) {
        let mut now = Vec::new();
        while k < evs.len() && evs[k].0 < (b + 1) * BLOCK {
            let mut e = evs[k].1;
            e.frame = evs[k].0 - b * BLOCK;
            now.push(e);
            k += 1;
        }
        h.process(&now);
        out.extend_from_slice(&h.outputs()[0]);
    }
    out.truncate(total);
    out
}

/// The compatibility host case: five notes over 3.5 s, with `tone`
/// moving from its 10.0 default toward 5.0 once per 512-frame block.
/// Keep the 4.25 s tail because the NaNs appeared after the last release.
#[test]
fn host_pass_case_stays_finite_through_the_tone_ramp_and_tail() {
    let block = 512;
    let seconds = 4.0;
    let frames = ((seconds + 4.25) * f64::from(FS)) as usize;
    let notes = [
        (0.0, on(48, 0.8)),
        (1.0, off(48)),
        (1.0, on(60, 0.6)),
        (1.0, on(64, 0.6)),
        (1.0, on(67, 0.6)),
        (2.5, off(60)),
        (2.5, off(64)),
        (2.5, off(67)),
        (2.5, on(72, 1.0)),
        (3.5, off(72)),
    ];
    let mut events: Vec<(usize, Event)> = notes
        .iter()
        .map(|(time, event)| ((*time * f64::from(FS)) as usize, *event))
        .collect();
    events.sort_by_key(|(frame, _)| *frame);

    let mut h = PluginHarness::<Alnico>::builder()
        .sample_rate(FS)
        .block_size(block)
        .build();
    let mut output = Vec::with_capacity(frames);
    let mut next = 0;
    for b in 0..frames.div_ceil(block) {
        let frame = b * block;
        let ramp_t = (frame as f64 / (seconds * f64::from(FS))).min(1.0);
        h.set("tone", 10.0 - 5.0 * ramp_t);
        let mut now = Vec::new();
        while next < events.len() && events[next].0 < frame + block {
            let mut event = events[next].1;
            event.frame = events[next].0 - frame;
            now.push(event);
            next += 1;
        }
        h.process(&now);
        output.extend_from_slice(&h.outputs()[0]);
        output.extend_from_slice(&h.outputs()[1]);
    }
    let first_bad = output[..frames * 2].iter().position(|sample| !sample.is_finite());
    if let Some(index) = first_bad {
        let frame = index % frames;
        let ramp_t = ((frame / block * block) as f64 / (seconds * f64::from(FS))).min(1.0);
        panic!("host-pass Alnico case first produced non-finite output at frame {frame}, tone {:.3}", 10.0 - 5.0 * ramp_t);
    }
}

fn at(s: f64) -> usize {
    (s * f64::from(FS)) as usize
}

/// Single-bin correlation magnitude at `hz`.
fn mag_at(w: &[f32], hz: f64) -> f64 {
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (i, &x) in w.iter().enumerate() {
        let ph = core::f64::consts::TAU * hz * i as f64 / f64::from(FS);
        re += f64::from(x) * ph.cos();
        im += f64::from(x) * ph.sin();
    }
    (re * re + im * im).sqrt() / w.len() as f64
}

/// The strongest frequency within ±3 % of `hz`, by a fine scan.
fn peak_near(w: &[f32], hz: f64) -> f64 {
    let mut best = (0.0, hz);
    let mut f = hz * 0.97;
    while f < hz * 1.03 {
        let m = mag_at(w, f);
        if m > best.0 {
            best = (m, f);
        }
        f += hz * 0.0002;
    }
    best.1
}

fn rms(w: &[f32]) -> f64 {
    (w.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / w.len() as f64).sqrt()
}

#[test]
fn the_pitch_is_equal_temperament_on_guitar_and_bass() {
    let guitar = render(&[], &[(0.0, on(69, 0.8))], 1.0);
    let f = peak_near(&guitar[at(0.3)..], 440.0);
    assert!((1200.0 * (f / 440.0).log2()).abs() < 3.0, "A4 reads {f:.2} Hz");
    let bass = render(&[("instrument", 1.0)], &[(0.0, on(28, 0.8))], 2.0);
    let f = peak_near(&bass[at(0.8)..], 41.203);
    assert!((1200.0 * (f / 41.203).log2()).abs() < 3.0, "E1 on the bass reads {f:.2} Hz");
}

#[test]
fn no_notes_is_bit_zero_and_a_note_starts_on_its_sample() {
    let out = render(&[], &[], 0.5);
    assert!(out.iter().all(|s| s.to_bits() == 0), "silence must be bit-zero");
    let start = 3 * BLOCK + 101;
    let ev = Event::note(101, NoteEvent::on(52, 0.8));
    let mut h = PluginHarness::<Alnico>::builder().sample_rate(FS).block_size(BLOCK).build();
    let mut out = Vec::new();
    for b in 0..6 {
        h.process(if b == 3 { core::slice::from_ref(&ev) } else { &[] });
        out.extend_from_slice(&h.outputs()[0]);
    }
    assert!(out[..start].iter().all(|s| *s == 0.0), "sound before the note");
    assert!(out[start..start + 32].iter().any(|s| s.abs() > 1e-4), "no sound at the note");
}

/// F2 can only be played on the low E string, so it takes the string
/// from E2 — the E2 stops. B2 lives on the A string, so E2 rings on.
#[test]
fn a_new_fret_on_the_same_string_stops_the_old_note() {
    let alone = render(&[], &[(0.0, on(40, 0.8))], 1.5);
    let same = render(&[], &[(0.0, on(40, 0.8)), (0.5, on(41, 0.8))], 1.5);
    let other = render(&[], &[(0.0, on(40, 0.8)), (0.5, on(47, 0.8))], 1.5);
    let e2 = |w: &[f32]| mag_at(&w[at(0.9)..], 82.407);
    let (a, s, o) = (e2(&alone), e2(&same), e2(&other));
    assert!(s < 0.1 * a, "E2 must stop when F2 takes its string: {s:.2e} vs {a:.2e}");
    assert!(o > 0.5 * a, "E2 must ring on under B2 on the A string: {o:.2e} vs {a:.2e}");
}

/// The low E's 12th partial sits sharp of 12 f₀ (a stiff string).
#[test]
fn the_upper_partials_run_sharp() {
    let out = render(&[("position", 0.0)], &[(0.0, on(40, 0.9))], 1.2);
    let w = &out[at(0.1)..];
    let f1 = peak_near(w, 82.407);
    let f12 = peak_near(w, 12.0 * f1);
    let cents = 1200.0 * (f12 / (12.0 * f1)).log2();
    assert!((2.0..40.0).contains(&cents), "partial 12 is {cents:.1} cents from 12 f1");
}

/// The bridge pickup sits close to the bridge, where the low partials
/// barely move: against the 5th–10th partials, the fundamental and
/// octave are well down from where the neck pickup has them.
#[test]
fn the_bridge_pickup_is_thinner_than_the_neck() {
    let note = [(0.0, on(45, 0.8))];
    let body = |set: &[(&str, f64)]| {
        let out = render(set, &note, 0.8);
        let w = &out[at(0.1)..];
        let low: f64 = (1..=2).map(|k| mag_at(w, 110.0 * f64::from(k)).powi(2)).sum();
        let high: f64 = (5..=10).map(|k| mag_at(w, 110.0 * f64::from(k)).powi(2)).sum();
        10.0 * (low / high).log10()
    };
    let (bridge, neck) = (body(&[("position", 2.0), ("coil", 0.0)]), body(&[("position", 0.0), ("coil", 0.0)]));
    assert!(neck - bridge > 6.0, "low/high balance: bridge {bridge:.1} dB, neck {neck:.1} dB");
}

#[test]
fn the_palm_mute_and_the_release_damp_the_string() {
    let open = render(&[], &[(0.0, on(43, 0.8))], 1.5);
    let muted = render(&[("mute", 1.0)], &[(0.0, on(43, 0.8))], 1.5);
    let keyswitched = render(&[], &[(0.0, on(12, 0.5)), (0.0, on(43, 0.8))], 1.5);
    let released = render(&[], &[(0.0, on(43, 0.8)), (0.3, off(43))], 1.5);
    let late = |w: &[f32]| rms(&w[at(1.0)..at(1.5)]);
    let db = |a: f64, b: f64| 20.0 * (a / b).log10();
    assert!(db(late(&open), late(&muted)) > 15.0, "palm mute: {:.1} dB", db(late(&open), late(&muted)));
    assert!(db(late(&open), late(&keyswitched)) > 15.0, "the C0 keyswitch palms like the knob");
    assert!(db(late(&open), late(&released)) > 40.0, "a released note is damped");
}

/// Harder picks are louder, and brighter: the plectrum leaves the
/// string faster, so the upper partials (8th–12th) gain on the fundamental.
#[test]
fn velocity_orders_loudness_and_brightness() {
    let soft = render(&[], &[(0.0, on(45, 0.3))], 0.6);
    let hard = render(&[], &[(0.0, on(45, 1.0))], 0.6);
    let (s, h) = (rms(&soft[..at(0.5)]), rms(&hard[..at(0.5)]));
    assert!(h > 2.0 * s, "loudness {s:.4} vs {h:.4}");
    let tilt = |w: &[f32]| {
        let w = &w[at(0.05)..];
        let low = mag_at(w, 110.0).powi(2);
        let high: f64 = (8..=12).map(|k| mag_at(w, 110.0 * f64::from(k)).powi(2)).sum();
        10.0 * (high / low).log10()
    };
    let (ts, th) = (tilt(&soft), tilt(&hard));
    assert!(th > ts + 4.0, "upper partials re the fundamental: soft {ts:.1} dB, hard {th:.1} dB");
}

/// Overlapping notes on one string hammer on: no new pick, so the
/// second note's onset click is softer than the same note re-picked.
/// (F2 and G2 both live only on the low E string.)
#[test]
fn a_hammer_on_is_softer_than_a_pick() {
    let events = [(0.0, on(41, 0.8)), (0.4, on(43, 0.8)), (0.55, off(41))];
    let hammer = render(&[("legato", 1.0)], &events, 0.6);
    let picked = render(&[("legato", 0.0)], &events, 0.6);
    // The onset's click: the first difference (the attack's top end).
    let onset = |w: &[f32]| {
        let d: Vec<f32> = w[at(0.4)..at(0.42)].windows(2).map(|p| p[1] - p[0]).collect();
        rms(&d)
    };
    assert!(onset(&hammer) < 0.7 * onset(&picked), "hammer {:.4} vs pick {:.4}", onset(&hammer), onset(&picked));
    let g2 = mag_at(&hammer[at(0.45)..], 97.999);
    assert!(g2 > 3.0 * mag_at(&hammer[at(0.45)..], 87.307), "the hammered note sounds at G2");
}

/// Repeated identical picks are never bit-identical (round robin), and
/// stay within a few dB of each other (a player's spread: measured
/// on a real DI part, 1.3–2 dB standard deviation in peak level).
#[test]
fn repeated_picks_vary_a_little() {
    let events: Vec<(f64, Event)> =
        (0..4).flat_map(|i| [(0.5 * f64::from(i), on(45, 0.7)), (0.5 * f64::from(i) + 0.45, off(45))]).collect();
    let out = render(&[], &events, 2.0);
    let notes: Vec<&[f32]> = (0..4).map(|i| &out[at(0.5 * f64::from(i))..at(0.5 * f64::from(i) + 0.3)]).collect();
    for i in 1..4 {
        assert!(notes[i] != notes[0], "pick {i} is a copy of pick 0");
        let db = 20.0 * (rms(notes[i]) / rms(notes[0])).log10();
        assert!(db.abs() < 5.0, "pick {i} is {db:.1} dB from pick 0");
    }
}

/// The finger vibrato only ever bends the string up: the wheel raises
/// the mean pitch.
#[test]
fn the_wheel_vibrato_bends_upward() {
    let wheel = Event::expression(0, ExpressionEvent::new(ExpressionKind::Cc { cc: 1, value: 1.0 }));
    let plain = render(&[], &[(0.0, on(69, 0.8))], 1.0);
    let vib = render(&[], &[(0.0, on(69, 0.8)), (0.0, wheel)], 1.0);
    let up = mag_at(&vib[at(0.2)..], 440.0 * (0.3f64 / 12.0).exp2());
    let down = mag_at(&vib[at(0.2)..], 440.0 * (-0.3f64 / 12.0).exp2());
    assert!(up > 2.0 * down, "vibrato must lean sharp: up {up:.2e} down {down:.2e}");
    assert!(mag_at(&plain[at(0.2)..], 440.0) > 0.0);
}
