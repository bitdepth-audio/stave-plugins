//! The audition bench (ignored by default): every factory preset over
//! four bars at 100 bpm — a drum loop, a plucked bass and strummed guitar
//! chords that ring out (so the field's grip on decays is heard) —
//! written to build/listen/lodestone-<preset>.wav beside a picture of the
//! face, with levels printed against the dry. Run with
//! `cargo test --release -p stave-lodestone-vst3 --test listen -- --ignored --nocapture`.

use stave::Plugin;
use stave_lodestone_vst3::{Lodestone, LodestoneParams, LodestoneTaps, LATENCY};
use stave_test::face::FaceDriver;
use stave_test::image::{encode, Picture};
use stave_test::PluginHarness;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;
/// A beat at 100 bpm.
const BEAT: usize = 28_800;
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

/// A plucked string (Karplus–Strong) of `hz` into `out` at `at`.
fn string(out: &mut [f32], rng: &mut Rng, at: usize, hz: f32, amp: f32, len: usize, loss: f32) {
    let period = (FS / hz) as usize;
    let mut ring: Vec<f32> = (0..period).map(|_| rng.bipolar()).collect();
    for i in 0..len.min(out.len() - at) {
        let j = i % period;
        let next = 0.5 * (ring[j] + ring[(j + 1) % period]) * loss;
        out[at + i] += ring[j] * amp;
        ring[j] = next;
    }
}

fn phrase() -> Vec<f32> {
    let n = BARS * 4 * BEAT;
    let mut out = vec![0.0f32; n + 2 * BEAT];
    let mut rng = Rng(0x1357_9BDF);
    let tau = std::f32::consts::TAU;
    for beat in 0..BARS * 4 {
        let at = beat * BEAT;
        if beat % 2 == 0 {
            let mut phase = 0.0f32;
            for i in 0..BEAT / 2 {
                let t = i as f32 / FS;
                phase += (50.0 + 120.0 * (-t * 30.0).exp()) / FS;
                out[at + i] += 0.6 * (tau * phase).sin() * (-t * 8.0).exp();
            }
        } else {
            for i in 0..BEAT / 3 {
                let t = i as f32 / FS;
                out[at + i] += (0.25 * rng.bipolar() + 0.15 * (tau * 200.0 * t).sin()) * (-t * 20.0).exp();
            }
        }
        for half in 0..2 {
            let at = at + half * BEAT / 2;
            for i in 0..BEAT / 10 {
                out[at + i] += 0.08 * rng.bipolar() * (-(i as f32 / FS) * 80.0).exp();
            }
        }
    }
    // The bass: eighths on E2, G2, A2, D3.
    let bass = [82.4f32, 82.4, 98.0, 110.0, 82.4, 82.4, 146.8, 110.0];
    for k in 0..BARS * 8 {
        string(&mut out, &mut rng, k * BEAT / 2, bass[k % bass.len()], 0.35, BEAT / 2, 0.996);
    }
    // The chords: Em, C, G, D strummed on beat one of each bar, ringing.
    let chords = [[164.8f32, 196.0, 246.9, 329.6], [130.8, 196.0, 261.6, 329.6], [196.0, 246.9, 293.7, 392.0], [146.8, 220.0, 293.7, 370.0]];
    for (bar, chord) in chords.iter().enumerate() {
        for (s, hz) in chord.iter().enumerate() {
            string(&mut out, &mut rng, bar * 4 * BEAT + s * 600, *hz, 0.16, 4 * BEAT, 0.9995);
        }
    }
    out.truncate(n + BEAT);
    out
}

fn render(h: &mut PluginHarness<Lodestone>, input: &[f32]) -> (Vec<f32>, Vec<f32>) {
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
        stave_host::wav::write(std::path::Path::new(&format!("{dir}/lodestone-{name}.wav")), &audio).unwrap();
    };
    let dry_peak = input.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    println!("dry            rms {:+5.1} dBFS   peak {dry_peak:5.2}", rms_db(&input));
    write("dry", input.clone(), input.clone());
    for preset in Lodestone::presets(&LodestoneParams::default()) {
        let file = preset.name.replace(' ', "_").to_lowercase();
        let mut h = PluginHarness::<Lodestone>::new(FS, BLOCK);
        let mut ui = FaceDriver::of::<Lodestone>();
        for (id, v) in &preset.values {
            h.set(*id, *v);
            ui.set(*id, *v);
        }
        h.prepare(FS, BLOCK); // start at the preset, no glide
        let (l, r) = render(&mut h, &input);
        let peak = l.iter().chain(&r).fold(0.0f32, |m, x| m.max(x.abs()));
        let level = rms_db(&l);
        // How much of the output is the field's doing: what differs from
        // the dry (aligned, level-matched).
        let lat = LATENCY as usize;
        let g = 10f32.powf((level - rms_db(&input)) / 20.0);
        let diff: Vec<f32> = (lat..l.len()).map(|i| l[i] - g * input[i - lat]).collect();
        println!(
            "{:<14} rms {level:+5.1} dBFS ({:+4.1} re dry)   changed {:+5.1} dB re dry   peak {peak:5.2}",
            preset.name, level - rms_db(&input), rms_db(&diff) - rms_db(&input)
        );
        write(&file, l, r);
        ui.tap(LodestoneTaps::SPACING, 0.06).tap(LodestoneTaps::BALL, 0.12).tap(LodestoneTaps::STUCK, 0.6);
        let picture = Picture::of(&ui.render(2.0));
        std::fs::write(format!("{dir}/lodestone-{file}.png"), encode(&picture)).unwrap();
    }
}
