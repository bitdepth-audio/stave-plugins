//! THE CAB'S LAWS, through the whole plugin: every cabinet lands at the
//! same loudness (K-weighted, as LUFS); a swap mid-note does not click; a file chosen plays,
//! and the session keeps it even after the file is gone; a session from
//! before the cab loads with it off.

use std::time::Duration;

use stave::state::{save, StateStore};
use stave::Plugin;
use stave_anvil_vst3::{Anvil, AnvilParameters};
use stave_test::PluginHarness;

const RATE: f32 = 48_000.0;
const BLOCK: usize = 256;

/// A low-E chug: a bright saw at 82.4 Hz, picked eight times a second.
fn chug(seconds: f32) -> Vec<f32> {
    (0..(seconds * RATE) as usize)
        .map(|n| {
            let t = n as f32 / RATE;
            let pick = (t * 8.0).fract() / 8.0;
            let saw = 2.0 * (t * 82.4).fract() - 1.0;
            0.3 * saw * (-pick * 10.0).exp()
        })
        .collect()
}

/// A held low-E power chord: steady, so any edge in the output is the cab's.
fn chord(seconds: f32) -> Vec<f32> {
    (0..(seconds * RATE) as usize)
        .map(|n| {
            let t = n as f32 / RATE;
            0.15 * ((core::f32::consts::TAU * 82.4 * t).sin() + (core::f32::consts::TAU * 123.5 * t).sin())
        })
        .collect()
}

fn harness(settings: &[(&str, f64)]) -> PluginHarness<Anvil> {
    settings
        .iter()
        .fold(PluginHarness::<Anvil>::builder().sample_rate(RATE).block_size(BLOCK), |b, (name, value)| b.set(name, *value))
        .build()
}

/// `input` through `h`, a block at a time; the left channel. `between`
/// runs after each block (a test waiting on the loader sleeps there).
fn run(h: &mut PluginHarness<Anvil>, input: &[f32], mut between: impl FnMut(&PluginHarness<Anvil>)) -> Vec<f32> {
    let mut out = Vec::with_capacity(input.len());
    for chunk in input.chunks(BLOCK) {
        for channel in h.inputs_mut() {
            channel[..chunk.len()].copy_from_slice(chunk);
            channel[chunk.len()..].fill(0.0);
        }
        h.process(&[]);
        out.extend_from_slice(&h.outputs()[0][..chunk.len()]);
        between(h);
    }
    out
}

/// True once the loader has built what the selector asks for now.
fn built(h: &PluginHarness<Anvil>) -> bool {
    let p = h.params();
    let library = &p.cab_library;
    library.built() == Some(library.wanted(p.cab_ir.value().0, RATE))
}

/// Wait (in real time, the loader's) until `built`.
fn wait_built(h: &PluginHarness<Anvil>) {
    for _ in 0..500 {
        if built(h) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the loader never built the response the selector asks for");
}

/// Integrated loudness, LUFS-style: K-weighted (ITU-R BS.1770) mean
/// power, dB (no gating: the input never rests).
fn loudness_db(x: &[f32]) -> f64 {
    use stave::dsp::{Biquad, FilterSpec, Stage};
    use stave::prelude::{db, hz};
    let mut shelf = Biquad::passthrough();
    let mut high_pass = Biquad::passthrough();
    shelf.prepare(RATE);
    high_pass.prepare(RATE);
    shelf.set(FilterSpec::HighShelfRbj { frequency: hz(1_681.97), gain: db(4.0) });
    high_pass.set(FilterSpec::Highpass { frequency: hz(38.14), q: 0.5003 });
    let mean = x.iter().map(|&s| f64::from(high_pass.tick(shelf.tick(s))).powi(2)).sum::<f64>() / x.len() as f64;
    10.0 * mean.max(1e-30).log10()
}

#[test]
fn every_cabinet_lands_at_the_same_loudness() {
    let input = chug(2.0);
    let level = |settings: &[(&str, f64)]| {
        let mut h = harness(settings);
        loudness_db(&run(&mut h, &input, |_| {})[(RATE as usize)..])
    };
    let cabs: Vec<f64> = (0..3).map(|ir| level(&[("ir", f64::from(ir))])).collect();
    let head = level(&[("cab", 0.0)]);
    let spread = cabs.iter().cloned().fold(f64::MIN, f64::max) - cabs.iter().cloned().fold(f64::MAX, f64::min);
    eprintln!("cab levels {cabs:.2?} dB, head alone {head:.2} dB");
    assert!(spread < 1.5, "the cabinets differ by {spread:.2} dB");
    for c in &cabs {
        assert!((c - head).abs() < 4.0, "a cabinet sits {:.2} dB from the head alone", c - head);
    }
}

#[test]
fn a_swap_mid_chord_never_clicks() {
    let mut h = harness(&[]);
    let steady = run(&mut h, &chord(1.0), |_| {});
    h.set("ir", 2.0);
    // Keep playing while the loader builds and the swap runs its course.
    let swap = run(&mut h, &chord(1.2), |h| {
        if !built(h) {
            std::thread::sleep(Duration::from_millis(2));
        }
    });
    assert!(built(&h), "the swap was offered");
    let edge = |x: &[f32]| x.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0f32, f32::max);
    // Steady on the new cabinet too: the swap's largest edge must be no
    // larger than either cabinet's own (SPARK is the brighter, so its
    // steady output already curves harder than FORGE's).
    let after = run(&mut h, &chord(0.5), |_| {});
    let steady_edge = edge(&steady[steady.len() / 2..]).max(edge(&after));
    let swap_edge = edge(&swap);
    eprintln!("largest second difference: steady {steady_edge:.5}, through the swap {swap_edge:.5}");
    assert!(swap_edge <= 1.05 * steady_edge, "the swap put an edge on the output: {swap_edge} vs {steady_edge}");
    // And the new cabinet is what sounds afterwards.
    let mut forge = harness(&[]);
    let before = run(&mut forge, &chord(1.5), |_| {});
    assert_ne!(after[after.len() - 1000..], before[before.len() - 1000..]);
}

