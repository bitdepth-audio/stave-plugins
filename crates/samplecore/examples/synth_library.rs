//! A synthetic sample library for the streaming memory test: `--files`
//! 24-bit stereo WAVs of `--seconds` each (default 8,192 × 4.55 s ≈
//! 10 GiB), and one SFZ mapping them across keys, velocities and round
//! robins, half of them looped (sustain loops with a 100 ms crossfade).
//!
//! Every frame is checkable: each channel's low byte is a hash of
//! (file, frame, channel), above it a seeded tone, so the test can prove
//! that every frame it streamed is the one on disk. The data is real
//! (not sparse, not cloned), so every read reaches the disk; writing runs
//! at disk speed.
//!
//! ```sh
//! cargo run --release -p samplecore --example synth_library -- <dir> [--files N] [--seconds S]
//! ```

use std::io::Write as _;
use std::path::{Path, PathBuf};

use samplecore::synthetic::{frame_value, LIBRARY_RATE};

fn wav_header(frames: u64) -> Vec<u8> {
    let data = frames * 6;
    let mut b = Vec::with_capacity(44);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&((36 + data) as u32).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&LIBRARY_RATE.to_le_bytes());
    b.extend_from_slice(&(LIBRARY_RATE * 6).to_le_bytes());
    b.extend_from_slice(&6u16.to_le_bytes());
    b.extend_from_slice(&24u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(data as u32).to_le_bytes());
    b
}

fn write_file(path: &Path, file: u32, frames: u64) -> std::io::Result<()> {
    let mut out = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(path)?);
    out.write_all(&wav_header(frames))?;
    let mut buf = Vec::with_capacity(6 * 4096);
    for start in (0..frames).step_by(4096) {
        buf.clear();
        for f in start..(start + 4096).min(frames) {
            for c in 0..2 {
                let v = frame_value(file, f, c);
                buf.extend_from_slice(&v.to_le_bytes()[..3]);
            }
        }
        out.write_all(&buf)?;
    }
    out.flush()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let dir = PathBuf::from(args.get(1).expect("usage: synth_library <dir> [--files N] [--seconds S]"));
    let opt = |name: &str, default: f64| -> f64 {
        args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok()).unwrap_or(default)
    };
    let files = opt("--files", 8_192.0) as u32;
    let seconds = opt("--seconds", 4.55);
    let frames = (seconds * f64::from(LIBRARY_RATE)) as u64;
    std::fs::create_dir_all(dir.join("samples")).expect("create the library folder");
    let started = std::time::Instant::now();
    let sfz = samplecore::synthetic::sfz(files, frames);
    for file in 0..files {
        write_file(&dir.join(format!("samples/{file:05}.wav")), file, frames).expect("write a sample");
    }
    std::fs::write(dir.join("library.sfz"), sfz).expect("write the sfz");
    let bytes = u64::from(files) * (44 + frames * 6);
    println!(
        "{files} files × {frames} frames: {:.2} GiB in {:.1} s",
        bytes as f64 / (1u64 << 30) as f64,
        started.elapsed().as_secs_f64()
    );
}
