//! The audition bench (ignored by default): MIDI phrases played on
//! Alnico, written to build/listen/alnico-*.wav — a riff, chords, a
//! bass line, palm-muted chugs, isolated notes for the reference
//! comparison, and the chugs and the riff through Anvil → Tolex and
//! Halo → Tolex. Run with
//! `cargo test -p stave-alnico-vst3 --test listen -- --ignored --nocapture`
//! (the dev profile: Anvil, Tolex and Halo link beside Alnico here, and
//! the release profile's fat LTO cannot merge four plugins' entry points).

use stave::{Event, ExpressionEvent, ExpressionKind, NoteEvent};
use stave_alnico_vst3::Alnico;
use stave_test::PluginHarness;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;

/// A phrase: events at times (seconds).
#[derive(Default)]
struct Phrase {
    events: Vec<(f64, Event)>,
}

impl Phrase {
    fn note(&mut self, at: f64, len: f64, key: i16, vel: f64) -> &mut Self {
        self.events.push((at, Event::note(0, NoteEvent::on(key, vel))));
        self.events.push((at + len, Event::note(0, NoteEvent::off(key, 0.0))));
        self
    }
    fn chord(&mut self, at: f64, len: f64, keys: &[i16], vel: f64) -> &mut Self {
        for &k in keys {
            self.note(at, len, k, vel);
        }
        self
    }
    fn x(&mut self, at: f64, kind: ExpressionKind) -> &mut Self {
        self.events.push((at, Event::expression(0, ExpressionEvent::new(kind))));
        self
    }
    fn bend(&mut self, at: f64, to: f64, over: f64) -> &mut Self {
        let steps = 24;
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            self.x(at + over * t, ExpressionKind::PitchBend(to * t));
        }
        self
    }
}

