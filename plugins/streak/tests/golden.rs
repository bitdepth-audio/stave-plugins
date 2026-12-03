//! Golden renders: the drum loop, the plucked phrase and the pad, each
//! through the three demo settings (DRUM SWEEP, PLUCK STAIRS, PAD TIDE)
//! at 120 BPM — nine renders pinned as fingerprints in
//! `tests/golden/<material>-<setting>.txt`: each ear's level per
//! 2 048-sample frame (0.01 dB) and a checksum of the samples. A sound
//! that moves fails here until it is re-blessed on purpose:
//!
//! ```sh
//! STAVE_BLESS=1 cargo test -p stave-streak-vst3 --test golden
//! ```
//!
//! Blessing also writes the renders (and the dry materials) to
//! `build/listen/streak-*.wav`.

mod common;

use std::fmt::Write as _;
use std::path::PathBuf;

use common::{drum_loop, pad, plucks, render, Clock, DRUM_SWEEP, FS, PAD_TIDE, PLUCK_STAIRS};

const FRAME: usize = 2_048;
/// Levels may move this much (dB) before the render counts as changed.
const TOLERANCE_DB: f64 = 0.02;

fn level_db(x: &[f32]) -> f64 {
    let ms = x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64;
    10.0 * ms.max(1e-14).log10()
}

fn fingerprint(l: &[f32], r: &[f32]) -> String {
    let mut s = String::new();
    let sum = |x: &[f32]| x.iter().enumerate().fold(0u64, |h, (i, v)| h.wrapping_mul(31).wrapping_add(u64::from(v.to_bits()) ^ i as u64));
    writeln!(s, "checksum {:016x} {:016x}", sum(l), sum(r)).unwrap();
    for (a, b) in l.chunks(FRAME).zip(r.chunks(FRAME)) {
        writeln!(s, "{:.2} {:.2}", level_db(a), level_db(b)).unwrap();
    }
    s
}

fn levels(text: &str) -> Vec<(f64, f64)> {
    text.lines()
        .skip(1)
        .map(|line| {
            let mut it = line.split(' ').map(|v| v.parse::<f64>().expect("level"));
            (it.next().unwrap(), it.next().unwrap())
        })
        .collect()
}

fn golden(material: &str, setting: &str, set: &[(&str, f64)], input: &(Vec<f32>, Vec<f32>)) {
    let (l, r) = render(set, input, 512, Some(Clock { bpm: 120.0 }));
    let name = format!("{material}-{setting}");
    let got = fingerprint(&l, &r);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(format!("{name}.txt"));
    if std::env::var_os("STAVE_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &got).unwrap();
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/listen");
        std::fs::create_dir_all(&dir).unwrap();
        let audio = stave_host::wav::Audio { sample_rate: FS as u32, channels: vec![l, r] };
        stave_host::wav::write(&dir.join(format!("streak-{name}.wav")), &audio).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("no golden {}: bless with STAVE_BLESS=1", path.display()));
    if want == got {
        return;
    }
    let (a, b) = (levels(&want), levels(&got));
    assert_eq!(a.len(), b.len(), "{name}: the render's length moved");
    let worst = a.iter().zip(&b).map(|(x, y)| (x.0 - y.0).abs().max((x.1 - y.1).abs())).fold(0.0, f64::max);
    assert!(worst <= TOLERANCE_DB, "{name}: the sound moved by {worst:.2} dB in some frame — re-bless if intended");
}

fn all_settings(material: &str, input: &(Vec<f32>, Vec<f32>)) {
    if std::env::var_os("STAVE_BLESS").is_some() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/listen");
        std::fs::create_dir_all(&dir).unwrap();
        let audio = stave_host::wav::Audio { sample_rate: FS as u32, channels: vec![input.0.clone(), input.1.clone()] };
        stave_host::wav::write(&dir.join(format!("streak-{material}-dry.wav")), &audio).unwrap();
    }
    golden(material, "drum-sweep", DRUM_SWEEP, input);
    golden(material, "pluck-stairs", PLUCK_STAIRS, input);
    golden(material, "pad-tide", PAD_TIDE, input);
}

#[test]
fn drum_loop_renders_hold() {
    all_settings("drums", &drum_loop(4.0));
}

#[test]
fn pluck_renders_hold() {
    all_settings("plucks", &plucks(4.0));
}

#[test]
fn pad_renders_hold() {
    all_settings("pad", &pad(4.0));
}
