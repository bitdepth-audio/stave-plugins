//! A synthetic library whose every frame is checkable (the streaming
//! tests and examples/synth_library.rs): 24-bit stereo, each channel's
//! low byte a hash of (file, frame, channel) under a seeded tone.

use crate::seed::stream;

/// The library's sample rate.
pub const LIBRARY_RATE: u32 = 48_000;

/// A looped file's loop, frames (a quarter second).
pub const LOOP: u64 = 12_000;

/// Frame `frame` of `file`, channel `c`, as a 24-bit integer.
pub fn frame_value(file: u32, frame: u64, c: u32) -> i32 {
    let hz = 110.0 * (1.0 + f64::from(stream(file, 1) % 32));
    let t = frame as f64 / f64::from(LIBRARY_RATE);
    let tone = ((core::f64::consts::TAU * hz * t).sin() * 0.25 * 8_388_607.0) as i32;
    (tone & !0xFF) | mark(file, frame, c)
}

/// The low byte frame `frame` of `file`, channel `c` carries.
pub fn mark(file: u32, frame: u64, c: u32) -> i32 {
    (stream(stream(file, frame as u32) ^ (frame >> 32) as u32, 2 + c) & 0xFF) as i32
}

/// What decoding frame `frame` of `file`, channel `c` yields (f32).
pub fn expected(file: u32, frame: u64, c: u32) -> f32 {
    frame_value(file, frame, c) as f32 / 8_388_608.0
}

/// The SFZ of a `files`-sample library of `frames`-frame samples
/// (`samples/NNNNN.wav`): 88 keys × 4 velocity layers, the rest round
/// robins; even files loop (sustain, a quarter second with a 100 ms
/// crossfade) from their middle.
pub fn sfz(files: u32, frames: u64) -> String {
    let mut s = String::from("// synthetic library (samplecore::synthetic)\n<control> default_path=samples/\n<global> ampeg_release=0.3 bitdepth_rr=norepeat\n");
    for file in 0..files {
        let key = 21 + file % 88;
        let layer = (file / 88) % 4;
        let (lo, hi) = (1 + layer * 32, 32 + layer * 32 - u32::from(layer == 3));
        s += &format!("<region> lokey={key} hikey={key} pitch_keycenter={key} lovel={lo} hivel={}", hi.min(127));
        if file % 2 == 0 {
            s += &format!(" loop_mode=loop_sustain loop_start={} loop_end={} loop_crossfade=0.1", frames / 2, frames / 2 + LOOP);
        }
        s += &format!(" sample={file:05}.wav\n");
    }
    s
}
