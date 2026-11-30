//! The contour face — dark blue-black, flat and dense, the neon kept for
//! meaning: teal the output spectrum, violet dynamics, pink resonance
//! control, amber whatever is chosen. Top to bottom: the header, the
//! spectrum, the band bar (select, add, delete, scale), then the
//! selected band's controls beside resonance control and the output.

use stave::face::photo::hex;
use stave::face::{pages, CapStyle, Coat, Finish, Hardware, Palette};
use stave::prelude::*;

use crate::params::{ContourParams, SLOPE, STEREO, TYPE};
use crate::view::bar::Bar;
use crate::view::flat::{section, BandHead, Button, Choice, Head, Value, AMBER, INK, PINK, TEAL, VIOLET};
use crate::view::spectrum::Spectrum;
use crate::view::{BAND_KEY, COLORS};

const WIDTH: f64 = 1_140.0;
const SPECTRUM_H: f64 = 330.0;
const CELL: f64 = 104.0;
const GAP: f64 = 8.0;
const BAND_W: f64 = 6.0 * 62.0 + 136.0 + 150.0 + 2.0 * GAP;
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

fn band_page(p: &ContourParams, k: usize) -> FaceNode {
    let b = &p.bands[k];
    let c = COLORS[k];
    let top = row(vec![
        BandHead::node(b.used.bind(), BAND_TITLES[k], c, 240.0),
        spacer(),
        Button::action(b.used.bind(), "ADD BAND", "DELETE", 76.0),
        Button::node(b.on.bind(), "OFF", "ON", AMBER, 56.0),
        Button::node(b.solo.bind(), "SOLO", "SOLO", c, 64.0),
    ])
    .gap(GAP)
    .align(Align::Center);
    let shape = row(vec![
        Choice::node(b.kind.bind(), Some("TYPE"), TYPE, 6.0 * 62.0),
        Choice::node(b.slope.bind(), Some("SLOPE · CUTS"), SLOPE, 136.0),
        Choice::node(b.stereo.bind(), Some("STEREO"), STEREO, 150.0),
    ])
    .gap(GAP);
    let dynamics = row(vec![
        Value::node(b.threshold.bind(), "THRESHOLD", VIOLET, CELL),
        Value::node(b.attack.bind(), "ATTACK", VIOLET, CELL),
        Value::node(b.release.bind(), "RELEASE", VIOLET, CELL),
    ])
    .gap(GAP);
    column(vec![
        top,
        shape,
        Head::node("DYNAMICS", "BELLS AND SHELVES · SET THE RANGE UNDER THE DISPLAY · 0 = STATIC", VIOLET, BAND_W),
        dynamics,
    ])
    .gap(GAP)
    .align(Align::Start)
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

    let band = section(pages(BAND_KEY, (0..crate::params::BANDS).map(|k| band_page(p, k)).collect()));
    let resonance = section(
        column(vec![
            row(vec![
                Head::node("RESONANCE", "FINDS AND TAMES PEAKS", PINK, 200.0),
                spacer(),
                Button::node(p.delta.bind(), "Δ LISTEN", "Δ LISTEN", PINK, 76.0),
                Button::node(p.resonance.bind(), "OFF", "ON", PINK, 56.0),
            ])
            .gap(GAP)
            .align(Align::Center),
            row(vec![
                Value::node(p.depth.bind(), "DEPTH", PINK, CELL),
                Value::node(p.sharpness.bind(), "SHARPNESS", PINK, CELL),
                Value::node(p.selectivity.bind(), "SELECTIVITY", PINK, CELL),
            ])
            .gap(GAP),
            row(vec![
                Value::node(p.res_attack.bind(), "ATTACK", PINK, CELL),
                Value::node(p.res_release.bind(), "RELEASE", PINK, CELL),
                Value::node(p.res_mix.bind(), "MIX", PINK, CELL),
            ])
            .gap(GAP),
            row(vec![Head::node("OUTPUT", "", INK, 2.0 * CELL + GAP), Value::node(p.output.bind(), "GAIN", AMBER, CELL)])
                .gap(GAP)
                .align(Align::End),
        ])
        .gap(GAP)
        .align(Align::Stretch),
    );
    let lower = row(vec![band, resonance]).gap(GAP).align(Align::Stretch);
    let body = column(vec![header, spectrum, bar, lower]).gap(theme.space(2)).align(Align::Stretch);
    Face::new(theme, Panel::default().around(body))
}
