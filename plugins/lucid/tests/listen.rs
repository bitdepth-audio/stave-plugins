//! The audition bench (ignored by default): every factory preset over
//! eight bars of a small mix at 100 bpm — kick, snare and hats, a plucked
//! bass, strummed chords, and a bright saw pad with a resonant 2.8 kHz
//! honk — written to build/listen/lucid-<preset>.wav, with what each
//! does printed against the dry: the level, the K-weighted loudness, the
//! change in four regions, and the readout's words. Run with
//! `cargo test --release -p stave-lucid-vst3 --test listen -- --ignored --nocapture`.

use stave::dsp::primitives::spectral::{Complex, Fft};
use stave::Plugin;
use stave_lucid_vst3::bands::BANDS;
use stave_lucid_vst3::feed::CURVE;
use stave_lucid_vst3::{describe, Lucid, LucidParams};
use stave_test::PluginHarness;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;
/// A beat at 100 bpm.
const BEAT: usize = 28_800;
const BARS: usize = 8;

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

/// A two-pole resonator over `x` at `hz` (the pad's honk).
fn honk(x: &mut [f32], hz: f32, r: f32, amount: f32) {
    let c = 2.0 * r * (std::f32::consts::TAU * hz / FS).cos();
    let (mut y1, mut y2) = (0.0f32, 0.0f32);
    for v in x.iter_mut() {
        let y = (1.0 - r) * *v + c * y1 - r * r * y2;
        (y2, y1) = (y1, y);
        *v += amount * y;
    }
}

fn mix() -> Vec<f32> {
    let n = BARS * 4 * BEAT;
    let mut out = vec![0.0f32; n + 2 * BEAT];
    let mut rng = Rng(0x2468_ACE1);
    let tau = std::f32::consts::TAU;
    for beat in 0..BARS * 4 {
        let at = beat * BEAT;
        if beat % 2 == 0 {
            let mut phase = 0.0f32;
            for i in 0..BEAT / 2 {
                let t = i as f32 / FS;
                phase += (50.0 + 120.0 * (-t * 30.0).exp()) / FS;
                out[at + i] += 0.55 * (tau * phase).sin() * (-t * 8.0).exp();
            }
        } else {
            for i in 0..BEAT / 3 {
                let t = i as f32 / FS;
                out[at + i] += (0.22 * rng.bipolar() + 0.12 * (tau * 200.0 * t).sin()) * (-t * 20.0).exp();
            }
        }
        for half in 0..2 {
            let at = at + half * BEAT / 2;
            for i in 0..BEAT / 10 {
                out[at + i] += 0.06 * rng.bipolar() * (-(i as f32 / FS) * 80.0).exp();
            }
        }
    }
    let bass = [82.4f32, 82.4, 98.0, 110.0, 82.4, 82.4, 146.8, 110.0];
    for k in 0..BARS * 8 {
        string(&mut out, &mut rng, k * BEAT / 2, bass[k % bass.len()], 0.3, BEAT / 2, 0.996);
    }
    let chords = [[164.8f32, 196.0, 246.9, 329.6], [130.8, 196.0, 261.6, 329.6], [196.0, 246.9, 293.7, 392.0], [146.8, 220.0, 293.7, 370.0]];
    let mut pad = vec![0.0f32; out.len()];
    for bar in 0..BARS {
        let chord = chords[bar % 4];
        for (s, hz) in chord.iter().enumerate() {
            string(&mut out, &mut rng, bar * 4 * BEAT + s * 600, *hz, 0.13, 4 * BEAT, 0.9995);
            // The pad: a saw an octave up, held through the bar.
            for i in 0..4 * BEAT {
                let ph = (i as f32 * 2.0 * hz / FS).fract();
                pad[bar * 4 * BEAT + i] += 0.025 * (2.0 * ph - 1.0);
            }
        }
    }
    honk(&mut pad, 2_800.0, 0.995, 6.0);
    for (o, p) in out.iter_mut().zip(&pad) {
        *o += p;
    }
    out.truncate(n);
    out
}

