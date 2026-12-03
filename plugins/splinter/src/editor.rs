//! The Splinter face: flat and dense, a drum rack on a dark ground with
//! neon print. A strip per articulation (its hit lamp, level, pitch,
//! decay and pan), the kit bus, and the sample status. A load error
//! replaces nothing silently: it is printed across the top of the face.
//! The strips sit on three editor-local pages, one per family of bodies
//! (the host never sees the page; every strip's params are always live):
//!
//! ```text
//! header   SPLINTER · tone room size vary output · SAMPLES lamp · bypass
//! [error]  LOAD ERROR: <what is missing>          (only on failure)
//! pager    SNARES · TOMS · KICK + METAL
//! strips   rows of three, grouped by body within the page:
//!          lamp · level pitch decay pan
//! ```

use stave::face::photo::hex;
use stave::face::{CapStyle, Coat, Finish, Hardware, Palette};
use stave::prelude::*;

use crate::kit::ARTICULATIONS;
use crate::library;
use crate::params::SplinterParams;
use crate::plugin::SplinterTaps;

/// Strips per row.
const ROW: usize = 3;

/// A strip's width, points: fixed, so a short last row keeps it.
const STRIP_W: f64 = 326.0;

/// The strip pages' visibility key.
const PAGES: u32 = 1;

/// The pages: a name and its articulations (kit indices, key order).
/// Every articulation is on exactly one page (tests/editor.rs).
pub const STRIP_PAGES: [(&str, &[usize]); 3] = [
    // The snares: rimshot, cross-stick, rim tip, rim shank, shell,
    // buzz, stick shot.
    ("SNARES", &[0, 1, 2, 3, 4, 19, 20]),
    // Every tom: rims, shells, the low tom's cross-stick and rimshot.
    ("TOMS", &[5, 6, 13, 14, 15, 16, 21, 22]),
    // The kick's hoop, holder and shell; the hat stand and hats; the
    // crash, the bell and the sticks.
    ("KICK + METAL", &[7, 8, 12, 9, 17, 18, 11, 10]),
];

/// Splinter's finish: a flat, near-black powder coat, recessed plates a
/// shade darker, cyan print and pointers.
fn theme() -> Theme {
    let base = Theme::graphite();
    let neon = Color::rgba(0.24, 0.96, 1.0, 1.0);
    Theme {
        name: "splinter",
        finish: Finish {
            coat: Coat::Powder,
            surface: hex(0x15171B),
            plate: hex(0x0D0E11),
            desk: hex(0x0A0B0D),
            radius: 6.0,
        },
        palette: Palette {
            ink: Color::rgba(0.86, 0.9, 0.93, 1.0),
            ink_soft: Color::rgba(0.86, 0.9, 0.93, 0.5),
            accent: neon,
            screen: Color::rgba(0.02, 0.03, 0.04, 1.0),
            phosphor: neon,
        },
        hardware: Hardware {
            caps: CapStyle::Soft,
            cap: hex(0x23272D),
            pointer: neon,
            lamp: [0.35, 1.5, 1.7],
        },
        ..base
    }
}

fn strip(p: &SplinterParams, k: usize, gap: f64) -> FaceNode {
    let s = &p.strips[k];
    Plate::titled(ARTICULATIONS[k].name).around(
        row(vec![
            Lamp::tap(SplinterTaps::ARTS[k], 0.002).node(),
            Knob::new(s.level.bind()).small().label("LEVEL").node(),
            Knob::new(s.pitch.bind()).small().centered().label("PITCH").node(),
            Knob::new(s.decay.bind()).small().label("DECAY").node(),
            Knob::new(s.pan.bind()).small().centered().label("PAN").node(),
        ])
        .gap(gap)
        .align(Align::Center),
    )
}

pub fn face(p: &SplinterParams) -> Face {
    let theme = theme();
    let gap = theme.space(0);

    let header = row(vec![
        Title::new("SPLINTER").tagline("off the head").node(),
        spacer(),
        Knob::new(p.tone.bind()).small().centered().label("TONE").node(),
        Knob::new(p.room.bind()).small().label("ROOM").node(),
        Knob::new(p.size.bind()).small().label("SIZE").node(),
        Knob::new(p.variation.bind()).small().label("VARY").node(),
        Knob::new(p.output.bind()).small().centered().label("OUTPUT").node(),
        Lamp::tap(SplinterTaps::SAMPLES, 0.5).label("SAMPLES").node(),
        Footswitch::bypass(p.bypass.bind()).compact().node(),
    ])
    .gap(theme.space(1))
    .align(Align::Center);

    // Rows of three fixed-width strips: a short last row keeps the
    // strips' width.
    let page = |ks: &[usize]| -> FaceNode {
        column(
            ks.chunks(ROW)
                .map(|r| {
                    row(r.iter().map(|&k| strip(p, k, gap).width(Dim::Px(STRIP_W))).collect())
                        .gap(theme.space(1))
                        .justify(Justify::Start)
                        .align(Align::Stretch)
                })
                .collect(),
        )
        .gap(theme.space(1))
        .align(Align::Stretch)
    };
    let labels: Vec<&'static str> = STRIP_PAGES.iter().map(|(name, _)| *name).collect();
    let strips = column(vec![
        row(vec![Pager::new(PAGES, &labels).node().id("pages"), spacer()]),
        pages(PAGES, STRIP_PAGES.iter().map(|(_, ks)| page(ks)).collect()),
    ])
    .gap(theme.space(1))
    .align(Align::Stretch);

    let mut body = vec![header];
    if let Some(error) = library::error() {
        body.push(Plate::titled("LOAD ERROR").around(Caption::new(error).node()));
    }
    body.push(strips);
    let body = column(body).gap(theme.space(2)).align(Align::Stretch);
    // A flat faceplate: no screws, a thin desk margin (the Ableton look).
    let panel = Panel { margin: 8.0, pad: 16.0, screws: false, ..Panel::pedal() };
    Face::new(theme, panel.around(body))
}
