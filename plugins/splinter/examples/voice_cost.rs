//! CPU per sounding voice: the drum pool ticked with 0, 1, 8 and 32 hits
//! ringing (the bell, whose takes are the longest), as ns per sample.
//!
//! ```sh
//! cargo run --release -p stave-splinter-vst3 --example voice_cost
//! ```

use std::time::Instant;

use stave_splinter_vst3::engine::{stream, Drums, Hit};
use stave_splinter_vst3::kit::{self, ARTICULATIONS};
use stave_splinter_vst3::{library, VOICES};

const RATE: f32 = 48_000.0;
const FRAMES: usize = 48_000; // one second: every hit still sounds

fn ns_per_sample(voices: usize) -> f64 {
    let set = library::shared().expect("the bundled samples load");
    let bell = ARTICULATIONS.iter().position(|a| a.id == "bell").expect("a bell");
    let mut best = f64::MAX;
    for round in 0..7u32 {
        let mut d = Drums::<VOICES>::new(set.clone(), &kit::choke_groups());
        d.prepare(RATE);
        for i in 0..voices as u32 {
            let seed = stream(round * 1_000 + i, 1);
            d.trigger(Hit { piece: 9, articulation: bell as u16, velocity: 0.9, position: 0.0, seed });
        }
        assert_eq!(d.active_voices(), voices);
        let start = Instant::now();
        let mut sink = 0.0f32;
        for _ in 0..FRAMES {
            let (l, r) = d.tick();
            sink += l + r;
        }
        let ns = start.elapsed().as_nanos() as f64 / FRAMES as f64;
        assert!(sink.is_finite());
        assert_eq!(d.active_voices(), voices, "every hit sounded for the whole run");
        best = best.min(ns);
    }
    best
}

fn main() {
    let idle = ns_per_sample(0);
    println!("idle pool ({VOICES} slots): {idle:.1} ns/sample");
    for n in [1usize, 8, 32] {
        let t = ns_per_sample(n);
        println!("{n:2} voices: {t:7.1} ns/sample  →  {:.1} ns per voice per sample", (t - idle) / n as f64);
    }
}
