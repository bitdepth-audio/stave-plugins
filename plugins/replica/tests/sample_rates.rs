//! Every rate a host may pick, with a 48 kHz model (WaveNet and LSTM)
//! and a 48 kHz response loaded: each is rebuilt for the host's rate,
//! and the output stays finite, audible and out of subnormals. A rate
//! change after loading rebuilds what is loaded.

mod common;

use common::{fixture, noise, run, scratch, settle, write_wav, BLOCK};
use stave_replica_vst3::{Replica, Request};
use stave_test::PluginHarness;

const RATES: [f32; 6] = [22_050.0, 44_100.0, 48_000.0, 88_200.0, 96_000.0, 192_000.0];

fn check(h: &mut PluginHarness<Replica>, rate: f32, what: &str) {
    let x: Vec<f32> = noise(7, BLOCK * 16).iter().map(|v| v * 0.3).collect();
    let y = run(h, &x);
    for (i, s) in y.iter().enumerate() {
        assert!(s.is_finite(), "{what} at {rate} Hz: sample {i} is {s}");
        assert!(*s == 0.0 || s.is_normal(), "{what} at {rate} Hz: sample {i} is subnormal");
    }
    assert!(y.iter().any(|s| s.abs() > 1e-4), "{what} at {rate} Hz: silent");
}

#[test]
fn every_host_rate_runs_the_model_and_the_response() {
    let ir: Vec<f32> = (0..2_400).map(|i| (-(i as f32) / 300.0).exp() * (i as f32 * 0.2).sin()).collect();
    let ir_path = scratch("rates").join("cab.wav");
    write_wav(&ir_path, 48_000, &[&ir]);
    for model in ["tanh-amp-lite.replica.json", "lstm16.replica.json"] {
        for rate in RATES {
            let mut h = PluginHarness::<Replica>::new(rate, BLOCK);
            h.plugin().request(Some(Request::Path(fixture(model))), Some(Request::Path(ir_path.clone())));
            settle(&mut h, |p| p.sounding().0.is_some() && p.sounding().1.is_some());
            check(&mut h, rate, model);
        }
    }
}

#[test]
fn a_rate_change_rebuilds_what_is_loaded() {
    let mut h = PluginHarness::<Replica>::new(48_000.0, BLOCK);
    h.plugin().request(Some(Request::Path(fixture("lstm16.replica.json"))), None);
    settle(&mut h, |p| p.sounding().0.is_some());
    h.prepare(96_000.0, BLOCK);
    check(&mut h, 96_000.0, "after a rate change");
}
