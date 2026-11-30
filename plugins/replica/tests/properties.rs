//! Replica's OWN properties — what only this plugin promises.
//!
//! * With nothing loaded the chain is a bit-exact wire.
//! * MIX at 0 is the dry signal, whatever is loaded.
//! * MODEL off is the dry signal (undriven), IR off the model alone.
//! * INPUT drives the model: a captured amp compresses, so 12 dB more
//!   in is less than 12 dB more out.
//! * A loaded model and response at any drive, from silence to +24 dB of
//!   noise, give finite output that never sits in subnormals.

mod common;

use common::{fixture, noise, run, scratch, settle, write_wav, BLOCK, RATE};
use stave_replica_vst3::{Replica, Request};
use stave_test::PluginHarness;

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / x.len() as f64).sqrt()
}

fn loaded(model: bool, ir: bool) -> PluginHarness<Replica> {
    let mut h = PluginHarness::<Replica>::new(RATE, BLOCK);
    let ir_path = ir.then(|| {
        let path = scratch("props").join("cab.wav");
        let taps: Vec<f32> = (0..512).map(|i| (-(i as f32) / 60.0).exp() * (i as f32 * 0.3).cos()).collect();
        write_wav(&path, 48_000, &[&taps]);
        path
    });
    h.plugin().request(
        model.then(|| Request::Path(fixture("tanh-amp-lite.replica.json"))),
        ir_path.map(Request::Path),
    );
    settle(&mut h, |p| p.sounding().0.is_some() == model && p.sounding().1.is_some() == ir);
    h
}

#[test]
fn with_nothing_loaded_the_chain_is_a_wire() {
    let mut h = PluginHarness::<Replica>::new(RATE, BLOCK);
    let x: Vec<f32> = noise(1, BLOCK * 8).iter().map(|v| v * 0.5).collect();
    let y = run(&mut h, &x);
    for (i, (a, b)) in x.iter().zip(&y).enumerate() {
        assert_eq!(a.to_bits(), b.to_bits(), "sample {i}: {a} vs {b}");
    }
}

#[test]
fn mix_at_zero_is_dry() {
    let mut h = loaded(true, true);
    h.set("mix", 0.0);
    // MIX glides (20 ms time constant): judge after twelve of them.
    let x: Vec<f32> = noise(2, BLOCK * 64).iter().map(|v| v * 0.3).collect();
    let y = run(&mut h, &x);
    let worst = x.iter().zip(&y).skip(BLOCK * 48).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(worst < 1e-5, "MIX 0 leaks the chain: {worst}");
}

#[test]
fn model_off_is_dry_and_ir_off_is_the_model_alone() {
    let x: Vec<f32> = noise(3, BLOCK * 24).iter().map(|v| v * 0.3).collect();
    let mut off = loaded(true, false);
    off.set("model", 0.0);
    off.set("input", 12.0);
    let y = run(&mut off, &x);
    let worst = x.iter().zip(&y).skip(BLOCK * 12).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(worst < 1e-6, "MODEL off is not the dry signal: {worst}");

    let mut model_only = loaded(true, false);
    let mut model_ir_off = loaded(true, true);
    model_ir_off.set("ir", 0.0);
    let (a, b) = (run(&mut model_only, &x), run(&mut model_ir_off, &x));
    let worst = a.iter().zip(&b).skip(BLOCK * 12).map(|(p, q)| (p - q).abs()).fold(0.0, f32::max);
    assert!(worst < 1e-5, "IR off is not the model alone: {worst}");
}

#[test]
fn input_drives_the_model() {
    let x: Vec<f32> = noise(4, 48_000).iter().map(|v| v * 0.1).collect();
    let level = |db: f64| {
        let mut h = loaded(true, false);
        h.set("input", db);
        rms(&run(&mut h, &x)[24_000..])
    };
    let (soft, hot) = (level(-12.0), level(0.0));
    let gain_db = 20.0 * (hot / soft).log10();
    eprintln!("12 dB more drive: {gain_db:.1} dB more out");
    assert!(gain_db > 1.0 && gain_db < 11.0, "INPUT does not drive a compressing model: {gain_db:.1} dB");
}

#[test]
fn any_drive_is_finite_and_never_subnormal() {
    let mut h = loaded(true, true);
    for (db, amp) in [(24.0, 1.0f32), (0.0, 1e-3), (-24.0, 1e-6), (12.0, 0.0)] {
        h.set("input", db);
        let x: Vec<f32> = noise(5, BLOCK * 32).iter().map(|v| v * amp).collect();
        for (i, y) in run(&mut h, &x).iter().enumerate() {
            assert!(y.is_finite(), "{db} dB × {amp}: sample {i} is {y}");
            assert!(*y == 0.0 || y.is_normal(), "{db} dB × {amp}: sample {i} is subnormal ({y:e})");
        }
    }
}
