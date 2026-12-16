//! Chime's expression, through the real wrappers and rendered:
//!
//! The player's controllers through the real VST3 and CLAP wrappers
//! (sustain, pitch bend, the mod wheel and aftertouch; docs/controls.md),
//! by stave-test's shared suite.
//!
//! Per-note expression, rendered and measured:
//! * a C4 + G4 chord where only C4 bends +2 semitones sounds D4 and G4,
//!   and nothing at C4 — and is the bent C4 alone plus G4 alone,
//!   sample for sample (the bend touched one voice);
//! * pressure scales the sustain from −18 dB (none) to 0 dB (full) and
//!   never the attack; a note with no expression is unchanged;
//! * timbre blends sine (0) to saw (1);
//! * the same score through MPE MIDI, and through stave-host as CLAP
//!   (note expressions) and as a VST3 (note expression values), renders
//!   the same as the direct one.

stave_test::expression_tests!(stave_chime_vst3);

use stave::mpe::Decoder;
use stave::{Event, NoteEvent, NoteExpressionKind as X, NoteRef};
use stave_chime_vst3::Chime;
use stave_test::PluginHarness;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;
const C4: f64 = 261.625_6;
const D4: f64 = 293.664_8;
const G4: f64 = 391.995_4;

fn on(key: i16, id: i32) -> Event {
    Event::note(0, NoteEvent::on(key, 1.0).with_id(id))
}

fn x(id: i32, kind: X, value: f32) -> Event {
    Event::note_expression(0, NoteRef::id(id), kind, value)
}

/// Render `blocks` blocks of channel 0 (and 1), `events` given as
/// (block, event); knobs set as `set`.
fn render_both(set: &[(&str, f64)], events: &[(usize, Event)], blocks: usize) -> [Vec<f32>; 2] {
    let mut h = set
        .iter()
        .fold(
            PluginHarness::<Chime>::builder()
                .sample_rate(FS)
                .block_size(BLOCK),
            |b, (n, v)| b.set(n, *v),
        )
        .build();
    let mut out = [Vec::new(), Vec::new()];
    for b in 0..blocks {
        let evs: Vec<Event> = events
            .iter()
            .filter(|(eb, _)| *eb == b)
            .map(|(_, e)| *e)
            .collect();
        h.process(&evs);
        for (c, o) in out.iter_mut().enumerate() {
            o.extend_from_slice(&h.outputs()[c]);
        }
    }
    out
}

fn render(set: &[(&str, f64)], events: &[(usize, Event)], blocks: usize) -> Vec<f32> {
    let [l, _] = render_both(set, events, blocks);
    l
}

/// A sustaining patch: the default chime decays to silence.
const HELD: [(&str, f64); 2] = [("sustain", 1.0), ("decay", 50.0)];

fn mag_at(w: &[f32], hz: f64) -> f64 {
    let n = w.len() as f64;
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (i, &v) in w.iter().enumerate() {
        // Hann-windowed, so a neighbour's skirt does not read as a tone.
        let win = 0.5 - 0.5 * (core::f64::consts::TAU * i as f64 / n).cos();
        let ph = core::f64::consts::TAU * hz * i as f64 / f64::from(FS);
        re += f64::from(v) * win * ph.cos();
        im += f64::from(v) * win * ph.sin();
    }
    (re * re + im * im).sqrt() / n
}

fn rms(w: &[f32]) -> f64 {
    (w.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / w.len() as f64).sqrt()
}

