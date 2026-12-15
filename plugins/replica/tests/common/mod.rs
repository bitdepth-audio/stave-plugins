//! What Replica's tests share: the fixtures, a WAV writer, and waiting
//! for the loader.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use stave_replica_vst3::Replica;
use stave_test::PluginHarness;

pub const RATE: f32 = 48_000.0;
pub const BLOCK: usize = 256;

pub fn fixtures() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures"))
}

pub fn fixture(name: &str) -> PathBuf {
    fixtures().join(name)
}

/// A scratch folder for this test binary and `name`.
pub fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("replica-tests-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A float32 WAV of `channels` (each the same length).
pub fn write_wav(path: &Path, rate: u32, channels: &[&[f32]]) {
    let frames = channels[0].len();
    let n = channels.len() as u16;
    let mut b = b"RIFF".to_vec();
    b.extend(((36 + frames * 4 * n as usize) as u32).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(3u16.to_le_bytes());
    b.extend(n.to_le_bytes());
    b.extend(rate.to_le_bytes());
    b.extend((rate * 4 * u32::from(n)).to_le_bytes());
    b.extend((4 * n).to_le_bytes());
    b.extend(32u16.to_le_bytes());
    b.extend(b"data");
    b.extend(((frames * 4 * n as usize) as u32).to_le_bytes());
    for i in 0..frames {
        for c in channels {
            b.extend(c[i].to_le_bytes());
        }
    }
    std::fs::write(path, b).unwrap();
}

/// Process silent blocks until `done` holds (the loader has delivered
/// and the engine taken it), at most five seconds.
pub fn settle(h: &mut PluginHarness<Replica>, mut done: impl FnMut(&Replica) -> bool) {
    let start = Instant::now();
    while !done(h.plugin()) {
        assert!(start.elapsed() < Duration::from_secs(10), "the loader never delivered: {:?}", h.plugin().status());
        for ch in h.inputs_mut() {
            ch.fill(0.0);
        }
        h.process(&[]);
        std::thread::sleep(Duration::from_millis(2));
    }
    // Let any crossfade finish.
    for _ in 0..16 {
        for ch in h.inputs_mut() {
            ch.fill(0.0);
        }
        h.process(&[]);
    }
}

/// Deterministic noise in ±1.
pub fn noise(seed: u64, n: usize) -> Vec<f32> {
    let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 40) as f32 / (1u64 << 23) as f32 - 1.0
        })
        .collect()
}

/// Run `x` (mono, on every input channel) through `h`; the first
/// channel's output.
pub fn run(h: &mut PluginHarness<Replica>, x: &[f32]) -> Vec<f32> {
    let mut out = Vec::with_capacity(x.len());
    for chunk in x.chunks(BLOCK) {
        let n = chunk.len();
        for ch in h.inputs_mut() {
            ch[..n].copy_from_slice(chunk);
            ch[n..].fill(0.0);
        }
        h.process(&[]);
        out.extend_from_slice(&h.outputs()[0][..n]);
    }
    out
}
