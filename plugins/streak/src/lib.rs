//! Stave Streak — pixel sorting for sound. An image sorter masks runs
//! of pixels whose brightness lies in a threshold band and sorts each
//! run, leaving the rest of the picture intact: hard-edged gradients
//! melting out of a clean image. Streak does it in time, on grains: it
//! cuts a window of audio into overlapping Hann-windowed grains,
//! measures each one (LOUD, BRIGHT, PITCH, NOISE), masks the runs of
//! grains whose MASK key lies in [LOW, HIGH], and plays each run back
//! re-laid by its SORT key — swells, sweeps from dark to bright, drum
//! hits rearranged into gradients — with the audio between the streaks
//! untouched, bit for bit. It works in the time domain on purpose:
//! Smear showed spectral resynthesis is the unmusical way to do this.
//! **Start here**: this file is the plugin's root; everything below is
//! one click away.
//!
//! ```text
//! lib.rs      ← you are here: the crate's map and its export
//! params.rs   every knob, with its forever-stable id
//! presets.rs  factory presets (the demo recipes)
//! editor.rs   the face: neon on black, the window's grains as bars
//! engine/     the ENGINE half:
//!   mod.rs        the spine: `impl Plugin for Streak`, the time model
//!   capture.rs    Capture — the input ring, cut into windows of grains
//!   keys.rs       Analyzer — each grain's four keys
//!   arrange.rs    Arrangement — mask, spans, the sort
//!   playback.rs   Playback — overlap-add in sorted order, FREEZE, fades
//!   telemetry.rs  StreakTaps — the playhead and the grain picture
//! tests/      the shared checks + THE PROPERTIES (properties.rs)
//! ```

mod editor;
mod engine;
mod params;
mod presets;

pub use engine::{Joins, Streak, StreakTaps, BARS, IN_SPAN};
pub use params::StreakParams;

// The class ids are FOREVER (saved sessions key on them).
stave::export!(Streak, vst3_class_ids: {
    component: [0x0259BC7F, 0xB51ED5C2, 0xAF6F1392, 0x9F7B9D8E],
    controller: [0x83074502, 0xE1FAECB4, 0xB8AEADC5, 0x422B2206],
});
