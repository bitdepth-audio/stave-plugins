//! The audition bench (ignored by default): a bass line, an 808 pattern
//! and a kick pattern from the sample library, each dry and through its
//! preset, plus the bass through "Laptop Speakers" — and every one of
//! those again through a small-speaker simulation (a fourth-order
//! high-pass at 180 Hz), which is where the missing fundamental earns
//! its keep. Writes WAVs and a picture of the face, prints levels. Run
//! with
//! `BALLAST_LISTEN_DIR=/tmp/ballast cargo test --release -p stave-ballast-vst3 --test listen -- --ignored --nocapture`
//! (`BALLAST_LIBRARY` overrides the sample library root). The material
//! is licensed for productions, not redistribution: renders stay out of
//! the repository.

use std::path::{Path, PathBuf};

use stave::dsp::units::hz;
use stave::dsp::{Biquad, FilterSpec, Stage};
use stave::Plugin;
use stave_ballast_vst3::{Ballast, BallastParameters, BallastTaps};
use stave_host::wav;
use stave_test::face::FaceDriver;
use stave_test::image::{encode, Picture};
use stave_test::PluginHarness;

const BLOCK: usize = 256;
const LIBRARY: &str = "/Volumes/Crucial X8/Sample Library";

fn library() -> PathBuf {
    std::env::var_os("BALLAST_LIBRARY").map_or_else(|| PathBuf::from(LIBRARY), PathBuf::from)
}

fn out_dir() -> PathBuf {
    std::env::var_os("BALLAST_LISTEN_DIR")
        .map_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/listen")), PathBuf::from)
}

/// A mono take: the first channel (or the mid of two).
fn mono(path: &Path, start_s: f64, seconds: f64) -> (u32, Vec<f32>) {
    let info = wav::read_info(path).unwrap();
    let rate = f64::from(info.sample_rate);
    let audio = wav::read_range(path, (start_s * rate) as usize, (seconds * rate) as usize).unwrap();
    let n = audio.channels[0].len();
    let k = audio.channels.len() as f32;
    let x = (0..n).map(|i| audio.channels.iter().map(|c| c[i]).sum::<f32>() / k).collect();
    (audio.sample_rate, x)
}

/// `hit` placed at each of `beats` (in beats at `bpm`), each choked by
/// the next, over `bars` bars of four.
fn pattern(rate: u32, hit: &[f32], bpm: f64, beats: &[f64], bars: usize) -> Vec<f32> {
    let beat = f64::from(rate) * 60.0 / bpm;
    let len = (beat * 4.0 * bars as f64) as usize + hit.len();
    let mut out = vec![0.0f32; len];
    let starts: Vec<usize> = (0..bars)
        .flat_map(|b| beats.iter().map(move |t| ((b as f64 * 4.0 + t) * beat) as usize))
        .collect();
    for (i, &s) in starts.iter().enumerate() {
        let end = starts.get(i + 1).copied().unwrap_or(len).min(s + hit.len());
        for (j, o) in out[s..end].iter_mut().enumerate() {
            // A 5 ms fade where the next hit chokes this one.
            let fade = ((end - s - j) as f32 / (0.005 * rate as f32)).min(1.0);
            *o += hit[j] * fade;
        }
    }
    out
}

fn preset_values(name: &str) -> Vec<(stave::prelude::ParamId, f64)> {
    Ballast::presets(&BallastParameters::default())
        .into_iter()
        .find(|p| p.name == name)
        .unwrap_or_else(|| panic!("no preset {name}"))
        .values
}

fn process(rate: u32, preset: Option<&str>, x: &[f32]) -> Vec<f32> {
    let Some(name) = preset else { return x.to_vec() };
    let mut h = PluginHarness::<Ballast>::new(rate as f32, BLOCK);
    for (id, v) in preset_values(name) {
        h.set(id, v);
    }
    h.prepare(rate as f32, BLOCK);
    let mut out = Vec::with_capacity(x.len());
    for chunk in x.chunks(BLOCK) {
        for ch in h.inputs_mut() {
            ch[..chunk.len()].copy_from_slice(chunk);
            ch[chunk.len()..].fill(0.0);
        }
        h.process(&[]);
        out.extend_from_slice(&h.outputs()[0][..chunk.len()]);
    }
    out
}

