//! The meridian face — dark blue-black, flat, the neon kept for
//! meaning: teal is the left, violet the right, amber what is switched
//! on, pink a phase risk. Two parts under the title:
//! * `stage.rs` — the main view, for anyone: a plain-words readout, two
//!   speakers with the sound as a glowing bar between them (drag its
//!   middle to move it, pull its white ends to stretch it), and big
//!   buttons (Left / Middle / Right, Tiny / Normal / Huge, Start over).
//! * `studio.rs` — the smaller studio strip under it: law, mode, time
//!   pan, mono below, swap and polarity, output, mono check, bypass, the
//!   gain matrix, a vectorscope and the correlation.

use stave::face::photo::hex;
use stave::face::{CapStyle, Coat, Finish, Hardware, Palette};
use stave::prelude::*;

use crate::params::MeridianParams;

mod stage;
mod studio;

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

/// Blue-black powder coat, pale print, amber light.
fn theme() -> Theme {
    let base = Theme::graphite();
    Theme {
        name: "meridian",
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

pub fn face(p: &MeridianParams) -> Face {
    let theme = theme();
    let header = row(vec![
        Title::new("MERIDIAN").tagline("where is the sound, and how big is it?").node(),
        spacer(),
        Presets { width: 184.0 }.node(),
    ])
    .gap(theme.space(3))
    .align(Align::Start);
    let body = column(vec![header, stage::node(p), studio::node(p)]).gap(theme.space(2)).align(Align::Stretch);
    Face::new(theme, Panel::default().around(body))
}
