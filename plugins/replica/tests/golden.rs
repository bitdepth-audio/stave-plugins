//! GOLDEN INFERENCE: the network the plugin runs is the network the
//! trainer trained. For every size preset (seeded random weights) and a
//! trained capture model, the trainer exported a test vector — an input
//! and its own streaming forward pass from rest — and the plugin's
//! inference must reproduce it within 1e-5. Then what each size costs.
//!
//! Regenerate the fixtures with
//! `uv run python -m replica_train.fixtures <this dir>/fixtures` in the
//! stave repo's tools/replica-train.

mod common;

use std::time::Instant;

use common::{fixture, noise};
use stave::dsp::Stage;
use stave_replica_vst3::{model_file, Json};

/// The parity budget.
const BUDGET: f32 = 1e-5;

fn vector(g: &Json, key: &str) -> Vec<f32> {
    match g.get(key) {
        Some(Json::Array(items)) => items.iter().map(|v| v.num().unwrap() as f32).collect(),
        _ => panic!("golden vector has no {key}"),
    }
}

fn parity(model: &str, golden: &str) -> f32 {
    let file = model_file::read(&fixture(model)).unwrap_or_else(|e| panic!("{model}: {e}"));
    let g = Json::parse(&std::fs::read_to_string(fixture(golden)).unwrap()).unwrap();
    let (x, want) = (vector(&g, "input"), vector(&g, "output"));
    let mut net = file.network;
    net.prepare(file.info.sample_rate);
    let mut y = x.clone();
    net.process(&mut y);
    let worst = y.iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    let peak = want.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    eprintln!("{model}: worst |error| {worst:.2e} (output peak {peak:.3})");
    assert!(peak > 1e-3, "{model}: the golden output is silent");
    worst
}

#[test]
fn every_size_matches_the_trainer() {
    for size in ["nano", "lite", "standard", "lstm16", "lstm32"] {
        let worst = parity(&format!("{size}.replica.json"), &format!("{size}.golden.json"));
        assert!(worst <= BUDGET, "{size}: worst error {worst:e} over the {BUDGET:e} budget");
    }
}

#[test]
fn a_trained_capture_matches_the_trainer() {
    let worst = parity("tanh-amp-lite.replica.json", "tanh-amp-lite.golden.json");
    assert!(worst <= BUDGET, "trained lite: worst error {worst:e}");
}

#[test]
fn the_model_file_says_what_it_is() {
    let m = model_file::read(&fixture("tanh-amp-lite.replica.json")).unwrap().info;
    assert_eq!(m.architecture, "WAVENET");
    assert_eq!(m.size.as_deref(), Some("LITE"));
    assert_eq!(m.sample_rate, 48_000.0);
    assert_eq!(m.send_dbfs, Some(-12.0));
    assert!(m.validation_esr.is_some_and(|e| e < 0.01), "{:?}", m.validation_esr);
    let l = model_file::read(&fixture("lstm16.replica.json")).unwrap().info;
    assert_eq!((l.architecture, l.size.as_deref()), ("LSTM", Some("LSTM16")));
}

#[test]
fn a_broken_model_file_is_a_clean_error() {
    let dir = common::scratch("broken");
    for (name, text) in [("trunc.replica.json", "{\"version\": \"0.5.4\", \"architecture\""), ("arch.nam", "{\"version\":\"0.5.4\",\"architecture\":\"Transformer\",\"config\":{},\"weights\":[]}")] {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        assert!(model_file::read(&path).is_err(), "{name} loaded");
    }
    assert!(model_file::read(&dir.join("missing.nam")).is_err());
}

/// What each size costs, a sample of one channel at 48 kHz (block
/// processing, as the plugin runs it), for the record (a timing bound
/// would flake on a loaded build host). Apple M1, release: nano 1.0 µs,
/// lite 2.5 µs (12 % of a core), standard 3.4 µs, lstm16 0.46 µs,
/// lstm32 0.98 µs.
#[test]
fn what_each_size_costs() {
    const SECONDS: usize = 2;
    let x = noise(3, 48_000 * SECONDS).iter().map(|v| v * 0.3).collect::<Vec<_>>();
    let period_ns = 1e9 / 48_000.0;
    for size in ["nano", "lite", "standard", "lstm16", "lstm32"] {
        let file = model_file::read(&fixture(&format!("{size}.replica.json"))).unwrap();
        let mut net = file.network;
        net.prepare(48_000.0);
        let mut buf = x.clone();
        // Warm up, then time.
        net.process(&mut buf[..4096]);
        let start = Instant::now();
        for block in buf.chunks_mut(64) {
            net.process(block);
        }
        let ns = start.elapsed().as_secs_f64() * 1e9 / x.len() as f64;
        eprintln!(
            "cost {size:>8}: {ns:7.0} ns/sample/channel = {:5.1}% of a core at 48 kHz ({} multiply-adds)",
            100.0 * ns / period_ns,
            file.info.multiply_adds
        );
    }
}