fn render(set: &[(&str, f64)], phrase: &Phrase, seconds: f64) -> Vec<f32> {
    let mut h = set
        .iter()
        .fold(PluginHarness::<Alnico>::builder().sample_rate(FS).block_size(BLOCK), |b, (n, v)| b.set(n, *v))
        .build();
    let total = (seconds * f64::from(FS)) as usize;
    let blocks = total.div_ceil(BLOCK);
    let mut evs: Vec<(usize, Event)> = phrase
        .events
        .iter()
        .map(|(t, e)| ((t * f64::from(FS)) as usize, *e))
        .collect();
    evs.sort_by_key(|(s, _)| *s);
    let mut out = Vec::with_capacity(blocks * BLOCK);
    let mut k = 0;
    for b in 0..blocks {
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

/// Run `input` through an effect plugin `P` (mono into both inputs).
fn through<P: stave::Plugin>(set: &[(&str, f64)], input: &[f32]) -> Vec<f32> {
    let mut h = set
        .iter()
        .fold(PluginHarness::<P>::builder().sample_rate(FS).block_size(BLOCK), |b, (n, v)| b.set(n, *v))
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

fn write(name: &str, x: &[f32]) {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/listen");
    std::fs::create_dir_all(dir).unwrap();
    let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    let rms = (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
    println!("{name:<34} peak {:+6.1} dBFS  rms {:+6.1} dBFS", 20.0 * peak.log10(), 20.0 * rms.log10());
    let file = format!("{dir}/alnico-{name}.wav");
    let audio = stave_host::wav::Audio { sample_rate: FS as u32, channels: vec![x.to_vec()] };
    stave_host::wav::write(std::path::Path::new(&file), &audio).unwrap();
}

/// A single-note riff in E minor pentatonic: picks, a hammer-on and
/// pull-off, a slide, a bend with vibrato, at 100 bpm.
fn riff() -> Phrase {
    let mut p = Phrase::default();
    let e = 0.15; // an eighth at 100 bpm
    let mut t = 0.2;
    for &(k, v, d) in &[(52, 0.8, 1.0), (55, 0.7, 1.0), (57, 0.75, 1.0), (59, 0.85, 1.0), (57, 0.6, 1.0), (55, 0.7, 1.0)] {
        p.note(t, e * d * 0.95, k, v);
        t += e * d;
    }
    // Hammer-on 57 → 59 (overlap), pull back off to 57.
    p.note(t, e * 3.0, 57, 0.8);
    p.note(t + e, e, 59, 0.6);
    t += e * 3.0;
    // Slide 59 → 64 (SLIDE keyswitch held).
    p.note(t - 0.01, e * 3.0, 14, 0.5);
    p.note(t, e * 1.2, 59, 0.85);
    p.note(t + e, e * 2.0, 64, 0.7);
    t += e * 3.0;
    // Bend 62 up a whole tone, then vibrato on the wheel.
    p.note(t, e * 8.0, 62, 0.9);
    p.bend(t + 0.12, 1.0, 0.22);
    p.x(t + 0.6, ExpressionKind::Cc { cc: 1, value: 0.7 });
    p.x(t + e * 8.0, ExpressionKind::Cc { cc: 1, value: 0.0 });
    p.bend(t + e * 8.0 + 0.01, 0.0, 0.01);
    t += e * 8.0 + 0.1;
    for &(k, v) in &[(64, 0.9), (62, 0.7), (59, 0.8), (57, 0.7), (55, 0.8), (52, 0.95)] {
        p.note(t, e * 0.9, k, v);
        t += e;
    }
    p.note(t, 2.5, 40, 0.95);
    p
}

/// Strummed open and barre chords, a bar each.
fn chords() -> Phrase {
    let mut p = Phrase::default();
    let voicings: [&[i16]; 5] = [
        &[40, 47, 52, 56, 59, 64], // E
        &[43, 47, 50, 55, 59, 67], // G
        &[48, 52, 55, 60, 64],     // C
        &[45, 52, 57, 60, 64],     // Am
        &[50, 57, 62, 66],         // D
    ];
    let mut t = 0.2;
    for v in voicings {
        p.chord(t, 0.55, v, 0.85);
        p.chord(t + 0.6, 0.25, v, 0.6);
        p.chord(t + 0.9, 0.9, v, 0.75);
        t += 1.9;
    }
    p
}

/// Drop-C palm-muted chugs with open power-chord accents (metalcore).
fn chugs() -> Phrase {
    let mut p = Phrase::default();
    let s = 0.1; // sixteenths at 150 bpm
    let mut t = 0.1;
    let pattern = [1, 1, 0, 1, 1, 0, 1, 0, 1, 1, 1, 0, 2, 0, 0, 0];
    for bar in 0..2 {
        for (i, &x) in pattern.iter().enumerate() {
            let at = t + i as f64 * s;
            match x {
                1 => {
                    p.note(at - 0.002, s * 0.9, 12, 0.5); // palm mute keyswitch
                    p.note(at, s * 0.8, 36, if i % 4 == 0 { 0.95 } else { 0.8 });
                }
                2 => {
                    let root = if bar == 0 { 39 } else { 42 };
                    p.chord(at, s * 3.8, &[root, root + 7, root + 12], 0.95);
                }
                _ => {}
            }
        }
        t += 16.0 * s;
    }
    p.chord(t, 2.0, &[36, 43, 48], 1.0);
    p
}

/// A fingerstyle bass line (E minor), quarter and eighth notes.
fn bass_line() -> Phrase {
    let mut p = Phrase::default();
    let q = 0.5; // quarters at 120 bpm
    let line: [(i16, f64, f64); 14] = [
        (28, 1.0, 0.9),
        (28, 0.5, 0.6),
        (35, 0.5, 0.75),
        (38, 1.0, 0.8),
        (40, 0.5, 0.7),
        (38, 0.5, 0.6),
        (33, 1.0, 0.85),
        (33, 0.5, 0.6),
        (40, 0.5, 0.7),
        (36, 1.0, 0.8),
        (35, 0.5, 0.7),
        (31, 0.5, 0.75),
        (28, 1.0, 0.9),
        (28, 2.0, 0.7),
    ];
    let mut t = 0.2;
    for (k, d, v) in line {
        p.note(t, q * d * 0.92, k, v);
        t += q * d;
    }
    p
}

#[test]
#[ignore = "writes audition WAVs to build/listen and prints levels; asserts nothing"]
fn audition() {
    let guitar = [("instrument", 0.0)];
    let riff_out = render(&guitar, &riff(), 9.0);
    write("guitar-riff", &riff_out);
    let neck = render(&[("instrument", 0.0), ("position", 0.0), ("coil", 0.0)], &riff(), 9.0);
    write("guitar-riff-neck-single", &neck);
    let chords_out = render(&guitar, &chords(), 10.0);
    write("guitar-chords", &chords_out);
    let chugs_out = render(&[("instrument", 0.0), ("tuning", 4.0)], &chugs(), 6.0);
    write("guitar-chugs-dropc", &chugs_out);
    let bass = render(&[("instrument", 1.0), ("attack", 1.0), ("position", 1.0), ("coil", 0.0)], &bass_line(), 8.5);
    write("bass-line-finger", &bass);
    let bass_pick =
        render(&[("instrument", 1.0), ("attack", 0.0), ("position", 2.0), ("coil", 0.0)], &bass_line(), 8.5);
    write("bass-line-pick", &bass_pick);

    // Through the rigs (both with their load-time defaults).
    // Rig renders are normalised to −1 dBFS peak (the heads' own output
    // levels run hot; the WAVs are for listening).
    let norm = |mut x: Vec<f32>| {
        let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-9);
        let g = 0.891 / peak;
        x.iter_mut().for_each(|v| *v *= g);
        x
    };
    let rig = |x: &[f32]| norm(through::<stave_tolex_vst3::Tolex>(&[], &through::<stave_anvil_vst3::Anvil>(&[], x)));
    write("guitar-chugs-dropc-anvil-tolex", &rig(&chugs_out));
    write("guitar-riff-anvil-tolex", &rig(&riff_out));
    let clean = |x: &[f32]| norm(through::<stave_tolex_vst3::Tolex>(&[], &through::<stave_halo_vst3::Halo>(&[], x)));
    write("guitar-chords-halo-tolex", &clean(&chords_out));
    write("guitar-riff-halo-tolex", &clean(&riff_out));
}

/// Isolated notes for the reference comparison (tools: the analysis
/// scripts read these): guitar E2, A2, D3, G3, B3 at three velocities,
/// a palm-muted C3, and bass E1, A1, C2, G2.
#[test]
#[ignore = "writes analysis WAVs to build/listen; asserts nothing"]
fn reference_notes() {
    for (name, set, key, vel, mute) in [
        ("note-guitar-e2-f", &[("instrument", 0.0)][..], 40, 0.95, false),
        ("note-guitar-e2-mf", &[("instrument", 0.0)][..], 40, 0.6, false),
        ("note-guitar-e2-p", &[("instrument", 0.0)][..], 40, 0.3, false),
        ("note-guitar-a2-mf", &[("instrument", 0.0)][..], 45, 0.7, false),
        ("note-guitar-g2-mf", &[("instrument", 0.0)][..], 43, 0.7, false),
        ("note-guitar-d3-mf", &[("instrument", 0.0)][..], 50, 0.7, false),
        ("note-guitar-g3-mf", &[("instrument", 0.0)][..], 55, 0.7, false),
        ("note-guitar-a3-mf", &[("instrument", 0.0)][..], 57, 0.7, false),
        ("note-guitar-c3-palm", &[("instrument", 0.0)][..], 48, 0.8, true),
        ("note-bass-e1-finger", &[("instrument", 1.0), ("attack", 1.0), ("coil", 0.0), ("position", 1.0)][..], 28, 0.8, false),
        ("note-bass-a1-finger", &[("instrument", 1.0), ("attack", 1.0), ("coil", 0.0), ("position", 1.0)][..], 33, 0.8, false),
        ("note-bass-c2-finger", &[("instrument", 1.0), ("attack", 1.0), ("coil", 0.0), ("position", 1.0)][..], 36, 0.8, false),
        ("note-bass-c1-finger", &[("instrument", 2.0), ("attack", 1.0), ("coil", 0.0), ("position", 1.0)][..], 24, 0.8, false),
    ] {
        let mut p = Phrase::default();
        if mute {
            p.note(0.099, 2.5, 12, 0.5);
        }
        p.note(0.1, 3.9, key, vel);
        write(name, &render(set, &p, 4.5));
    }
    // Repeated notes: the round robin (eight picks of the same A2).
    let mut p = Phrase::default();
    for i in 0..8 {
        p.note(0.1 + 0.5 * f64::from(i), 0.45, 45, 0.75);
    }
    write("repeat-guitar-a2", &render(&[("instrument", 0.0)], &p, 4.5));
}

