//! SWAPS AND STATE: a model or response swapped while audio plays
//! crossfades — no click, no allocation on the audio thread — and a
//! session brings back the files it chose, by path; the file choosers
//! load what the face picked.

mod common;

use common::{fixture, run, scratch, settle, write_wav, BLOCK, RATE};
use stave_replica_vst3::{Replica, Request};
use stave_test::PluginHarness;

#[global_allocator]
static ALLOCATOR: stave_test::__alloc::AllocDisabler = stave_test::__alloc::AllocDisabler;

fn sine(n: usize, hz: f32, amp: f32, phase0: usize) -> Vec<f32> {
    (0..n).map(|i| amp * (core::f32::consts::TAU * hz * (i + phase0) as f32 / RATE).sin()).collect()
}

/// The largest step between neighbouring samples.
fn max_step(y: &[f32]) -> f32 {
    y.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

/// Blocks of `x` under the no-allocation guard; the first channel out.
fn run_guarded(h: &mut PluginHarness<Replica>, x: &[f32]) -> Vec<f32> {
    let mut out = Vec::with_capacity(x.len());
    for chunk in x.chunks(BLOCK) {
        let n = chunk.len();
        for ch in h.inputs_mut() {
            ch[..n].copy_from_slice(chunk);
            ch[n..].fill(0.0);
        }
        stave_test::__alloc::assert_no_alloc(|| h.process(&[]));
        out.extend_from_slice(&h.outputs()[0][..n]);
    }
    out
}

#[test]
fn a_model_swap_crossfades_without_a_click_or_an_allocation() {
    let mut h = PluginHarness::<Replica>::new(RATE, BLOCK);
    h.plugin().request(Some(Request::Path(fixture("tanh-amp-lite.replica.json"))), None);
    settle(&mut h, |p| p.sounding().0.is_some());
    let first = h.plugin().sounding().0;
    let steady_a = run_guarded(&mut h, &sine(RATE as usize / 4, 110.0, 0.4, 0));
    h.plugin().request(Some(Request::Path(fixture("lstm16.replica.json"))), None);
    // Play through the swap: the loader builds, the engine takes it at a
    // block boundary and fades over 30 ms.
    let mut during = Vec::new();
    let mut phase = steady_a.len();
    for _ in 0..400 {
        let x = sine(BLOCK, 110.0, 0.4, phase);
        phase += BLOCK;
        during.extend(run_guarded(&mut h, &x));
        if h.plugin().sounding().0 != first {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_ne!(h.plugin().sounding().0, first, "the new model never sounded");
    let steady_b = run_guarded(&mut h, &sine(RATE as usize / 4, 110.0, 0.4, phase));
    let (a, d, b) = (max_step(&steady_a), max_step(&during), max_step(&steady_b));
    eprintln!("largest sample step: before {a:.4}, during the swap {d:.4}, after {b:.4}");
    assert!(d <= 1.2 * a.max(b) + 1e-4, "the swap clicked: step {d} against {a} / {b}");
    assert!(during.iter().chain(&steady_b).all(|v| v.is_finite()));
}

#[test]
fn an_ir_swap_crossfades_without_a_click_or_an_allocation() {
    let dir = scratch("irswap");
    let short: Vec<f32> = (0..256).map(|i| (-(i as f32) / 30.0).exp() * if i % 2 == 0 { 1.0 } else { 0.5 }).collect();
    let long: Vec<f32> = common::noise(5, 9_600).iter().enumerate().map(|(i, v)| v * (-(i as f32) / 2_000.0).exp()).collect();
    let (pa, pb) = (dir.join("a.wav"), dir.join("b.wav"));
    write_wav(&pa, 48_000, &[&short]);
    write_wav(&pb, 48_000, &[&long, &long]);
    let mut h = PluginHarness::<Replica>::new(RATE, BLOCK);
    h.plugin().request(None, Some(Request::Path(pa)));
    settle(&mut h, |p| p.sounding().1.is_some());
    let first = h.plugin().sounding().1;
    let steady_a = run_guarded(&mut h, &sine(RATE as usize / 4, 220.0, 0.3, 0));
    h.plugin().request(None, Some(Request::Path(pb)));
    let mut during = Vec::new();
    let mut phase = steady_a.len();
    for _ in 0..400 {
        during.extend(run_guarded(&mut h, &sine(BLOCK, 220.0, 0.3, phase)));
        phase += BLOCK;
        if h.plugin().sounding().1 != first {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_ne!(h.plugin().sounding().1, first);
    let steady_b = run_guarded(&mut h, &sine(RATE as usize / 2, 220.0, 0.3, phase));
    let (a, d, b) = (max_step(&steady_a), max_step(&during), max_step(&steady_b));
    eprintln!("IR swap, largest sample step: before {a:.4}, during {d:.4}, after {b:.4}");
    assert!(d <= 1.2 * a.max(b) + 1e-4, "the IR swap clicked: step {d} against {a} / {b}");
}

#[test]
fn a_session_brings_back_its_files() {
    let dir = scratch("state");
    let ir: Vec<f32> = (0..400).map(|i| (-(i as f32) / 50.0).exp()).collect();
    let ir_path = dir.join("my cab.wav");
    write_wav(&ir_path, 48_000, &[&ir]);
    let model_path = fixture("lstm16.replica.json");

    let mut a = PluginHarness::<Replica>::new(RATE, BLOCK);
    a.set("input", 6.0);
    a.set("ir mix", 0.5);
    a.plugin().request(Some(Request::Path(model_path.clone())), Some(Request::Path(ir_path.clone())));
    settle(&mut a, |p| p.sounding().0.is_some() && p.sounding().1.is_some());
    let saved = a.save();

    let mut b = PluginHarness::<Replica>::new(RATE, BLOCK);
    b.load(&saved).unwrap();
    settle(&mut b, |p| p.sounding().0.is_some() && p.sounding().1.is_some());
    let s = b.plugin().status();
    assert_eq!(s.model_path.as_deref(), Some(model_path.as_path()));
    assert_eq!(s.ir_path.as_deref(), Some(ir_path.as_path()));
    assert_eq!(s.model.as_ref().map(|m| m.name.as_str()), Some("Fixture lstm16"));
    assert_eq!(s.ir.as_ref().map(|i| i.name.as_str()), Some("my cab"));
    assert_eq!(b.value("input"), 6.0);
    assert_eq!(b.value("ir mix"), 0.5);
    // Same files, same settings: the same sound.
    let x = sine(4_800, 196.0, 0.3, 0);
    let (ya, yb) = (run(&mut a, &x), run(&mut b, &x));
    let worst = ya.iter().zip(&yb).skip(2_400).map(|(p, q)| (p - q).abs()).fold(0.0, f32::max);
    assert!(worst < 1e-4, "restored instance differs by {worst}");

    // A session that chose nothing unloads.
    let empty = PluginHarness::<Replica>::new(RATE, BLOCK).save();
    b.load(&empty).unwrap();
    settle(&mut b, |p| p.sounding() == (None, None));
}

#[test]
fn a_missing_file_says_so_and_keeps_playing() {
    let mut h = PluginHarness::<Replica>::new(RATE, BLOCK);
    h.plugin().request(Some(Request::Path(fixture("nano.replica.json"))), None);
    settle(&mut h, |p| p.sounding().0.is_some());
    let before = h.plugin().sounding().0;
    h.plugin().request(Some(Request::Path("/nowhere/gone.replica.json".into())), None);
    settle(&mut h, |p| p.status().model_error.is_some());
    assert_eq!(h.plugin().sounding().0, before, "a failed load must not stop the model playing");
}

#[test]
fn the_choosers_load_what_the_face_picked() {
    let dir = scratch("captures");
    std::fs::copy(fixture("lstm16.replica.json"), dir.join("Alpha Amp.replica.json")).unwrap();
    std::fs::create_dir_all(dir.join("Room")).unwrap();
    let ir: Vec<f32> = (0..300).map(|i| (-(i as f32) / 40.0).exp()).collect();
    write_wav(&dir.join("Room/ir.wav"), 48_000, &[&ir]);
    // SAFETY-free in edition 2021; this binary's only use of the variable.
    std::env::set_var("REPLICA_CAPTURES", &dir);
    let labels = stave_replica_vst3::catalog::model_labels();
    assert_eq!(labels, vec!["— NONE —".to_string(), "Alpha Amp".into()]);
    assert_eq!(stave_replica_vst3::catalog::ir_labels()[1], "Room");

    let mut h = PluginHarness::<Replica>::new(RATE, BLOCK);
    settle(&mut h, |_| true);
    h.set("model file", 1.0);
    h.set("ir file", 1.0);
    settle(&mut h, |p| p.sounding().0.is_some() && p.sounding().1.is_some());
    let s = h.plugin().status();
    assert_eq!(s.model.map(|m| m.path), Some(dir.join("Alpha Amp.replica.json")));
    assert_eq!(s.ir.map(|i| i.name), Some("Room".into()));
    h.set("model file", 0.0);
    settle(&mut h, |p| p.sounding().0.is_none());
}

/// A host loads any file it chooses — outside the captures folder too —
/// with its current state and the extra state naming only that file;
/// every knob keeps its value, a slot left out keeps its file, and the
/// next save holds the whole state with the new path.
#[test]
fn a_host_chunk_loads_any_file_and_changes_nothing_else() {
    let dir = scratch("host");
    let model = dir.join("Somewhere Else.nam");
    std::fs::copy(fixture("lstm16.replica.json"), &model).unwrap();
    let ir: Vec<f32> = (0..300).map(|i| (-(i as f32) / 40.0).exp()).collect();
    let ir_path = dir.join("Far Cab.wav");
    write_wav(&ir_path, 48_000, &[&ir]);

    let mut h = PluginHarness::<Replica>::new(RATE, BLOCK);
    h.set("input", 4.5);
    let current = h.save();
    h.load(&stave_replica_vst3::host_chunk(&current, Some(&Request::Path(model.clone())), None)).unwrap();
    // Saved at once (before the loader wakes), the request is kept.
    let early = h.save();
    settle(&mut h, |p| p.sounding().0.is_some());
    let s = h.plugin().status();
    assert_eq!(s.model_path.as_deref(), Some(model.as_path()));
    assert_eq!(s.model.as_ref().map(|m| m.name.as_str()), Some("Fixture lstm16"), "the window names the file");
    assert_eq!(h.value("input"), 4.5, "the chunk carries the knobs: they keep their values");
    assert_eq!(h.value("model file"), 0.0, "a file the chooser does not list leaves no stale step");

    // An IR-only chunk keeps the model.
    let model_serial = h.plugin().sounding().0;
    let current = h.save();
    h.load(&stave_replica_vst3::host_chunk(&current, None, Some(&Request::Path(ir_path.clone())))).unwrap();
    settle(&mut h, |p| p.sounding().1.is_some());
    assert_eq!(h.plugin().sounding().0, model_serial, "the model stays as it was");
    assert_eq!(h.plugin().status().ir.map(|i| i.name), Some("Far Cab".into()));

    // The whole state round-trips, and the early save already held the model.
    for saved in [h.save(), early] {
        let mut b = PluginHarness::<Replica>::new(RATE, BLOCK);
        b.load(&saved).unwrap();
        settle(&mut b, |p| p.sounding().0.is_some());
        assert_eq!(b.plugin().status().model_path.as_deref(), Some(model.as_path()));
        assert_eq!(b.value("input"), 4.5);
    }

    // An empty value unloads.
    let current = h.save();
    h.load(&stave_replica_vst3::host_chunk(&current, Some(&Request::Nothing), None)).unwrap();
    settle(&mut h, |p| p.sounding().0.is_none());
}

/// Loading a model through the host keeps every knob the user set, not
/// only one: the chunk carries the current values, so stave's rule (a
/// knob a chunk never mentions takes its default) leaves them alone.
/// A chunk built for a fresh instance (no current state) holds the
/// extra state alone, and its knobs take their defaults.
#[test]
fn knobs_survive_a_model_load_from_the_host() {
    let dir = scratch("host-knobs");
    let model = dir.join("Kept Knobs.nam");
    std::fs::copy(fixture("lstm16.replica.json"), &model).unwrap();

    let mut h = PluginHarness::<Replica>::new(RATE, BLOCK);
    // Every knob a user turns, off its default.
    let set = [("input", 4.5), ("output", -3.0), ("mix", 0.6), ("ir mix", 0.25), ("ir", 0.0)];
    let defaults: Vec<f64> = set.iter().map(|(name, _)| h.value(*name)).collect();
    for (name, v) in set {
        h.set(name, v);
        assert_eq!(h.value(name), v);
    }
    let current = h.save();
    h.load(&stave_replica_vst3::host_chunk(&current, Some(&Request::Path(model.clone())), None)).unwrap();
    settle(&mut h, |p| p.sounding().0.is_some());
    assert_eq!(h.plugin().status().model_path.as_deref(), Some(model.as_path()));
    for (name, v) in set {
        assert_eq!(h.value(name), v, "{name} keeps its value through a model load");
    }

    // With no current state, the chunk names the model and nothing else:
    // the knobs take their defaults (exact-state semantics).
    h.load(&stave_replica_vst3::host_chunk(&[], Some(&Request::Path(model.clone())), None)).unwrap();
    for ((name, _), d) in set.into_iter().zip(defaults) {
        assert_eq!(h.value(name), d, "{name} takes its default from a chunk that never mentions it");
    }
}

/// A state saved before host control (version 1 text, a chooser step
/// and a path) still loads.
#[test]
fn an_older_saved_state_still_loads() {
    let model = fixture("nano.replica.json");
    let text = format!("replica-state 1\nmodel={}\nir=\n", model.display());
    let mut chunk = b"STVE".to_vec();
    // Format 1, state version 1; PARAMS (tag 1, 16 bytes): one entry,
    // id 1 (input) = 3.0 dB; no end sentinel (an older chunk's shape).
    for w in [1u32, 1, 1, 16, 1, 1] {
        chunk.extend_from_slice(&w.to_le_bytes());
    }
    chunk.extend_from_slice(&3.0f64.to_bits().to_le_bytes());
    chunk.extend_from_slice(&2u32.to_le_bytes());
    chunk.extend_from_slice(&(text.len() as u32).to_le_bytes());
    chunk.extend_from_slice(text.as_bytes());
    let mut h = PluginHarness::<Replica>::new(RATE, BLOCK);
    h.load(&chunk).unwrap();
    settle(&mut h, |p| p.sounding().0.is_some());
    assert_eq!(h.value("input"), 3.0);
    assert_eq!(h.plugin().status().model_path.as_deref(), Some(model.as_path()));
}
