//! Shared by Streak's test binaries: the three materials (a drum loop,
//! a plucked phrase, a pad — all synthesized, seeded, deterministic)
//! and the render loop (any block size, an optional host clock).

#![allow(dead_code)]

use stave::Transport;
use stave_streak_vst3::Streak;
use stave_test::PluginHarness;

pub const FS: f32 = 48_000.0;

/// A tiny deterministic noise source.
pub struct Noise(u32);

impl Noise {
    pub fn new(seed: u32) -> Self {
        Noise(seed | 1)
    }
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// Two bars of 120 BPM 4/4: kick on the beats, snare on 2 and 4,
/// closed hats on the eighths (stereo: the hats sit right).
pub fn drum_loop(seconds: f32) -> (Vec<f32>, Vec<f32>) {
    let n = (FS * seconds) as usize;
    let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
    let eighth = (FS * 0.25) as usize;
    let mut noise = Noise::new(0xD12A);
    let mut hp = 0.0f32;
    for e in 0..n / eighth {
        let at = e * eighth;
        let beat = e / 2;
        let on_beat = e % 2 == 0;
        for i in 0..(FS * 0.3) as usize {
            let t = i as f32 / FS;
            if at + i >= n {
                break;
            }
            let mut c = 0.0;
            let mut hat = 0.0;
            if on_beat {
                // Kick: a falling sine.
                let f = 50.0 + 90.0 * (-t * 30.0).exp();
                c += 0.9 * (core::f32::consts::TAU * f * t).sin() * (-t * 9.0).exp();
                if beat % 2 == 1 {
                    // Snare: a tone and a noise burst.
                    c += 0.35 * (core::f32::consts::TAU * 185.0 * t).sin() * (-t * 25.0).exp();
                    c += 0.5 * noise.next() * (-t * 18.0).exp();
                }
            }
            if i < (FS * 0.06) as usize {
                let x = noise.next();
                hat = (x - hp) * 0.3 * (-t * 70.0).exp();
                hp = x;
            }
            l[at + i] += c + 0.4 * hat;
            r[at + i] += c + hat;
        }
    }
    (l, r)
}

/// A plucked phrase (Karplus–Strong): an A-minor run, a note every
/// 300 ms.
pub fn plucks(seconds: f32) -> (Vec<f32>, Vec<f32>) {
    let n = (FS * seconds) as usize;
    let mut out = vec![0.0f32; n];
    let notes = [110.0f32, 130.81, 164.81, 220.0, 261.63, 329.63, 261.63, 196.0, 146.83, 220.0, 293.66, 440.0];
    let mut noise = Noise::new(0x9E37);
    let step = (FS * 0.3) as usize;
    for (k, start) in (0..n).step_by(step).enumerate() {
        let hz = notes[k % notes.len()];
        let period = (FS / hz) as usize;
        let mut ring: Vec<f32> = (0..period).map(|_| noise.next()).collect();
        for i in 0..(FS * 1.2) as usize {
            if start + i >= n {
                break;
            }
            let j = i % period;
            let next = 0.5 * (ring[j] + ring[(j + 1) % period]) * 0.995;
            out[start + i] += ring[j] * 0.3;
            ring[j] = next;
        }
    }
    (out.clone(), out)
}

/// A pad: three detuned saws per ear, a slow swell and a slow filter.
pub fn pad(seconds: f32) -> (Vec<f32>, Vec<f32>) {
    let n = (FS * seconds) as usize;
    let mut ch = [vec![0.0f32; n], vec![0.0f32; n]];
    for (c, out) in ch.iter_mut().enumerate() {
        let detune = [0.0f32, 0.006, -0.007];
        let mut phase = [0.0f32; 3];
        let mut lp = 0.0f32;
        for (i, y) in out.iter_mut().enumerate() {
            let t = i as f32 / FS;
            let mut s = 0.0;
            for (k, ph) in phase.iter_mut().enumerate() {
                let hz = 146.83 * (1.0 + detune[k] + 0.002 * c as f32);
                *ph = (*ph + hz / FS).fract();
                s += 2.0 * *ph - 1.0;
            }
            let cutoff = 400.0 + 1_600.0 * (0.5 - 0.5 * (t * 1.3).cos());
            lp += (s - lp) * (1.0 - (-core::f32::consts::TAU * cutoff / FS).exp());
            let swell = 0.15 + 0.2 * (0.5 - 0.5 * (t * 0.9).cos());
            *y = lp * swell;
        }
    }
    let [l, r] = ch;
    (l, r)
}

/// A host clock at `bpm`, playing from the downbeat.
#[derive(Clone, Copy)]
pub struct Clock {
    pub bpm: f64,
}

/// Render stereo `input` in blocks of `block` frames with `set` applied
/// before prepare; with `clock`, every block sees the host's tempo and
/// position. Returns (left, right).
pub fn render(set: &[(&str, f64)], input: &(Vec<f32>, Vec<f32>), block: usize, clock: Option<Clock>) -> (Vec<f32>, Vec<f32>) {
    let mut h = harness(set, block);
    render_with(&mut h, input, block, clock)
}

pub fn harness(set: &[(&str, f64)], block: usize) -> PluginHarness<Streak> {
    set.iter()
        .fold(PluginHarness::<Streak>::builder().sample_rate(FS).block_size(block), |b, (n, v)| b.set(n, *v))
        .build()
}

pub fn render_with(
    h: &mut PluginHarness<Streak>,
    input: &(Vec<f32>, Vec<f32>),
    block: usize,
    clock: Option<Clock>,
) -> (Vec<f32>, Vec<f32>) {
    let n = input.0.len();
    let (mut l, mut r) = (Vec::with_capacity(n), Vec::with_capacity(n));
    let mut done = 0;
    while done < n {
        let frames = block.min(n - done);
        h.set_transport(clock.map(|c| Transport {
            playing: true,
            tempo_bpm: Some(c.bpm),
            ppq_position: Some(done as f64 / f64::from(FS) * c.bpm / 60.0),
            song_pos_seconds: Some(done as f64 / f64::from(FS)),
        }));
        h.input_mut(0)[..frames].copy_from_slice(&input.0[done..done + frames]);
        h.input_mut(1)[..frames].copy_from_slice(&input.1[done..done + frames]);
        h.process_frames(frames, &[], &[]);
        l.extend_from_slice(&h.outputs()[0][..frames]);
        r.extend_from_slice(&h.outputs()[1][..frames]);
        done += frames;
    }
    (l, r)
}

/// The three demo settings (the factory presets' faces), by name.
pub const DRUM_SWEEP: &[(&str, f64)] = &[
    ("low", 0.45), ("high", 0.92), ("sort", 1.0), ("grain", 12.0), ("window", 3.0), ("streak", 0.5), ("angle", 0.25),
];
pub const PLUCK_STAIRS: &[(&str, f64)] = &[
    ("low", 0.25), ("high", 0.8), ("sort", 2.0), ("grain", 60.0), ("window", 2.0), ("streak", 0.6), ("glue", 1.0),
    ("mix", 0.8),
];
pub const PAD_TIDE: &[(&str, f64)] = &[
    ("low", 0.2), ("high", 1.0), ("direction", 2.0), ("grain", 160.0), ("window", 4.0), ("angle", 0.6),
];
