//! THE RIG'S LAWS: the pedals and the cab around the head. Off, each is
//! out of the path; STILL evens the playing; DRIFT moves it; every
//! cabinet lands at the same loudness; a session from before the rig
//! loads with CAB off.

use stave::state::{save, StateStore};
use stave::Plugin;
use stave_halo_vst3::{Halo, HaloParameters};
use stave_test::PluginHarness;

const RATE: f32 = 48_000.0;
const BLOCK: usize = 256;

/// Clean picking: a bright pluck at 196 Hz, a loud one then a soft one,
/// twice a second.
fn picking(seconds: f32) -> Vec<f32> {
    (0..(seconds * RATE) as usize)
        .map(|n| {
            let t = n as f32 / RATE;
            let beat = (t * 2.0) as usize;
            let since = (t * 2.0).fract() / 2.0;
            let amp = if beat.is_multiple_of(2) { 0.5 } else { 0.06 };
            let saw = 2.0 * (t * 196.0).fract() - 1.0;
            amp * saw * (-since * 6.0).exp()
        })
        .collect()
}

fn render(settings: &[(&str, f64)], input: &[f32]) -> Vec<f32> {
    let mut h = settings
        .iter()
        .fold(PluginHarness::<Halo>::builder().sample_rate(RATE).block_size(BLOCK), |b, (n, v)| b.set(n, *v))
        .build();
    let mut out = Vec::with_capacity(input.len());
    for chunk in input.chunks(BLOCK) {
        for channel in h.inputs_mut() {
            channel[..chunk.len()].copy_from_slice(chunk);
            channel[chunk.len()..].fill(0.0);
        }
        h.process(&[]);
        out.extend_from_slice(&h.outputs()[0][..chunk.len()]);
    }
    out
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, s| m.max(s.abs()))
}

/// Integrated loudness, K-weighted (BS.1770), dB, ungated.
fn loudness_db(x: &[f32]) -> f64 {
    use stave::dsp::{Biquad, FilterSpec, Stage};
    use stave::prelude::{db, hz};
    let (mut shelf, mut high_pass) = (Biquad::passthrough(), Biquad::passthrough());
    shelf.prepare(RATE);
    high_pass.prepare(RATE);
    shelf.set(FilterSpec::HighShelfRbj { frequency: hz(1_681.97), gain: db(4.0) });
    high_pass.set(FilterSpec::Highpass { frequency: hz(38.14), q: 0.5003 });
    let mean = x.iter().map(|&s| f64::from(high_pass.tick(shelf.tick(s))).powi(2)).sum::<f64>() / x.len() as f64;
    10.0 * mean.max(1e-30).log10()
}

#[test]
fn pedals_switched_off_are_out_of_the_path() {
    let input = picking(1.0);
    let plain = render(&[("cab", 0.0)], &input);
    let moved = render(&[("cab", 0.0), ("peak", 1.0), ("level", 9.0), ("rate", 5.0), ("depth", 1.0), ("drift mix", 1.0)], &input);
    assert_eq!(plain, moved, "off, their knobs change nothing");
}

#[test]
fn still_evens_the_picking() {
    let input = picking(2.0);
    let spread = |x: &[f32]| {
        let s = RATE as usize / 2;
        (peak(&x[2 * s..3 * s]) / peak(&x[3 * s..4 * s])).log10() * 20.0
    };
    let dry = spread(&render(&[("cab", 0.0)], &input));
    let compressed = spread(&render(&[("cab", 0.0), ("still", 1.0), ("peak", 0.8)], &input));
    eprintln!("loud-soft spread: {dry:.1} dB dry, {compressed:.1} dB through STILL");
    assert!(compressed < dry - 3.0, "STILL narrows the loud-soft spread");
}

#[test]
fn drift_moves_the_sound() {
    let input = picking(1.0);
    let plain = render(&[("cab", 0.0)], &input);
    let chorused = render(&[("cab", 0.0), ("drift", 1.0)], &input);
    let diff: f32 = plain.iter().zip(&chorused).map(|(a, b)| (a - b).abs()).sum::<f32>() / plain.len() as f32;
    assert!(diff > 1e-3, "the chorus changes the output: {diff}");
    assert!(chorused.iter().all(|s| s.is_finite()));
}

#[test]
fn every_cabinet_lands_at_the_same_loudness() {
    let input = picking(2.0);
    let levels: Vec<f64> = (0..3).map(|ir| loudness_db(&render(&[("ir", f64::from(ir))], &input)[RATE as usize..])).collect();
    let head = loudness_db(&render(&[("cab", 0.0)], &input)[RATE as usize..]);
    let spread = levels.iter().cloned().fold(f64::MIN, f64::max) - levels.iter().cloned().fold(f64::MAX, f64::min);
    eprintln!("cab loudness {levels:.2?} dB, head alone {head:.2} dB");
    assert!(spread < 2.0, "the cabinets differ by {spread:.2} dB");
    assert!(levels.iter().all(|l| (l - head).abs() < 4.0));
}

#[test]
fn a_session_from_before_the_rig_loads_with_the_cab_off() {
    let old = save(&HaloParameters::default(), 0, &[], &StateStore::default());
    let mut h = PluginHarness::<Halo>::builder().sample_rate(RATE).block_size(BLOCK).build();
    assert_eq!(h.value("cab"), 1.0);
    h.load(&old).unwrap();
    assert_eq!(h.value("cab"), 0.0);
    let current = save(&HaloParameters::default(), <Halo as Plugin>::STATE_VERSION, b"anvil-cab 1\n", &StateStore::default());
    let mut h = PluginHarness::<Halo>::builder().sample_rate(RATE).block_size(BLOCK).set("cab", 0.0).build();
    h.load(&current).unwrap();
    assert_eq!(h.value("cab"), 1.0);
}