#[test]
fn a_chord_where_only_c4_bends_sounds_d4_and_g4() {
    let score = [(0, on(60, 1)), (0, on(67, 2)), (8, x(1, X::Pitch, 2.0))];
    let chord = render(&HELD, &score, 100);
    let late = &chord[20_000..];
    let (c, d, g) = (mag_at(late, C4), mag_at(late, D4), mag_at(late, G4));
    assert!(d > 0.01 && g > 0.01, "D4 {d:.2e} G4 {g:.2e}");
    // Nothing is left at C4 but what a played D4 + G4 shows there (the
    // analysis window's skirt): the bent note is a D4.
    let played = render(&HELD, &[(0, on(62, 1)), (0, on(67, 2))], 100);
    let skirt = mag_at(&played[20_000..], C4);
    assert!(
        (c - skirt).abs() < 0.01 * skirt,
        "C4 {c:.3e} vs a played D4 + G4's {skirt:.3e}"
    );
    // Null: the chord is the bent C4 alone plus G4 alone.
    let bent = render(&HELD, &[(0, on(60, 1)), (8, x(1, X::Pitch, 2.0))], 100);
    let g4 = render(&HELD, &[(0, on(67, 2))], 100);
    let worst = chord
        .iter()
        .zip(&bent)
        .zip(&g4)
        .map(|((a, b), c)| (a - b - c).abs())
        .fold(0.0f32, f32::max);
    assert!(worst <= 1e-6, "chord − C4 − G4 peaks at {worst:e}");
}

#[test]
fn a_note_with_no_expression_is_what_chime_always_played() {
    // The expressive voice with nothing touched runs the plain path:
    // these knobs and notes render the same with or without unrelated
    // expression for a note that is not sounding.
    let score = [
        (0, on(60, 1)),
        (3, on(64, 2)),
        (40, Event::note(0, NoteEvent::off(60, 0.0).with_id(1))),
    ];
    let plain = render(&[], &score, 120);
    let mut elsewhere = score.to_vec();
    elsewhere.extend([
        (5, x(99, X::Pitch, 7.0)),
        (6, x(99, X::Pressure, 0.0)),
        (7, x(99, X::Timbre, 1.0)),
    ]);
    assert_eq!(render(&[], &elsewhere, 120), plain);
}

#[test]
fn pressure_scales_the_sustain_never_the_attack() {
    let strike = |p: Option<f32>| {
        let mut score = vec![(0, on(69, 1))];
        score.extend(p.map(|p| (0, x(1, X::Pressure, p))));
        render(&HELD, &score, 60)
    };
    let (none, light, full) = (strike(None), strike(Some(0.0)), strike(Some(1.0)));
    // The attack (5 ms) is the same at any pressure.
    assert_eq!(&light[..240], &none[..240], "the strike is never cut");
    assert_eq!(full, none, "full pressure is 0 dB");
    let ratio = rms(&light[9_600..]) / rms(&none[9_600..]);
    let db = 20.0 * ratio.log10();
    assert!(
        (db + 18.0).abs() < 0.05,
        "no pressure sits at −18 dB: {db:.2} dB"
    );
}

#[test]
fn timbre_blends_sine_to_saw() {
    let second = |t: f32| {
        let out = render(&HELD, &[(0, on(57, 1)), (0, x(1, X::Timbre, t))], 60);
        let late = &out[9_600..];
        mag_at(late, 440.0) / mag_at(late, 220.0)
    };
    let (sine, half, saw) = (second(0.0), second(0.5), second(1.0));
    assert!(sine < 1e-3, "timbre 0 is a sine: 2nd harmonic {sine:.2e}");
    assert!(
        (saw - 0.5).abs() < 0.05,
        "timbre 1 is a saw (2nd harmonic at 1/2): {saw:.3}"
    );
    // Half way: half the saw's 2nd (1/π) over a whole sine's
    // fundamental plus half the saw's (1/2 + 1/π, in phase).
    let expect = (0.5 / core::f64::consts::PI) / (0.5 + 1.0 / core::f64::consts::PI);
    assert!(
        (half - expect).abs() < 0.02,
        "half way: {half:.3}, expected {expect:.3}"
    );
}

#[test]
fn volume_and_pan_place_the_note() {
    let [l, r] = render_both(
        &HELD,
        &[
            (0, on(69, 1)),
            (0, x(1, X::Pan, 1.0)),
            (0, x(1, X::Volume, 0.5)),
        ],
        40,
    );
    let [cl, _] = render_both(&HELD, &[(0, on(69, 1))], 40);
    assert!(
        rms(&l[4_800..]) < 1e-6,
        "panned hard right: the left is silent"
    );
    let gain = rms(&r[4_800..]) / rms(&cl[4_800..]);
    assert!(
        (gain - 0.5 * core::f64::consts::SQRT_2).abs() < 1e-3,
        "half volume, constant-power right: {gain}"
    );
}

