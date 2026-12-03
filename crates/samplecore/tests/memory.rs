//! The memory bound, proven on a real library (docs/sampler/design.md §4):
//! a synthetic library (examples/synth_library.rs, 10 GiB by default)
//! loads streamed, and a seeded storm of up to 256 voices plays it in
//! real time while the process's resident memory is sampled every second.
//! It never exceeds the formula's bound, it does not grow, the disk is
//! never late, and every frame streamed through a checking bank is the
//! frame on disk.
//!
//! Ignored by default (it needs the library and minutes):
//!
//! ```sh
//! scripts/sampler-memory-test.sh   # on the mini: generates, runs, deletes
//! ```

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use samplecore::streaming::{self, Bank, Deadline};
use samplecore::synthetic::expected;
use samplecore::{stream, Note, NoteTag, Pool};

const RATE: f32 = 48_000.0;
const BLOCK: usize = 256;
const VOICES: usize = 256;

/// This process's resident memory, bytes (`ps`; off the audio path).
fn rss() -> u64 {
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().expect("ps");
    String::from_utf8_lossy(&out.stdout).trim().parse::<u64>().expect("an rss") * 1024
}

#[test]
#[ignore = "needs a generated library: scripts/sampler-memory-test.sh"]
fn a_library_streams_within_its_memory_bound() {
    let dir = PathBuf::from(std::env::var("SAMPLECORE_LIBRARY").expect("SAMPLECORE_LIBRARY: the generated library's folder"));
    let seconds: u64 = std::env::var("SAMPLECORE_STORM_S").ok().and_then(|s| s.parse().ok()).unwrap_or(600);
    let baseline = rss();
    let started = Instant::now();
    let loaded = streaming::load_sfz_file(&dir.join("library.sfz")).unwrap_or_else(|e| panic!("{e:?}"));
    let inst = Arc::new(loaded.instrument);
    let load_s = started.elapsed().as_secs_f64();
    let library_bytes: u64 = loaded.samples.iter().map(|p| std::fs::metadata(p).map_or(0, |m| m.len())).sum();
    let resident = inst.resident_bytes() as u64;
    let rings = streaming::ring_bytes(VOICES, 2) as u64 + streaming::ring_bytes(4, 2) as u64;
    const SLACK: u64 = 64 << 20;
    let bound = baseline + resident + rings + SLACK;
    let mut pool = Pool::<VOICES>::new(inst.clone());
    pool.prepare(RATE);
    // A second bank over the same files, read here frame by frame against
    // the watermarks: the streamer's data path under the storm's load.
    let check = Bank::new(streaming::files_of(&inst), 4, 2);
    check.set_deadline(Deadline::Offline);
    let mut check_state: Vec<(u32, u64, u32, u64)> = Vec::new(); // (gen, next frame, sample, end)
    let mut checked = 0u64;
    let mut samples_rss = Vec::new();
    let mut peak = 0u64;
    let mut held: Vec<(u8, u64)> = Vec::new();
    let blocks = seconds * RATE as u64 / BLOCK as u64;
    let t0 = Instant::now();
    let mut next_sample = Instant::now();
    let mut n = 0u32;
    for b in 0..blocks {
        // Notes: about 30 a second, held 0.2–3 s, velocities across layers.
        n = n.wrapping_add(1);
        if stream(n, 1).is_multiple_of(6) {
            let key = 21 + (stream(n, 2) % 88) as u8;
            let velocity = 0.05 + 0.95 * (stream(n, 3) % 1000) as f32 / 1000.0;
            pool.note_on(Note { key, velocity, seed: stream(n, 4) }, NoteTag { id: n as i32, channel: 0, key: i16::from(key) });
            held.push((key, b + 37 + u64::from(stream(n, 5) % 560)));
        }
        if b % 200 == 0 {
            pool.set_bend(((stream(n, 6) % 400) as f32 - 200.0) / 100.0);
        }
        let due: Vec<(u8, u64)> = held.iter().copied().filter(|&(_, at)| at <= b).collect();
        held.retain(|&(_, at)| at > b);
        for (key, _) in due {
            pool.note_off(NoteTag { id: -1, channel: 0, key: i16::from(key) });
        }
        for _ in 0..BLOCK {
            std::hint::black_box(pool.tick());
        }
        // Check 2 048 streamed frames a block.
        for slot in 0..4usize {
            if check_state.len() <= slot || check_state[slot].1 >= check_state[slot].3 {
                let sample = stream(n, 50 + slot as u32) % inst.samples.len() as u32;
                let s = &inst.samples[sample as usize];
                let from = s.resident_frames() as u64;
                let end = s.len() as u64;
                let gen = check.request(slot, sample, from, end);
                let st = (gen, from, sample, end);
                if check_state.len() <= slot {
                    check_state.push(st);
                } else {
                    check_state[slot] = st;
                }
            }
            let (gen, ref mut next, sample, end) = check_state[slot];
            let file: u32 = loaded.samples[sample as usize].file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse().ok()).expect("NNNNN.wav");
            let from = inst.samples[sample as usize].resident_frames() as u64;
            let mut avail = 0;
            for _ in 0..512 {
                if *next >= end {
                    break;
                }
                for c in 0..2u32 {
                    let got = check.frame(slot, gen, *next - from, c as usize, &mut avail).expect("offline waits");
                    assert_eq!(got.to_bits(), expected(file, *next, c).to_bits(), "file {file} frame {next} channel {c}");
                }
                *next += 1;
                checked += 1;
            }
            check.consume(slot, gen, *next - from);
        }
        // Real time: never run ahead of the clock.
        let due_at = t0 + Duration::from_secs_f64((b + 1) as f64 * BLOCK as f64 / f64::from(RATE));
        if let Some(wait) = due_at.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
        if Instant::now() >= next_sample {
            let r = rss();
            peak = peak.max(r);
            samples_rss.push(r);
            assert!(r <= bound, "resident {} MiB over the bound {} MiB at {:.0} s", r >> 20, bound >> 20, t0.elapsed().as_secs_f64());
            next_sample += Duration::from_secs(1);
        }
    }
    let tenth = (samples_rss.len() / 10).max(1);
    let early = samples_rss[tenth..2 * tenth].iter().sum::<u64>() / tenth as u64;
    let late = samples_rss[samples_rss.len() - tenth..].iter().sum::<u64>() / tenth as u64;
    println!("library        {:.2} GiB in {} samples, {} zones", library_bytes as f64 / (1u64 << 30) as f64, inst.samples.len(), inst.zones.len());
    println!("load           {load_s:.1} s");
    println!("bound          {} MiB = baseline {} + resident {} + rings {} + slack {}", bound >> 20, baseline >> 20, resident >> 20, rings >> 20, SLACK >> 20);
    println!("rss            peak {} MiB, early {} MiB, late {} MiB", peak >> 20, early >> 20, late >> 20);
    println!("underruns      {}", pool.underruns());
    println!("checked        {checked} streamed frames bit-exact");
    println!("storm          {seconds} s, {} voices at most", VOICES);
    assert_eq!(pool.underruns(), 0, "the disk was late");
    assert!(late <= early + (16 << 20), "resident memory grew: {} → {} MiB", early >> 20, late >> 20);
    assert!(checked > 0);
}
