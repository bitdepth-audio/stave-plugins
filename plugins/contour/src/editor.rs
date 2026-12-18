//! The contour face — dark blue-black, flat and dense, the neon kept for
//! meaning: teal the output spectrum, violet dynamics, pink resonance
//! control, amber whatever is chosen. Laid out like a dynamic EQ:
//!
//! ```text
//!   CONTOUR                                         presets  bypass
//!   ┌ spectrum ─────────────────────────────────────────────────────┐
//!   │ nodes, curves, analyzer, resonance                             │
//!   │ BAND n·TYPE  FREQ GAIN Q │ DYNAMICS RANGE THR ATT REL   FOCUS LO HI │
//!   └────────────────────────────────────────────────────────────────┘
//!   band bar: select · add · delete · display scale
//!   ┌ BAND n ON SOLO DEL ┐┌ RESONANCE  ON Δ ─────────────────┐┌ OUTPUT ┐
//!   │ TYPE               ││ DEPTH SHARP SELECT │ ATT REL │ MIX ││  GAIN  │
//!   │ SLOPE   STEREO     │└───────────────────────────────────┘└────────┘
//! ```
//!
//! The selected band's dials sit in the spectrum's own panel because they
//! move its nodes and handles; the band's shape (type, slope, stereo) sits
//! under it, then resonance control, then the output on the right edge.

use stave::face::photo::hex;
use stave::face::{pages, CapStyle, Coat, Finish, Hardware, Palette};
use stave::prelude::*;

use crate::params::{ContourParams, SLOPE, STEREO, TYPE};
use crate::view::bar::Bar;
use crate::view::flat::{section, sized_section, BandHead, Button, Choice, Dial, Head, Rule, AMBER, DIAL_H, DIAL_W, INK, PINK, TEAL};
use crate::view::spectrum::Spectrum;
use crate::view::{BAND_KEY, COLORS};

const WIDTH: f64 = 1_140.0;
const SPECTRUM_H: f64 = 362.0;
const GAP: f64 = 8.0;
/// The band section's content width: TYPE's six segments.
const BAND_W: f64 = 6.0 * 64.0;
const BAND_TITLES: [&str; 8] = ["BAND 1", "BAND 2", "BAND 3", "BAND 4", "BAND 5", "BAND 6", "BAND 7", "BAND 8"];

/// Blue-black, flat, amber light.
fn theme() -> Theme {
    let base = Theme::graphite();
    Theme {
        name: "contour",
        finish: Finish { coat: Coat::Powder, surface: hex(0x0B0F17), plate: hex(0x0E131D), desk: hex(0x05070B), radius: 6.0 },
        palette: Palette {
            ink: INK,
            ink_soft: Color::rgba(INK.r, INK.g, INK.b, 0.5),
            accent: AMBER,
            screen: Color::rgba(0.027, 0.039, 0.067, 1.0),
            phosphor: TEAL,
        },
        hardware: Hardware { caps: CapStyle::Soft, cap: hex(0x151B28), pointer: AMBER, lamp: [1.9, 1.2, 0.35] },
        ..base
    }
}

/// The selected band's shape: its head and switches, TYPE, then SLOPE and STEREO.
fn band_page(p: &ContourParams, k: usize) -> FaceNode {
    let b = &p.bands[k];
    let c = COLORS[k];
    let top = row(vec![
        BandHead::node(b.used.bind(), BAND_TITLES[k], c, 176.0),
        spacer(),
        Button::node(b.on.bind(), "OFF", "ON", AMBER, 48.0),
        Button::node(b.solo.bind(), "SOLO", "SOLO", c, 52.0),
        Button::action(b.used.bind(), "ADD", "DELETE", 64.0),
    ])
    .gap(GAP)
    .align(Align::Center)
    .width(Dim::Px(BAND_W));
    let shape = row(vec![
        Choice::node(b.slope.bind(), Some("SLOPE · CUTS"), SLOPE, 4.0 * 46.0),
        Choice::node(b.stereo.bind(), Some("STEREO"), STEREO, BAND_W - 4.0 * 46.0 - GAP),
    ])
    .gap(GAP);
    column(vec![top, Choice::node(b.kind.bind(), Some("TYPE"), TYPE, BAND_W), shape]).gap(GAP).align(Align::Start)
}

pub fn face(p: &ContourParams) -> Face {
    let theme = theme();
    let header = row(vec![
        Title::new("CONTOUR").tagline("dynamic EQ · resonance control").node(),
        spacer(),
        Presets { width: 184.0 }.node(),
        Footswitch::bypass(p.bypass.bind()).compact().node(),
    ])
    .gap(theme.space(3))
    .align(Align::Start);
    let spectrum = Spectrum::node(p, WIDTH, SPECTRUM_H);
    let bar = Bar::node(core::array::from_fn(|k| p.bands[k].used.bind()), WIDTH);

    let band = sized_section(
        pages(BAND_KEY, (0..crate::params::BANDS).map(|k| band_page(p, k)).collect()),
        Dim::Px(BAND_W + 24.0),
    );
    let resonance = section(
        column(vec![
            row(vec![
                Head::node("RESONANCE", "FINDS AND TAMES PEAKS", PINK, 230.0),
                spacer(),
                Button::node(p.delta.bind(), "Δ LISTEN", "Δ LISTEN", PINK, 76.0),
                Button::node(p.resonance.bind(), "OFF", "ON", PINK, 48.0),
            ])
            .gap(GAP)
            .align(Align::Center),
            row(vec![
                Dial::node(p.depth.bind(), "DEPTH", PINK),
                Dial::node(p.sharpness.bind(), "SHARPNESS", PINK),
                Dial::node(p.selectivity.bind(), "SELECTIVITY", PINK),
                Rule::node(DIAL_H),
                Dial::node(p.res_attack.bind(), "ATTACK", PINK),
                Dial::node(p.res_release.bind(), "RELEASE", PINK),
                Rule::node(DIAL_H),
                Dial::node(p.res_mix.bind(), "MIX", PINK),
            ])
            .gap(4.0)
            .justify(Justify::Center),
        ])
        .gap(GAP)
        .align(Align::Stretch),
    );
    let output = sized_section(
        column(vec![Head::node("OUTPUT", "", INK, DIAL_W + 20.0), Dial::node(p.output.bind(), "GAIN", AMBER)])
            .gap(GAP)
            .align(Align::Center),
        Dim::Px(DIAL_W + 44.0),
    );
    let lower = row(vec![band, resonance, output]).gap(GAP).align(Align::Stretch);
    let body = column(vec![header, spectrum, bar, lower]).gap(theme.space(2)).align(Align::Stretch);
    Face::new(theme, Panel::default().around(body))
}