#[test]
fn mpe_midi_plays_the_same_score() {
    // The chord again, as an MPE controller sends it: the lower zone,
    // each note on its own member channel, C4's bend on its channel.
    let mut d = Decoder::new();
    let mut by_block: Vec<(usize, Event)> = Vec::new();
    for (block, bytes) in [
        (0, [0xB0, 101, 0]),
        (0, [0xB0, 100, 6]),
        (0, [0xB0, 6, 15]),
        (0, [0x91, 60, 127]),
        (0, [0x92, 67, 127]),
        (8, [0xE1, 0x55, 0x42]),
    ] {
        d.midi1(0, bytes[0], bytes[1], bytes[2], &mut |e| {
            by_block.push((block, e))
        });
    }
    // The decoder's ids, and the 14-bit bend's exact semitones.
    let bend = (f64::from((0x42 << 7) | 0x55) - 8192.0) / 8191.0 * 48.0;
    let mpe = render(&HELD, &by_block, 60);
    let direct = render(
        &HELD,
        &[
            (0, on(60, 0)),
            (0, on(67, 1)),
            (8, x(0, X::Pitch, bend as f32)),
        ],
        60,
    );
    let worst = mpe
        .iter()
        .zip(&direct)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(
        worst <= 1e-6,
        "MPE and the direct score differ by {worst:e}"
    );
}

/// The chord with C4 bent +2 st, played by stave-host through `p`'s
/// own per-note input, against the direct render: the worst difference.
fn hosted_against_direct(p: &mut dyn stave_host::realtime::Processor) -> f32 {
    use stave_host::realtime::Block;
    let score = [(0, on(60, 1)), (0, on(67, 2)), (8, x(1, X::Pitch, 2.0))];
    let mut hosted = Vec::new();
    for b in 0..60 {
        let evs: Vec<Event> = score
            .iter()
            .filter(|(eb, _)| *eb == b)
            .map(|(_, e)| *e)
            .collect();
        let mut out = vec![vec![0.0f32; BLOCK]; p.layout().outputs];
        let mut outs: Vec<&mut [f32]> = out.iter_mut().map(|o| &mut o[..]).collect();
        p.process(&[], &mut outs, &Block::new(&evs, &[]));
        hosted.extend_from_slice(&out[0]);
    }
    let direct = render(&[], &score, 60);
    hosted
        .iter()
        .zip(&direct)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max)
}

fn host_config() -> stave_host::config::HostConfig {
    stave_host::config::HostConfig {
        max_block: std::num::NonZeroUsize::new(BLOCK).unwrap(),
        ..stave_host::config::HostConfig::default()
    }
}

#[test]
fn hosted_as_a_vst3_it_plays_the_same_score() {
    use stave_host::plugin::LoadedPlugin;
    let (mut p, _c) =
        LoadedPlugin::from_entry_points(stave_host::entry_points!(stave_chime_vst3), host_config())
            .expect("chime loads")
            .split();
    let worst = hosted_against_direct(&mut p);
    assert!(worst <= 1e-6, "VST3 note expression and direct differ by {worst:e}");
}

#[test]
fn hosted_as_clap_it_plays_the_same_score() {
    use stave_host::clap::ClapInstance;
    // SAFETY: Chime's `clap_entry` is a `clap_plugin_entry` (stave-clap
    // asserts its layout against the C header).
    let entry = unsafe { &*std::ptr::addr_of!(stave_chime_vst3::clap_entry).cast() };
    let (mut p, _c) = ClapInstance::from_entry(entry, host_config())
        .expect("chime opens as CLAP")
        .split();
    let worst = hosted_against_direct(&mut p);
    assert!(worst <= 1e-6, "CLAP note expression and direct differ by {worst:e}");
}