/// What a laptop's speakers leave: a fourth-order high-pass at 180 Hz.
fn small_speaker(rate: u32, x: &[f32]) -> Vec<f32> {
    let spec = FilterSpec::Highpass { frequency: hz(180.0), q: core::f32::consts::FRAC_1_SQRT_2 };
    let mut f = [Biquad::new(spec), Biquad::new(spec)];
    for s in &mut f {
        s.prepare(rate as f32);
    }
    x.iter().map(|v| f.iter_mut().fold(*v, |y, s| s.tick(y))).collect()
}

fn rms_db(x: &[f32]) -> f64 {
    10.0 * (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).max(1e-20).log10()
}

fn write(dir: &Path, name: &str, rate: u32, x: &[f32]) {
    let audio = wav::Audio { sample_rate: rate, channels: vec![x.to_vec(), x.to_vec()] };
    wav::write(&dir.join(format!("{name}.wav")), &audio).unwrap();
}

#[test]
#[ignore = "writes audition WAVs and a face picture; needs the sample library; asserts nothing"]
fn audition() {
    let lib = library();
    let dir = out_dir();
    std::fs::create_dir_all(&dir).unwrap();

    let (bass_rate, bass) = mono(&lib.join("Stems/DIMENSIONAL BLEED STEMS 4 DISCORD/BASS/BASS CLEAN.wav"), 30.0, 20.0);
    let (rate_808, hit_808) = mono(&lib.join("Drums/Kits/808/Ableton Core/Kick 808 Tone1 t.wav"), 0.0, 3.0);
    let pattern_808 = pattern(rate_808, &hit_808, 85.0, &[0.0, 1.5, 3.0], 4);
    let (kick_rate, kick_hit) = mono(&lib.join("Test Corpus/kicks/Kick 007.wav"), 0.0, 1.0);
    let kicks = pattern(kick_rate, &kick_hit, 120.0, &[0.0, 1.0, 2.0, 3.0], 4);

    let takes: [(&str, u32, &[f32], &str); 4] = [
        ("bass", bass_rate, &bass, "Bass Guitar"),
        ("808", rate_808, &pattern_808, "808 Weight"),
        ("kick", kick_rate, &kicks, "Kick Punch"),
        ("bass-laptop-speakers", bass_rate, &bass, "Laptop Speakers"),
    ];
    for (name, rate, x, preset) in takes {
        for (suffix, which) in [("before", None), ("after", Some(preset))] {
            if name == "bass-laptop-speakers" && which.is_none() {
                continue; // the bass's own "before"
            }
            let y = process(rate, which, x);
            let small = small_speaker(rate, &y);
            let peak = y.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            println!(
                "{name:<22} {suffix:<6} rms {:+6.1} dBFS  peak {peak:5.2}  on a small speaker {:+6.1} dBFS",
                rms_db(&y),
                rms_db(&small)
            );
            let stem = if name == "bass-laptop-speakers" { name.to_string() } else { format!("{name}-{suffix}") };
            write(&dir, &stem, rate, &y);
            write(&dir, &format!("{stem}-small-speaker"), rate, &small);
        }
    }

    // The face, playing a note: the ladder lit at the levels a 60 Hz
    // note at −6 dBFS makes at the defaults (H2..H5 −12, −13, −14.5,
    // −17.5 dBc).
    let mut ui = FaceDriver::of::<Ballast>();
    for (tap, db) in [
        (BallastTaps::FUNDAMENTAL, -6.0),
        (BallastTaps::SECOND, -18.0),
        (BallastTaps::THIRD, -18.9),
        (BallastTaps::FOURTH, -20.5),
        (BallastTaps::FIFTH, -23.5),
    ] {
        ui.tap(tap, 10f64.powf(db / 20.0));
    }
    let picture = Picture::of(&ui.render(2.0));
    std::fs::write(dir.join("ballast-face.png"), encode(&picture)).unwrap();
    println!("wrote {}", dir.display());
}
