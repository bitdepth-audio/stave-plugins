//! The face's parts. Two editor-local page sets tie them together: the
//! selected band ([`BAND_KEY`], page = slot) and the display's gain
//! scale ([`SCALE_KEY`]).

pub mod bar;
pub mod flat;
pub mod spectrum;

use stave::prelude::Color;

/// The page set of the selected band: page `k` is slot `k`.
pub const BAND_KEY: u32 = 1;
/// The page set of the display's gain scale.
pub const SCALE_KEY: u32 = 2;
/// The scale (± dB) each SCALE page shows; page 0, the opening one, is ±12.
pub const SCALES: [f64; 4] = [12.0, 6.0, 24.0, 30.0];

/// Each slot's colour.
pub const COLORS: [Color; crate::params::BANDS] = [
    Color::rgba(0.216, 0.890, 0.812, 1.0),
    Color::rgba(1.0, 0.710, 0.278, 1.0),
    Color::rgba(0.616, 0.510, 1.0, 1.0),
    Color::rgba(0.373, 0.702, 1.0, 1.0),
    Color::rgba(1.0, 0.541, 0.361, 1.0),
    Color::rgba(0.482, 0.890, 0.416, 1.0),
    Color::rgba(0.961, 0.902, 0.388, 1.0),
    Color::rgba(0.788, 0.545, 1.0, 1.0),
];
