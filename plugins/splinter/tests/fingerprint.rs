//! Bit-exact fingerprints: a fixed script through the drum pool alone and
//! through the whole plugin, hashed as the f32 bits of every output
//! sample. The envelope goldens (golden.rs) say a change *sounds* the
//! same within 0.5 dB; these say it *is* the same, sample for sample.
//! They pin the move of the engine into `samplecore`
//! (docs/sampler/design.md §12): every PR that is not meant to change
//! Splinter's sound keeps them.
//!
//! Transcendentals (`exp`, `powf`, `sin_cos`) come from each platform's
//! libm, so each target has its own hash in
//! tests/golden/fingerprint.csv. When a change is intended, re-bless on
//! each target (CI prints the hash it computed when one differs):
//!
//! ```sh
//! SPLINTER_BLESS=1 cargo test -p stave-splinter-vst3 --test fingerprint
//! ```

use std::path::PathBuf;

use stave::prelude::*;
use stave_splinter_vst3::engine::{stream, Hit, NoteTag, Pool, Voicing};
use stave_splinter_vst3::kit::{self, ARTICULATIONS, COUNT};
use stave_splinter_vst3::{library, Splinter, VOICES};
use stave_test::{sha256, PluginHarness};

const RATE: f32 = 48_000.0;
const VELOCITIES: [f32; 5] = [0.08, 0.3, 0.55, 0.8, 1.0];

/// The drum pool alone: every articulation at five velocities with full
/// variation, a 64-hit steal storm, choke chains and re-voicing while
/// hits ring.
fn pool_render() -> Vec<Vec<f32>> {
    let set = library::shared().expect("the bundled samples load");
    let mut d = Pool::<VOICES>::new(set);
    d.prepare(RATE);
    d.set_variation(1.0);
    let (mut l, mut r) = (Vec::new(), Vec::new());
    let mut run = |d: &mut Pool<VOICES>, frames: usize| {
        for _ in 0..frames {
            let (a, b) = d.tick();
            l.push(a);
            r.push(b);
        }
    };
    let mut seed = 0u32;
    let mut hit = |art: usize, velocity: f32| {
        seed += 1;
        Hit { piece: ARTICULATIONS[art].piece as u16, articulation: art as u16, velocity, position: (seed % 5) as f32 * 0.2, seed: stream(seed, 7) }
    };
    for art in 0..COUNT {
        for &v in &VELOCITIES {
            d.trigger(hit(art, v), NoteTag::NONE);
            run(&mut d, 600);
        }
    }
    // Steal storm: more hits than voices, a few frames apart.
    for i in 0..64 {
        d.trigger(hit(i % COUNT, 0.5 + 0.5 * ((i % 7) as f32 / 6.0)), NoteTag::NONE);
        run(&mut d, 37);
    }
    // Choke chains: each articulation in a group, back to back.
    for art in 0..COUNT {
        d.trigger(hit(art, 0.9), NoteTag::NONE);
        run(&mut d, 150);
        d.choke(art);
        run(&mut d, 90);
    }
    // Re-voicing while hits ring.
    for art in 0..COUNT {
        d.trigger(hit(art, 0.7), NoteTag::NONE);
    }
    for step in 0..12 {
        for art in 0..COUNT {
            let s = (step * COUNT + art) as f32;
            d.set_voicing(
                art,
                Voicing { gain: 0.5 + 0.04 * (s % 13.0), pitch: 1.0, decay: 0.2 + 0.06 * (s % 11.0), pan: -1.0 + 0.1 * (s % 21.0) },
            );
        }
        run(&mut d, 400);
    }
    run(&mut d, 24_000);
    vec![l, r]
}

/// The whole plugin (bus, room, tone, params) over notes in both
/// layouts, with knob moves between blocks.
fn plugin_render() -> Vec<Vec<f32>> {
    let mut h = PluginHarness::<Splinter>::builder().sample_rate(RATE).block_size(128).build();
    let mut out = vec![Vec::new(), Vec::new()];
    let mut take = |o: Vec<Vec<f32>>| {
        for (c, ch) in o.into_iter().enumerate().take(2) {
            out[c].extend(ch);
        }
    };
    for (i, a) in ARTICULATIONS.iter().enumerate() {
        let v = f64::from(VELOCITIES[i % VELOCITIES.len()]);
        take(h.run(2_400, &[Event::note(0, NoteEvent::on(a.key, v)), Event::note(1_200, NoteEvent::on(a.key, 1.0 - v * 0.5))]));
    }
    let gm: Vec<Event> = kit::GM.iter().enumerate().map(|(i, &(key, _))| Event::note(i * 97, NoteEvent::on(key, 0.85))).collect();
    take(h.run(4_800, &gm));
    for (name, value) in [("tone", 0.6), ("room", 0.5), ("size", 0.9), ("variation", 1.0), ("output", -3.0)] {
        h.set(name, value);
        take(h.run(1_920, &[Event::note(0, NoteEvent::on(60, 0.9)), Event::note(500, NoteEvent::on(67, 0.6))]));
    }
    take(h.run(24_000, &[]));
    out
}

fn target() -> String {
    format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS)
}

#[test]
fn renders_are_bit_identical_to_the_blessed_ones() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/fingerprint.csv");
    let now = [("pool", sha256::of_audio(&pool_render())), ("plugin", sha256::of_audio(&plugin_render()))];
    let target = target();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    if std::env::var_os("SPLINTER_BLESS").is_some() {
        let mut rows: Vec<String> =
            text.lines().filter(|l| !l.starts_with('#') && !l.starts_with(&format!("{target},"))).map(str::to_string).collect();
        for (name, hash) in &now {
            rows.push(format!("{target},{name},{hash}"));
        }
        rows.sort();
        let body = format!("# target,render,sha256 of the f32 output bits (tests/fingerprint.rs)\n{}\n", rows.join("\n"));
        std::fs::write(&path, body).expect("write the fingerprints");
        return;
    }
    let mut problems = Vec::new();
    for (name, hash) in &now {
        let blessed = text
            .lines()
            .filter_map(|l| {
                let mut f = l.split(',');
                (f.next() == Some(target.as_str()) && f.next() == Some(*name)).then(|| f.next().unwrap_or("").to_string())
            })
            .next();
        match blessed {
            Some(b) if &b == hash => {}
            Some(_) => problems.push(format!("{name} render on {target} changed: now {target},{name},{hash}")),
            None => problems.push(format!("no blessed {name} fingerprint for {target}: add the row {target},{name},{hash}")),
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