/// A user response on disk: a darker, shorter cabinet than any factory one.
fn write_user_ir(path: &std::path::Path) {
    let h: Vec<f32> = (0..2_400).map(|n| (-(n as f32) / 120.0).exp() * if n % 2 == 0 { 0.6 } else { 0.4 }).collect();
    let mut file = Vec::new();
    stave_wav::write(&mut file, 44_100, stave_wav::Sample::I24, &[h]).unwrap();
    std::fs::write(path, file).unwrap();
}

#[test]
fn a_chosen_file_plays_and_the_session_keeps_it_after_the_file_is_gone() {
    let dir = std::env::temp_dir().join(format!("anvil-cab-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Dark Cab 57.wav");
    write_user_ir(&path);

    let mut h = harness(&[]);
    run(&mut h, &chug(0.25), |_| {});
    h.params().cab_library.choose(path.clone());
    h.set("ir", 3.0);
    run(&mut h, &chug(1.0), |h| {
        if !built(h) {
            std::thread::sleep(Duration::from_millis(2));
        }
    });
    wait_built(&h);
    let library = &h.params().cab_library;
    let user = library.user().expect("the file loaded");
    assert_eq!(user.impulse.name, "Dark Cab 57");
    assert_eq!(user.impulse.rate, 44_100.0);
    assert_eq!(library.status().name, "Dark Cab 57");

    let session = h.save();
    std::fs::remove_file(&path).unwrap();
    let mut restored = harness(&[]);
    restored.load(&session).unwrap();
    assert_eq!(restored.value("ir"), 3.0);
    let back = restored.params().cab_library.user().expect("the session carries the response");
    assert_eq!(back.impulse, user.impulse, "bit for bit, with the file gone");
    run(&mut restored, &chug(0.5), |h| {
        if !built(h) {
            std::thread::sleep(Duration::from_millis(2));
        }
    });
    wait_built(&restored);
    assert_eq!(restored.params().cab_library.status().name, "Dark Cab 57");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_that_will_not_load_keeps_the_cabinet_and_says_why() {
    let mut h = harness(&[]);
    run(&mut h, &chug(0.1), |_| {});
    let library = &h.params().cab_library;
    library.choose(std::env::temp_dir().join("anvil-cab-no-such-file.wav"));
    for _ in 0..200 {
        if library.status().error.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let status = library.status();
    assert!(status.error.is_some(), "the face is told");
    assert_eq!(status.name, "FORGE 412", "the cabinet that sounded still sounds");
    assert!(library.user().is_none());
}

#[test]
fn a_session_from_before_the_cab_loads_with_it_off_and_a_new_one_keeps_it() {
    let old = save(&AnvilParameters::default(), 1, &[], &StateStore::default());
    let mut h = harness(&[]);
    assert_eq!(h.value("cab"), 1.0, "a new instance has its cab");
    h.load(&old).unwrap();
    assert_eq!(h.value("cab"), 0.0, "the old session fed a cab of its own");

    let current = save(&AnvilParameters::default(), <Anvil as Plugin>::STATE_VERSION, b"anvil-cab 1\n", &StateStore::default());
    let mut h = harness(&[("cab", 0.0)]);
    h.load(&current).unwrap();
    assert_eq!(h.value("cab"), 1.0, "a session with the cab keeps what it saved");
}
