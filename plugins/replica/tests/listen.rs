//! The render bench (ignored by default): a capture's held-out audio
//! through Replica with its trained model, against what the hardware
//! returned — the plugin's own ESR against the device, end to end — and
//! the same through the model plus a cabinet and a room response; WAVs
//! of each, and a picture of the face with them loaded. Run with
//!
//! `cargo test --release -p stave-replica-vst3 --test listen -- --ignored --nocapture`
//!
//! `REPLICA_CAPTURE` (default /tmp/replica/captures/tanh-amp) is the
//! capture folder, `REPLICA_MODEL` its model, `REPLICA_CAB`/`REPLICA_ROOM`
//! the responses (defaults: the examples in ~/Music/Bitdepth/Captures),
//! `REPLICA_LISTEN_DIR` (default /tmp/replica) where the renders go.

mod common;

use std::path::{Path, PathBuf};

use common::{run, settle, BLOCK};
use stave_host::wav;
use stave_replica_vst3::{Replica, ReplicaParameters, ReplicaTaps, Request};
use stave_test::face::FaceDriver;
use stave_test::image::{encode, Picture};
use stave_test::PluginHarness;

fn env_path(key: &str, default: &str) -> PathBuf {
    std::env::var_os(key).map_or_else(|| PathBuf::from(default), PathBuf::from)
}

fn captures() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap()).join("Music/Bitdepth/Captures")
}

fn esr(y: &[f32], target: &[f32]) -> f64 {
    let e: f64 = y.iter().zip(target).map(|(a, b)| (f64::from(*a) - f64::from(*b)).powi(2)).sum();
    let s: f64 = target.iter().map(|b| f64::from(*b).powi(2)).sum();
    e / s
}

fn write(dir: &Path, name: &str, rate: u32, channels: Vec<Vec<f32>>) {
    wav::write(&dir.join(format!("{name}.wav")), &wav::Audio { sample_rate: rate, channels }).unwrap();
    println!("wrote {}", dir.join(format!("{name}.wav")).display());
}

/// `x` through a fresh instance with `model` and `ir`; both channels.
fn render(rate: u32, x: &[f32], model: Option<&Path>, ir: Option<&Path>, ir_mix: f64) -> (Vec<f32>, Vec<f32>, PluginHarness<Replica>) {
    let mut h = PluginHarness::<Replica>::new(rate as f32, BLOCK);
    h.set("ir mix", ir_mix);
    h.plugin().request(
        Some(model.map_or(Request::Nothing, |p| Request::Path(p.to_path_buf()))),
        Some(ir.map_or(Request::Nothing, |p| Request::Path(p.to_path_buf()))),
    );
    settle(&mut h, |p| p.sounding().0.is_some() == model.is_some() && p.sounding().1.is_some() == ir.is_some());
    let mut left = Vec::with_capacity(x.len());
    let mut right = Vec::with_capacity(x.len());
    for chunk in x.chunks(BLOCK) {
        let n = chunk.len();
        for ch in h.inputs_mut() {
            ch[..n].copy_from_slice(chunk);
            ch[n..].fill(0.0);
        }
        h.process(&[]);
        left.extend_from_slice(&h.outputs()[0][..n]);
        right.extend_from_slice(&h.outputs()[1][..n]);
    }
    (left, right, h)
}

#[test]
#[ignore = "writes renders and a face picture; needs a capture and models; prints the plugin's ESR against the hardware"]
fn render_bench() {
    let capture = env_path("REPLICA_CAPTURE", "/tmp/replica/captures/tanh-amp");
    let model = env_path("REPLICA_MODEL", &captures().join("Synthetic Tanh Amp.replica.json").to_string_lossy());
    let cab = env_path("REPLICA_CAB", &captures().join("Synthetic 4x12 Cab/ir.wav").to_string_lossy());
    let room = env_path("REPLICA_ROOM", &captures().join("Synthetic Hall.wav").to_string_lossy());
    let dir = env_path("REPLICA_LISTEN_DIR", "/tmp/replica");
    std::fs::create_dir_all(&dir).unwrap();

    // The held-out segment: the validation role of capture.json.
    let meta = stave_replica_vst3::Json::parse(&std::fs::read_to_string(capture.join("capture.json")).unwrap()).unwrap();
    let Some(stave_replica_vst3::Json::Array(segments)) = meta.get("segments") else { panic!("no segments") };
    let seg = segments.iter().find(|s| s.get("role").and_then(|r| r.str()) == Some("validation")).expect("a validation segment");
    let (start, len) = (seg.get("start").unwrap().num().unwrap() as usize, seg.get("len").unwrap().num().unwrap() as usize);
    let x = wav::read_range(&capture.join("input.wav"), start, len).unwrap();
    let hw = wav::read_range(&capture.join("output.wav"), start, len).unwrap();
    let rate = x.sample_rate;
    let (dry, hardware) = (x.channels[0].clone(), hw.channels[0].clone());

    let (replica, _, _) = render(rate, &dry, Some(&model), None, 1.0);
    // The model's history fills over its receptive field; judge after it.
    let skip = 4_096;
    println!("Replica against the hardware, held-out audio: ESR {:.5}", esr(&replica[skip..], &hardware[skip..]));
    write(&dir, "1-dry", rate, vec![dry.clone()]);
    write(&dir, "2-hardware", rate, vec![hardware.clone()]);
    write(&dir, "3-replica", rate, vec![replica]);
    let (l, r, _) = render(rate, &dry, Some(&model), Some(&cab), 1.0);
    write(&dir, "4-replica-cab", rate, vec![l, r]);
    let (l, r, mut h) = render(rate, &dry, Some(&model), Some(&room), 0.3);
    write(&dir, "5-replica-room", rate, vec![l, r]);

    // The face, with the model and the room loaded, mid-phrase.
    let _ = run(&mut h, &dry[..rate as usize]);
    let mut params = ReplicaParameters::default();
    params.shared = h.params().shared.clone();
    let mut ui = FaceDriver::with_params::<Replica>(params);
    ui.set("ir mix", 0.3);
    ui.tap(ReplicaTaps::DRIVE, 10f64.powf(-9.0 / 20.0));
    let picture = Picture::of(&ui.render(2.0));
    let png = dir.join("replica-face.png");
    std::fs::write(&png, encode(&picture)).unwrap();
    println!("wrote {}", png.display());
}
