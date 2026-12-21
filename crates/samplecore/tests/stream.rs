//! Streaming's laws on a small synthetic library written to disk: a
//! streamed instrument renders bit-identically to the same instrument
//! resident (loops, sustain exits, offsets, round robins, the pedal); in
//! real time at a realistic load the disk is never late; a storm of
//! retargets never plays a frame of an earlier request; and memory holds
//! what the formula says.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use samplecore::streaming::{self, Bank, Deadline, PRELOAD};
use samplecore::synthetic::{expected, frame_value, sfz, LIBRARY_RATE};
use samplecore::{sfz as sfzmod, stream, Instrument, Note, NoteTag, Pool};

const RATE: f32 = 48_000.0;

fn write_wav(path: &Path, file: u32, frames: u64) {
    let mut b = Vec::with_capacity(44 + frames as usize * 6);
    let data = frames * 6;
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
    for f in 0..frames {
        for c in 0..2 {
            b.extend_from_slice(&frame_value(file, f, c).to_le_bytes()[..3]);
        }
    }
    std::fs::write(path, b).expect("write a wav");
}

/// A library of `files` samples of `frames` frames in a fresh folder.
fn library(name: &str, files: u32, frames: u64) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("samplecore-{name}-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("samples")).expect("temp folder");
    for f in 0..files {
        write_wav(&dir.join(format!("samples/{f:05}.wav")), f, frames);
    }
    std::fs::write(dir.join("library.sfz"), sfz(files, frames)).expect("sfz");
    dir
}

fn performance<const V: usize>(p: &mut Pool<V>, seed: u32, blocks: usize) -> Vec<f32> {
    let mut out = Vec::new();
    let mut held: Vec<(u8, usize)> = Vec::new();
    for b in 0..blocks {
        if stream(seed, b as u32).is_multiple_of(3) {
            // The 24 files are keys 21..=44 in the softest layer (1..=32).
            let key = 21 + (stream(seed ^ 1, b as u32) % 24) as u8;
            let velocity = 0.01 + 0.24 * (stream(seed ^ 2, b as u32) % 100) as f32 / 100.0;
            p.note_on(Note { key, velocity, seed: stream(seed ^ 3, b as u32) }, NoteTag { id: b as i32, channel: 0, key: i16::from(key) });
            held.push((key, b + 5 + (stream(seed ^ 4, b as u32) % 300) as usize));
        }
        if b % 97 == 0 {
            p.sustain(b % 2 == 0);
        }
        for (k, _) in held.iter().filter(|&&(_, at)| at == b) {
            p.note_off(NoteTag { id: -1, channel: 0, key: i16::from(*k) });
        }
        held.retain(|&(_, at)| at > b);
        for _ in 0..256 {
            let (l, r) = p.tick();
            out.push(l);
            out.push(r);
        }
    }
    out
}

/// Two performances of 750 blocks (4 s), a test each: every test stays
/// in seconds on a loaded gate.
#[test]
fn streamed_renders_are_bit_identical_to_resident_ones() {
    streamed_matches_resident("ident", 7);
}

#[test]
fn streamed_renders_are_bit_identical_in_another_performance() {
    streamed_matches_resident("ident-other", 11);
}

