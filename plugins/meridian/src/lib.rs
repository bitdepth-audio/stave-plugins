//! Stave Meridian — a panner and stereo-image tool. Where is the sound,
//! and how big is it? Drag it between two speakers and pull its ends to
//! set its width; under that, the studio's tools: pan laws, STEREO PAN
//! (each input channel a point source) or BALANCE, time panning, mono
//! below a frequency, swap and polarity, a mono check, a vectorscope and
//! the correlation. At the defaults the input passes bit-exact.
//! **Start here**: this file is the plugin's root.
//!
//! ```text
//! lib.rs      ← you are here: the crate's map and its export
//! params.rs   every control, with its forever-stable id
//! presets.rs  factory presets (INIT first: the face's "Start over")
//! editor/     the face:
//!   mod.rs        theme, colours, the layout
//!   stage.rs      the main view: readout, speakers, the bar, big buttons
//!   studio.rs     the studio strip: pro controls, vectorscope, correlation
//! engine/     the ENGINE half:
//!   mod.rs        the spine: `impl Plugin for Meridian`
//!   image.rs      Settings → the image's coefficients (and the gain matrix)
//!   side_filter.rs SideFilter — MONO BELOW's high-pass on the side
//!   meters.rs     MeridianTaps, Meters — levels, correlation, the capture
//! tests/      the shared checks + THE PROPERTIES (properties.rs)
//! ```

mod editor;
mod engine;
mod params;
mod presets;

pub use engine::image::{pan_gains, Settings};
pub use engine::{Meridian, MeridianTaps, SCOPE_RATE};
pub use params::{Law, Mode, MeridianParams, LAWS, MODES};

// The class ids are FOREVER (saved sessions key on them); they are
// pinned in conformance/tests/identity.rs.
stave::export!(Meridian, vst3_class_ids: {
    component: [0x2F85AEE6, 0x42128F7E, 0xF22003E7, 0x92EA5B33],
    controller: [0x7047BB4E, 0x0FB47F38, 0xC69AF8F3, 0x9A1E8BDB],
});
