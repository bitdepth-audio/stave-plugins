//! The lucid face — blue-black ground, flat, the neon kept for meaning:
//! teal is a band being brought up, amber a band being calmed, pink
//! the difference you hear in DELTA. Top to bottom:
//! * the header: the name, the presets, bypass;
//! * `display.rs` — the big view: what Lucid is doing in plain words,
//!   the curve over the live spectrum, the focus handles;
//! * the five big dials: RECOVER, TAME, BIAS, BRIGHTEN, BOOST;
//! * a smaller row: SPEED, MIX, OUTPUT, DELTA, LEVEL MATCH (the LOW and
//!   HIGH limits are in the display, beside their handles).

use stave::face::photo::hex;
use stave::face::{CapStyle, Coat, Finish, Hardware, Palette};
use stave::prelude::*;

use crate::params::LucidParams;

mod controls;
mod display;
pub mod words;

use self::controls::{section, Button, Dial, Value};

pub(crate) const GROUND: Color = rgb(0x07, 0x0A, 0x11);
pub(crate) const PANEL: Color = rgb(0x0C, 0x11, 0x1B);
pub(crate) const RAISE: Color = rgb(0x15, 0x1B, 0x28);
pub(crate) const WELL: Color = rgb(0x06, 0x09, 0x0F);
pub(crate) const SCREEN: Color = rgb(0x05, 0x07, 0x0D);
pub(crate) const LINE: Color = rgb(0x1E, 0x26, 0x37);
pub(crate) const LINE_HI: Color = rgb(0x3A, 0x47, 0x63);
pub(crate) const INK: Color = rgb(0xDC, 0xE2, 0xEE);
pub(crate) const DIM: Color = rgb(0x6E, 0x78, 0x92);
pub(crate) const TEAL: Color = rgb(0x37, 0xE3, 0xCF);
pub(crate) const AMBER: Color = rgb(0xFF, 0xB0, 0x40);
pub(crate) const PINK: Color = rgb(0xFF, 0x4F, 0x9A);
pub(crate) const VIOLET: Color = rgb(0x9D, 0x82, 0xFF);

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::rgba(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 1.0)
}

pub(crate) fn alpha(c: Color, a: f64) -> Color {
    Color::rgba(c.r, c.g, c.b, a)
}

pub(crate) fn fill_rect(s: &mut Scene, r: Rect, c: Color) {
    s.solid(Path::rect(pt(r.x, r.y), r.w, r.h), c);
}

pub(crate) fn frame_rect(s: &mut Scene, r: Rect, c: Color) {
    s.stroke(Path::rect(pt(r.x + 0.5, r.y + 0.5), r.w - 1.0, r.h - 1.0), Stroke::new(c, 1.0));
}

/// `b`'s value in its own units.
pub(crate) fn plain(f: &Frame<'_>, b: Bind) -> f64 {
    f.controller.param(b.id).map_or(0.0, |p| p.value())
}

const WIDTH: f64 = 1_040.0;
const DISPLAY_H: f64 = 420.0;
const SMALL_W: f64 = 130.0;

/// Blue-black, flat, amber light.
fn theme() -> Theme {
    let base = Theme::graphite();
    Theme {
        name: "lucid",
        finish: Finish { coat: Coat::Powder, surface: hex(0x090C14), plate: hex(0x0C111B), desk: hex(0x040508), radius: 6.0 },
        palette: Palette { ink: INK, ink_soft: alpha(INK, 0.5), accent: AMBER, screen: SCREEN, phosphor: TEAL },
        hardware: Hardware { caps: CapStyle::Soft, cap: hex(0x151B28), pointer: AMBER, lamp: [1.9, 1.2, 0.35] },
        ..base
    }
}

pub fn face(p: &LucidParams) -> Face {
    let theme = theme();
    let header = row(vec![
        Title::new("LUCID").tagline("brings up what is hidden · calms what is too much").node(),
        spacer(),
        Presets { width: 200.0 }.node(),
        Footswitch::bypass(p.bypass.bind()).compact().node(),
    ])
    .gap(theme.space(3))
    .align(Align::Start);
    let dials = section(
        row(vec![
            Dial::node(p.recover.bind(), "RECOVER", "lift what is hidden", TEAL),
            Dial::node(p.tame.bind(), "TAME", "calm what is too loud", AMBER),
            Dial::node(p.bias.bind(), "BIAS", "more lift ◂ ▸ more calm", VIOLET),
            Dial::node(p.brighten.bind(), "BRIGHTEN", "darker ◂ ▸ brighter", VIOLET),
            Dial::node(p.boost.bind(), "BOOST", "louder or quieter", INK),
        ])
        .gap(theme.space(2))
        .align(Align::Center),
    );
    let small = section(
        row(vec![
            Value::node(p.speed.bind(), "SPEED · TIME TO FOLLOW", TEAL, 2.0 * SMALL_W),
            Value::node(p.mix.bind(), "MIX", TEAL, SMALL_W),
            Value::node(p.output.bind(), "OUTPUT", AMBER, SMALL_W),
            Button::node(p.delta.bind(), "DIFFERENCE", "DELTA", "DELTA", PINK, SMALL_W),
            Button::node(p.level_match.bind(), "FAIR A/B", "LEVEL MATCH", "LEVEL MATCH", TEAL, 1.2 * SMALL_W),
        ])
        .gap(theme.space(2))
        .align(Align::End),
    );
    let body = column(vec![header, display::node(p, WIDTH, DISPLAY_H), dials, small]).gap(theme.space(2)).align(Align::Stretch);
    Face::new(theme, Panel::default().around(body))
}
