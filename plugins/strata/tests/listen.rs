//! The audition bench (ignored by default): every factory preset, and
//! every state at three VOLTAGEs, over guitar recordings named by
//! STRATA_LISTEN_SRC (a directory of mono 48 kHz WAVs), written to
//! $STRATA_LISTEN_OUT beside a picture of the face, with levels and the
//! cost of each QUALITY setting printed. Run with
//! `cargo test --release -p stave-strata-vst3 --test listen -- --ignored --nocapture`.

use std::path::{Path, PathBuf};
use std::time::Instant;

use stave::Plugin;
use stave_strata_vst3::{Strata, StrataParams, StrataTaps};
use stave_test::face::FaceDriver;
use stave_test::image::{encode, Picture};
use stave_test::PluginHarness;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;

fn render(h: &mut PluginHarness<Strata>, input: &[f32]) -> (Vec<f32>, Vec<f32>) {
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
    10.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).max(1e-12).log10()
}

fn sources() -> Vec<(String, Vec<f32>)> {
    let dir = std::env::var("STRATA_LISTEN_SRC").expect("STRATA_LISTEN_SRC: a directory of mono 48 kHz WAVs");
    let mut out = Vec::new();
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        if p.extension().is_some_and(|e| e == "wav") {
            let a = stave_host::wav::read(&p).unwrap();
            assert_eq!(a.sample_rate, 48_000, "{p:?}: convert to 48 kHz first");
            // Normalize each take to −18 dBFS RMS: a hot DI's level.
            let x = a.channels[0].clone();
            let g = 10f32.powf((-18.0 - rms_db(&x)) / 20.0);
            out.push((p.file_stem().unwrap().to_string_lossy().into_owned(), x.iter().map(|v| v * g).collect()));
        }
    }
    out
}

#[test]
#[ignore = "writes audition WAVs and face pictures; prints levels and cost; asserts nothing"]
fn audition() {
    let out = std::env::var("STRATA_LISTEN_OUT").expect("STRATA_LISTEN_OUT");
    std::fs::create_dir_all(&out).unwrap();
    let write = |name: &str, l: Vec<f32>, r: Vec<f32>| {
        let audio = stave_host::wav::Audio { sample_rate: FS as u32, channels: vec![l, r] };
        stave_host::wav::write(Path::new(&format!("{out}/{name}.wav")), &audio).unwrap();
    };
    let srcs = sources();
    for (src, input) in &srcs {
        write(&format!("{src}-dry"), input.clone(), input.clone());
        println!("{src}: dry {:+5.1} dBFS", rms_db(input));
        for preset in Strata::presets(&StrataParams::default()) {
            let file = preset.name.replace(' ', "_").to_lowercase();
            let mut h = PluginHarness::<Strata>::new(FS, BLOCK);
            for (id, v) in &preset.values {
                h.set(*id, *v);
            }
            h.prepare(FS, BLOCK);
            let (l, r) = render(&mut h, input);
            let peak = l.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            println!("  {:<16} rms {:+5.1} dBFS  peak {peak:4.2}", preset.name, rms_db(&l));
            write(&format!("{src}-preset-{file}"), l, r);
        }
        for state in 0..5 {
            for volts in [4.0, 9.0, 18.0] {
                let mut h = PluginHarness::<Strata>::builder()
                    .sample_rate(FS)
                    .block_size(BLOCK)
                    .set("state", f64::from(state))
                    .set("voltage", volts)
                    .set("adaa", 2.0)
                    .set("oversampling", 3.0)
                    .build();
                let (l, r) = render(&mut h, input);
                println!("  state {} {volts:>4} V  rms {:+5.1} dBFS", ["I", "II", "III", "IV", "V"][state as usize], rms_db(&l));
                write(&format!("{src}-state{}-{volts:.0}v", state + 1), l, r);
            }
        }
    }
    // Cost of each QUALITY setting (this machine, release build), state V.
    let (_, input) = &srcs[0];
    let n = input.len().min(48_000 * 10);
    for (ad, adn) in [(0.0, "OFF"), (1.0, "1ST"), (2.0, "2ND")] {
        for (os, osn) in [(0.0, "1x"), (1.0, "2x"), (2.0, "4x"), (3.0, "8x"), (4.0, "16x")] {
            let mut h = PluginHarness::<Strata>::builder()
                .sample_rate(FS)
                .block_size(BLOCK)
                .set("state", 4.0)
                .set("adaa", ad)
                .set("oversampling", os)
                .build();
            let t = Instant::now();
            let _ = render(&mut h, &input[..n]);
            let ns = t.elapsed().as_nanos() as f64 / n as f64;
            println!("cost ADAA {adn} {osn:>3}: {ns:6.0} ns/frame (stereo) = {:4.1}% of real time", 100.0 * ns * 1e-9 * f64::from(FS));
        }
    }
    let mut ui = FaceDriver::of::<Strata>();
    ui.tap(StrataTaps::BLOCK, 0.32).tap(StrataTaps::SAG, 0.08).tap(StrataTaps::STARVE, 0.0);
    std::fs::write(format!("{out}/face.png"), encode(&Picture::of(&ui.render(2.0)))).unwrap();
}
