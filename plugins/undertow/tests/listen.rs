//! The audition bench (ignored by default): every factory preset over a
//! bass line (a plucked string and a saw synth, with a slide), written
//! to build/listen/undertow-<preset>.wav beside a picture of the face,
//! with levels printed. Run with
//! `cargo test --release -p stave-undertow-vst3 --test listen -- --ignored --nocapture`.

use stave::Plugin;
use stave_test::face::FaceDriver;
use stave_test::image::{encode, Picture};
use stave_test::PluginHarness;
use stave_undertow_vst3::{Undertow, UndertowParams, UndertowTaps};

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;
/// An eighth at 110 bpm.
const EIGHTH: usize = 13_091;

/// Eight bars: four of a plucked string (E2 A2 G2 D3 …, a bass's
/// middle register), four of a saw
/// synth bass through a closing low-pass, the last note sliding.
fn phrase() -> Vec<f32> {
    let notes = [82.4f32, 82.4, 110.0, 82.4, 98.0, 98.0, 146.8, 130.8];
    let mut out = vec![0.0f32; EIGHTH * 8 * 8 + 48_000];
    let mut seed = 0x9E37_79B9u32;
    for k in 0..32 {
        let hz = notes[k % notes.len()];
        let period = (FS / hz) as usize;
        let mut ring: Vec<f32> = (0..period)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as f32 / u32::MAX as f32 * 2.0 - 1.0
            })
            .collect();
        let at = k * EIGHTH;
        for i in 0..EIGHTH {
            let j = i % period;
            let next = 0.5 * (ring[j] + ring[(j + 1) % period]) * 0.998;
            out[at + i] += ring[j] * 0.45;
            ring[j] = next;
        }
    }
    let (mut phase, mut lp) = (0.0f32, 0.0f32);
    for k in 32..64 {
        let hz = notes[k % notes.len()];
        let at = k * EIGHTH;
        let slide = k == 63;
        for i in 0..EIGHTH {
            let t = i as f32 / FS;
            let f = if slide { hz * 2f32.powf(-(t * 3.0).min(1.0)) } else { hz };
            phase = (phase + f / FS).fract();
            let saw = 2.0 * phase - 1.0;
            let cut = 0.02 + 0.25 * (-t * 12.0).exp();
            lp += cut * (saw - lp);
            let gate = if i < EIGHTH * 9 / 10 { 1.0 } else { 0.0 };
            out[at + i] += 0.5 * lp * gate;
        }
    }
    out
}

fn render(h: &mut PluginHarness<Undertow>, input: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = (Vec::new(), Vec::new());
    for chunk in input.chunks(BLOCK) {
        for ch in h.inputs_mut() {
            ch[..chunk.len()].copy_from_slice(chunk);
            ch[chunk.len()..].fill(0.0);
        }
        h.process(&[]);
        l.extend_from_slice(&h.outputs()[0][..chunk.len()]);
        r.extend_from_slice(&h.outputs()[1][..chunk.len()]);
    }
    (l, r)
}

fn rms_db(x: &[f32]) -> f32 {
    10.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).log10()
}

/// The level under 70 Hz (two one-pole low-passes): the weight a sub adds.
fn low_db(x: &[f32]) -> f32 {
    let a = 1.0 - (-std::f32::consts::TAU * 70.0 / FS).exp();
    let (mut p, mut q) = (0.0f32, 0.0f32);
    let low: Vec<f32> = x
        .iter()
        .map(|v| {
            p += a * (v - p);
            q += a * (p - q);
            q
        })
        .collect();
    rms_db(&low)
}

#[test]
#[ignore = "writes audition WAVs and face pictures to build/listen and prints levels; asserts nothing"]
fn audition_every_preset() {
    let input = phrase();
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/listen");
    std::fs::create_dir_all(dir).unwrap();
    let write = |name: &str, l: Vec<f32>, r: Vec<f32>| {
        let audio = stave_host::wav::Audio { sample_rate: FS as u32, channels: vec![l, r] };
        stave_host::wav::write(std::path::Path::new(&format!("{dir}/undertow-{name}.wav")), &audio).unwrap();
    };
    println!("dry            rms {:+5.1} dBFS   under 70 Hz {:+5.1}", rms_db(&input), low_db(&input));
    write("dry", input.clone(), input.clone());
    for preset in Undertow::presets(&UndertowParams::default()) {
        let file = preset.name.replace(' ', "_").to_lowercase();
        let mut h = PluginHarness::<Undertow>::new(FS, BLOCK);
        let mut ui = FaceDriver::of::<Undertow>();
        for (id, v) in &preset.values {
            h.set(*id, *v);
            ui.set(*id, *v);
        }
        h.prepare(FS, BLOCK); // start at the preset, no glide
        let (l, r) = render(&mut h, &input);
        let peak = l.iter().chain(&r).fold(0.0f32, |m, x| m.max(x.abs()));
        println!("{:<14} rms {:+5.1} dBFS ({:+4.1} re dry)   under 70 Hz {:+5.1}   peak {peak:5.2}", preset.name, rms_db(&l), rms_db(&l) - rms_db(&input), low_db(&l));
        write(&file, l, r);
        ui.tap(UndertowTaps::NOTE_HZ, 82.4).tap(UndertowTaps::VOICED, 1.0).tap(UndertowTaps::CONFIDENCE, 0.93);
        let picture = Picture::of(&ui.render(2.0));
        std::fs::write(format!("{dir}/undertow-{file}.png"), encode(&picture)).unwrap();
    }
}