fn render(h: &mut PluginHarness<Lucid>, input: &[f32]) -> (Vec<f32>, Vec<f32>) {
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

fn rms_db(x: &[f32]) -> f64 {
    10.0 * (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).log10()
}

fn filter(x: &[f32], b: [f64; 3], a: [f64; 2]) -> Vec<f32> {
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    x.iter()
        .map(|v| {
            let v = f64::from(*v);
            let y = b[0] * v + b[1] * x1 + b[2] * x2 - a[0] * y1 - a[1] * y2;
            (x2, x1, y2, y1) = (x1, v, y1, y);
            y as f32
        })
        .collect()
}

/// K-weighted level (BS.1770 filters at 48 kHz, ungated).
fn loudness(x: &[f32]) -> f64 {
    let s = filter(x, [1.535_124_859_586_97, -2.691_696_189_406_38, 1.198_392_810_852_85], [-1.690_659_293_182_41, 0.732_480_774_215_85]);
    rms_db(&filter(&s, [1.0, -2.0, 1.0], [-1.990_047_454_833_98, 0.990_072_250_366_21]))
}

/// Power in each region (Welch, 8192-point Hann).
fn regions(x: &[f32]) -> [f64; 4] {
    const N: usize = 8_192;
    let fft = Fft::<f32>::new(N);
    let mut bins = vec![Complex::default(); N / 2 + 1];
    let mut frame = vec![0.0f32; N];
    let mut acc = [0.0f64; 4];
    let edges = [20.0, 250.0, 2_000.0, 6_000.0, 20_000.0];
    let bin = f64::from(FS) / N as f64;
    let mut start = 0;
    while start + N <= x.len() {
        for i in 0..N {
            frame[i] = x[start + i] * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos());
        }
        fft.forward_real(&frame, &mut bins);
        for (k, b) in bins.iter().enumerate() {
            let f = k as f64 * bin;
            if let Some(r) = (0..4).find(|&r| f >= edges[r] && f < edges[r + 1]) {
                acc[r] += f64::from(b.norm_sqr());
            }
        }
        start += N / 2;
    }
    acc
}

#[test]
#[ignore = "writes audition WAVs to build/listen and prints what each preset does; asserts nothing"]
fn audition_every_preset() {
    let input = mix();
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/listen");
    std::fs::create_dir_all(dir).unwrap();
    let write = |name: &str, l: Vec<f32>, r: Vec<f32>| {
        let audio = stave_host::wav::Audio { sample_rate: FS as u32, channels: vec![l, r] };
        stave_host::wav::write(std::path::Path::new(&format!("{dir}/lucid-{name}.wav")), &audio).unwrap();
    };
    // Judge after the curve has settled.
    let from = 2 * 4 * BEAT;
    let dry = regions(&input[from..]);
    println!("dry            rms {:+5.1} dBFS  K {:+5.1}", rms_db(&input[from..]), loudness(&input[from..]));
    println!("{:<14} {:>6} {:>6} {:>7} {:>7} {:>7} {:>7}   readout", "preset", "rms", "K", "lows", "mids", "up-mid", "highs");
    write("dry", input.clone(), input.clone());
    for preset in Lucid::presets(&LucidParams::default()) {
        let file = preset.name.replace([' ', '&'], "_").to_lowercase();
        for matched in [true, false] {
            let mut h = PluginHarness::<Lucid>::new(FS, BLOCK);
            for (id, v) in &preset.values {
                h.set(*id, *v);
            }
            if !matched {
                h.set("level match", 0.0);
            }
            h.prepare(FS, BLOCK);
            let (l, r) = render(&mut h, &input);
            let wet = regions(&l[from..]);
            let change: Vec<String> = (0..4).map(|k| format!("{:+7.2}", 10.0 * (wet[k] / dry[k]).log10())).collect();
            let mut feed = vec![0.0f32; stave::telemetry::CAPTURE_LEN];
            h.telemetry().read_capture_channel(0, &mut feed);
            let words = describe(&feed[CURVE..CURVE + BANDS]);
            let name = if matched { preset.name.to_string() } else { "  (no match)".to_string() };
            println!(
                "{name:<14} {:+6.2} {:+6.2} {}   {words}",
                rms_db(&l[from..]) - rms_db(&input[from..]),
                loudness(&l[from..]) - loudness(&input[from..]),
                change.join(" ")
            );
            if matched {
                write(&file, l, r);
            }
        }
    }
}
