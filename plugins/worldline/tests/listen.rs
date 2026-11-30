//! The audition bench (ignored by default): every factory preset over
//! four bars of a 120 bpm loop (kick, snare, hats, a plucked line),
//! written to build/listen/worldline-<preset>.wav beside a picture of
//! the face on that preset, with the output levels printed. Run with
//! `cargo test --release -p stave-worldline-vst3 --test listen -- --ignored --nocapture`.

use stave::Plugin;
use stave_test::face::FaceDriver;
use stave_test::image::{encode, Picture};
use stave_test::PluginHarness;
use stave_worldline_vst3::{Worldline, WorldlineParams, WorldlineTaps};

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;
/// A beat at 120 bpm.
const BEAT: usize = 24_000;
const BARS: usize = 4;

struct Rng(u32);

impl Rng {
    fn bipolar(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// Four bars: kick on 1 and 3, snare on 2 and 4, hats on the eighths,
/// a plucked A-minor line over them.
fn phrase() -> Vec<f32> {
    let n = BARS * 4 * BEAT;
    let mut out = vec![0.0f32; n + BEAT];
    let mut rng = Rng(0x9E37_79B9);
    let tau = std::f32::consts::TAU;
    for beat in 0..BARS * 4 {
        let at = beat * BEAT;
        if beat % 2 == 0 {
            let mut phase = 0.0f32;
            for i in 0..BEAT / 2 {
                let t = i as f32 / FS;
                phase += (48.0 + 140.0 * (-t * 35.0).exp()) / FS;
                out[at + i] += 0.7 * (tau * phase).sin() * (-t * 9.0).exp();
            }
        } else {
            for i in 0..BEAT / 3 {
                let t = i as f32 / FS;
                out[at + i] += (0.3 * rng.bipolar() + 0.2 * (tau * 190.0 * t).sin()) * (-t * 22.0).exp();
            }
        }
        for eighth in 0..2 {
            let at = at + eighth * BEAT / 2;
            let mut last = 0.0f32;
            for i in 0..BEAT / 8 {
                let x = rng.bipolar();
                out[at + i] += 0.12 * (x - last) * (-(i as f32 / FS) * 90.0).exp();
                last = x;
            }
        }
    }
    let notes = [220.0f32, 261.63, 329.63, 440.0, 392.0, 329.63, 261.63, 196.0];
    for k in 0..BARS * 8 {
        let period = (FS / notes[k % notes.len()]) as usize;
        let mut ring: Vec<f32> = (0..period).map(|_| rng.bipolar()).collect();
        let at = k * BEAT / 2;
        for i in 0..BEAT {
            let j = i % period;
            let next = 0.5 * (ring[j] + ring[(j + 1) % period]) * 0.994;
            out[at + i] += ring[j] * 0.22;
            ring[j] = next;
        }
    }
    out.truncate(n);
    out
}

fn render(h: &mut PluginHarness<Worldline>, input: &[f32]) -> (Vec<f32>, Vec<f32>) {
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

#[test]
#[ignore = "writes audition WAVs and face pictures to build/listen and prints levels; asserts nothing"]
fn audition_every_preset() {
    let input = phrase();
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/listen");
    std::fs::create_dir_all(dir).unwrap();
    let write = |name: &str, l: Vec<f32>, r: Vec<f32>| {
        let audio = stave_host::wav::Audio { sample_rate: FS as u32, channels: vec![l, r] };
        stave_host::wav::write(std::path::Path::new(&format!("{dir}/worldline-{name}.wav")), &audio).unwrap();
    };
    let dry_peak = input.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    println!("dry            rms {:+5.1} dBFS   peak {dry_peak:5.2}", rms_db(&input));
    write("dry", input.clone(), input.clone());
    for preset in Worldline::presets(&WorldlineParams::default()) {
        let file = preset.name.replace(' ', "_").to_lowercase();
        let mut h = PluginHarness::<Worldline>::new(FS, BLOCK);
        let mut ui = FaceDriver::of::<Worldline>();
        for (id, v) in &preset.values {
            h.set(*id, *v);
            ui.set(*id, *v);
        }
        h.prepare(FS, BLOCK); // start at the preset, no glide
        let (l, r) = render(&mut h, &input);
        let peak = l.iter().chain(&r).fold(0.0f32, |m, x| m.max(x.abs()));
        println!("{:<14} rms {:+5.1} dBFS   peak {peak:5.2}", preset.name, rms_db(&l));
        write(&file, l, r);
        // The face, three quarters through the bar.
        ui.tap(WorldlineTaps::CYCLE_PHASE, 0.72);
        let picture = Picture::of(&ui.render(2.0));
        std::fs::write(format!("{dir}/worldline-{file}.png"), encode(&picture)).unwrap();
    }
}
