//! CONVOLUTION CORRECTNESS: the plugin's IR stage, end to end (a WAV
//! file through the loader to the audio thread), against direct-form
//! convolution in f64 with the same (unit-energy) response; a response
//! at another rate is resampled to the host's; then what responses cost.

mod common;

use std::time::Instant;

use common::{noise, run, scratch, settle, write_wav, BLOCK, RATE};
use stave::dsp::primitives::spectral::Head;
use stave::dsp::{Convolver, ImpulseResponse, Stage};
use stave_replica_vst3::{ir_file, Replica, Request};
use stave_test::PluginHarness;

/// A decaying, coloured response of `n` taps.
fn response(n: usize, seed: u64) -> Vec<f32> {
    noise(seed, n).iter().enumerate().map(|(i, v)| v * (-(i as f32) / (n as f32 / 6.0)).exp()).collect()
}

fn direct(x: &[f32], h: &[f64]) -> Vec<f64> {
    (0..x.len())
        .map(|t| (0..h.len().min(t + 1)).map(|j| h[j] * f64::from(x[t - j])).sum())
        .collect()
}

/// The harness with only `ir` loaded (no model), mixed fully in.
fn with_ir(path: &std::path::Path) -> PluginHarness<Replica> {
    let mut h = PluginHarness::<Replica>::new(RATE, BLOCK);
    h.plugin().request(None, Some(Request::Path(path.to_path_buf())));
    settle(&mut h, |p| p.sounding().1.is_some());
    h
}

#[test]
fn the_ir_stage_is_direct_convolution() {
    let dir = scratch("conv");
    for (taps, channels) in [(300usize, 1usize), (5_000, 2)] {
        let (l, r) = (response(taps, 1), response(taps, 2));
        let path = dir.join(format!("ir-{taps}.wav"));
        let chans: Vec<&[f32]> = if channels == 1 { vec![&l] } else { vec![&l, &r] };
        write_wav(&path, RATE as u32, &chans);
        let mut h = with_ir(&path);
        // The reference: the same response, normalised as the loader does.
        let energy: f64 = chans.iter().flat_map(|c| c.iter()).map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / channels as f64;
        let hl: Vec<f64> = l.iter().map(|&v| f64::from(v) / energy.sqrt()).collect();
        let x: Vec<f32> = noise(9, 12_000).iter().map(|v| v * 0.25).collect();
        let y = run(&mut h, &x);
        let want = direct(&x, &hl);
        let norm = hl.iter().map(|v| v * v).sum::<f64>().sqrt() * 0.25;
        let worst = y.iter().zip(&want).map(|(a, b)| (f64::from(*a) - b).abs()).fold(0.0, f64::max);
        eprintln!("{taps} taps, {channels} ch: worst {worst:.2e} (‖h‖·max|x| = {norm:.2})");
        assert!(worst <= 2e-5 * norm.max(1.0), "{taps} taps: worst error {worst:e}");
    }
}

#[test]
fn a_response_at_another_rate_is_resampled() {
    let dir = scratch("rate");
    // A unit impulse recorded at 96 kHz: at 48 kHz it is still (about) an
    // impulse, not stretched to twice its length.
    let mut imp = vec![0.0f32; 512];
    imp[0] = 1.0;
    let path = dir.join("impulse-96k.wav");
    write_wav(&path, 96_000, &[&imp]);
    let info = ir_file::read(&path).unwrap().info;
    assert_eq!(info.sample_rate, 96_000.0);
    let mut h = with_ir(&path);
    let mut x = vec![0.0f32; 1024];
    x[0] = 0.5;
    let y = run(&mut h, &x);
    let (peak_at, _) = y.iter().enumerate().fold((0, 0.0f32), |m, (i, v)| if v.abs() > m.1 { (i, v.abs()) } else { m });
    assert!(peak_at < 16, "the impulse arrives at {peak_at}");
}

#[test]
fn a_long_file_is_cut_at_ten_seconds() {
    let dir = scratch("long");
    let long = response(48_000 * 11, 4);
    let path = dir.join("hall-11s.wav");
    write_wav(&path, 48_000, &[&long]);
    let f = ir_file::read(&path).unwrap();
    assert!(f.info.truncated);
    assert!((f.info.seconds - 10.0).abs() < 1e-3, "{}", f.info.seconds);
}

/// What a response costs, a stereo sample at 48 kHz in 64-sample blocks:
/// the average and the worst block (where the largest partition steps).
#[test]
fn what_responses_cost() {
    for (name, seconds) in [("cab 85 ms", 0.085f32), ("room 1 s", 1.0), ("hall 10 s", 10.0)] {
        let n = (seconds * 48_000.0) as usize;
        let h = response(n, 5);
        let ir = ImpulseResponse::stereo(&h, &h);
        let mut conv = Convolver::non_uniform(&ir, 64, 8_192, Head::Direct);
        conv.prepare(48_000.0);
        let (mut l, mut r) = (noise(1, 48_000 * 2), noise(2, 48_000 * 2));
        let mut worst = 0.0f64;
        let start = Instant::now();
        for (bl, br) in l.chunks_mut(64).zip(r.chunks_mut(64)) {
            let t = Instant::now();
            conv.process_stereo(bl, br);
            worst = worst.max(t.elapsed().as_secs_f64() / 64.0);
        }
        let avg = start.elapsed().as_secs_f64() / l.len() as f64;
        eprintln!(
            "cost {name:>10}: {:6.0} ns/stereo sample average, worst 64-sample block {:6.0} ns/sample ({:.1}% / {:.1}% of a core)",
            avg * 1e9,
            worst * 1e9,
            avg * 48_000.0 * 100.0,
            worst * 48_000.0 * 100.0
        );
    }
}