fn streamed_matches_resident(name: &str, seed: u32) {
    // 3 s samples: well past the preload, so most of every note streams.
    let dir = library(name, 24, 3 * u64::from(LIBRARY_RATE));
    let resident = sfzmod::load_file(&dir.join("library.sfz")).expect("resident");
    let streamed = streaming::load_sfz_file(&dir.join("library.sfz")).expect("streamed");
    assert!(streamed.instrument.samples.iter().all(|s| s.file.is_some()), "every sample streams");
    assert!(streamed.instrument.resident_bytes() * 4 < resident.instrument.resident_bytes(), "streaming holds far less");
    let mut a = Pool::<64>::new(Arc::new(resident.instrument));
    let mut b = Pool::<64>::new(Arc::new(streamed.instrument));
    a.prepare(RATE);
    b.prepare(RATE);
    b.set_deadline(Deadline::Offline);
    let (x, y) = (performance(&mut a, seed, 750), performance(&mut b, seed, 750));
    assert!(x.iter().any(|v| v.abs() > 1e-3), "it played");
    let first = x.iter().zip(&y).position(|(p, q)| p.to_bits() != q.to_bits());
    assert_eq!(first, None, "streamed and resident differ from value {first:?}");
    assert_eq!(b.underruns(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn in_real_time_the_disk_is_never_late() {
    let dir = library("live", 64, 4 * u64::from(LIBRARY_RATE));
    let streamed = streaming::load_sfz_file(&dir.join("library.sfz")).expect("streamed");
    let mut p = Pool::<64>::new(Arc::new(streamed.instrument));
    p.prepare(RATE);
    p.set_deadline(Deadline::Realtime);
    let t0 = Instant::now();
    let blocks = 3 * RATE as usize / 256;
    let mut n = 0u32;
    for b in 0..blocks {
        // The 64 files are keys 21..=84 in the softest layer.
        for _ in 0..2 {
            n += 1;
            let key = 21 + (stream(n, 1) % 64) as u8;
            p.note_on(Note { key, velocity: 0.15, seed: n }, NoteTag { id: n as i32, channel: 0, key: i16::from(key) });
        }
        for _ in 0..256 {
            std::hint::black_box(p.tick());
        }
        let due = t0 + Duration::from_secs_f64((b + 1) as f64 * 256.0 / f64::from(RATE));
        if let Some(w) = due.checked_duration_since(Instant::now()) {
            std::thread::sleep(w);
        }
    }
    assert!(p.active_voices() > 32, "a full pool streamed");
    assert_eq!(p.underruns(), 0, "the disk was late");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn retargets_never_play_a_stale_frame() {
    let dir = library("retarget", 8, 2 * u64::from(LIBRARY_RATE));
    let loaded = streaming::load_sfz_file(&dir.join("library.sfz")).expect("streamed");
    let inst: Instrument = loaded.instrument;
    let bank = Bank::new(streaming::files_of(&inst), 2, 2);
    bank.set_deadline(Deadline::Offline);
    let file_of = |s: u32| -> u32 { loaded.samples[s as usize].file_stem().unwrap().to_str().unwrap().parse().unwrap() };
    for i in 0..400u32 {
        let slot = (i % 2) as usize;
        let sample = stream(i, 1) % inst.samples.len() as u32;
        let s = &inst.samples[sample as usize];
        let from = s.resident_frames() as u64 + u64::from(stream(i, 2) % 10_000);
        let to = (from + 1 + u64::from(stream(i, 3) % 30_000)).min(s.len() as u64);
        let gen = bank.request(slot, sample, from, to);
        // Read only some of the run before the next retarget.
        let mut avail = 0;
        let read = (to - from).min(u64::from(stream(i, 4) % 20_000));
        for k in 0..read {
            for c in 0..2 {
                let v = bank.frame(slot, gen, k, c, &mut avail).expect("offline waits");
                assert_eq!(v.to_bits(), expected(file_of(sample), from + k, c as u32).to_bits(), "request {i} frame {k}");
            }
            if k % 1_024 == 0 {
                bank.consume(slot, gen, k);
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn memory_is_what_the_formula_says() {
    let frames = 4 * u64::from(LIBRARY_RATE);
    let dir = library("formula", 16, frames);
    let loaded = streaming::load_sfz_file(&dir.join("library.sfz")).expect("streamed");
    let inst = &loaded.instrument;
    // Heads, plus for the even (looped, sustain) files the loop with its
    // crossfade lead-in and the interpolator's reach, and PRELOAD frames past its end.
    // loop_end is inclusive in SFZ: the loop ends (exclusive) one past it.
    let (ls, le, xf) = (frames / 2, frames / 2 + samplecore::synthetic::LOOP + 1, u64::from(LIBRARY_RATE) / 10);
    let g = samplecore::interp::HALF as u64 + 2;
    let looped_span = (le + PRELOAD as u64) - (ls - xf - g);
    let expect = 16 * PRELOAD as u64 * 2 * 4 + 8 * looped_span * 2 * 4;
    assert_eq!(inst.resident_bytes() as u64, expect);
    let _ = std::fs::remove_dir_all(&dir);
}
