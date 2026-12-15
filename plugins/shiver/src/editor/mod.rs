//! The shiver face — dark blue-black, flat, the neon kept for meaning:
//! teal is the left (and the high band), violet the right, amber what is
//! switched on and the low band, pink the dip. Two parts under the title:
//! * `stage.rs` — the main view, for anyone: a plain-words readout, a
//!   big live display of the wave scrolling past, big mode buttons, big
//!   RATE and DEPTH sliders (click anywhere to set) and quick buttons.
//! * `strip.rs` — the smaller strip under it: SHAPE, LEAN, STEREO,
//!   SWING, DIVISION, MIX, OUTPUT; BIAS, THUMP, CROSSOVER, SPIRAL,
//!   OPTICAL, BYPASS. A cell the mode does not use is dimmed.

use stave::face::photo::hex;
use stave::face::{CapStyle, Coat, Finish, Hardware, Palette};
use stave::prelude::*;

use crate::params::ShiverParams;

mod stage;
mod strip;

pub use stage::say;

pub(crate) const TEAL: Color = Color::rgba(0.216, 0.890, 0.812, 1.0);
pub(crate) const VIOLET: Color = Color::rgba(0.616, 0.510, 1.0, 1.0);
pub(crate) const AMBER: Color = Color::rgba(1.0, 0.710, 0.278, 1.0);
pub(crate) const PINK: Color = Color::rgba(1.0, 0.310, 0.604, 1.0);
pub(crate) const INK: Color = Color::rgba(0.875, 0.898, 0.941, 1.0);
pub(crate) const DIM: Color = Color::rgba(0.478, 0.518, 0.627, 1.0);
/// A raised field, a line, a sunk well.
pub(crate) const RAISE: Color = Color::rgba(0.086, 0.114, 0.169, 1.0);
pub(crate) const LINE: Color = Color::rgba(0.137, 0.173, 0.243, 1.0);
pub(crate) const WELL: Color = Color::rgba(0.027, 0.039, 0.063, 1.0);

pub(crate) fn alpha(c: Color, a: f64) -> Color {
    Color::rgba(c.r, c.g, c.b, a)
}

/// `b`'s value in its own units.
pub(crate) fn plain(f: &Frame<'_>, b: Bind) -> f64 {
    f.controller.param(b.id).map_or(0.0, |p| p.value())
}

pub(crate) fn sans(weight: u16) -> Font {
    Font::new(Family::Sans, weight)
}

pub(crate) fn mono(weight: u16) -> Font {
    Font::new(Family::Mono, weight)
}

/// A pad axis (origin, span) on which every point of the face reads `n`
/// exactly: the span is so large a point's position vanishes in it.
pub(crate) fn fixed(n: f64) -> (f64, f64) {
    let span = 2f64.powi(1000);
    if n <= 0.0 {
        (1e9, 1.0)
    } else if n >= 1.0 {
        (-1e9, 1.0)
    } else {
        (-n * span, span)
    }
}

/// A pad area whose y reads `ny` everywhere, and whose x reads `nx`
/// everywhere (`None`: x maps across `real`).
pub(crate) fn pad_area(nx: Option<f64>, ny: f64, real: Rect) -> Rect {
    let (x, w) = nx.map_or((real.x, real.w), fixed);
    // y reads 1 − (p − origin) / span.
    let (y, h) = fixed(1.0 - ny);
    Rect { x, y, w, h }
}

/// Blue-black powder coat, pale print, amber light.
fn theme() -> Theme {
    let base = Theme::graphite();
    Theme {
        name: "shiver",
        finish: Finish { coat: Coat::Powder, surface: hex(0x070A11), plate: hex(0x05070C), desk: hex(0x040508), radius: 10.0 },
        palette: Palette {
            ink: INK,
            ink_soft: alpha(INK, 0.5),
            accent: AMBER,
            screen: Color::rgba(0.02, 0.027, 0.047, 1.0),
            phosphor: TEAL,
        },
        hardware: Hardware { caps: CapStyle::Soft, cap: hex(0x161D2B), pointer: AMBER, lamp: [1.9, 1.2, 0.35] },
        ..base
    }
}

pub fn face(p: &ShiverParams) -> Face {
    let theme = theme();
    let header = row(vec![
        Title::new("SHIVER").tagline("tremolo: clean, tube, harmonic, and stranger").node(),
        spacer(),
        Presets { width: 184.0 }.node(),
    ])
    .gap(theme.space(3))
    .align(Align::Start);
    let body = column(vec![header, stage::node(p), strip::node(p)]).gap(theme.space(2)).align(Align::Stretch);
    Face::new(theme, Panel::default().around(body))
}
