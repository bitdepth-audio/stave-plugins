//! The Splinter face: flat and dense, a drum rack on a dark ground with
//! neon print. Twelve strips (one per articulation, in key order: each
//! with its hit lamp, level, pitch, decay and pan), the kit bus, and the
//! sample status. A load error replaces nothing silently: it is printed
//! across the top of the face.
//!
//! ```text
//! header   SPLINTER · tone room size vary output · SAMPLES lamp · bypass
//! [error]  LOAD ERROR: <what is missing>          (only on failure)
//! strips   four rows of three, in key order: lamp · level pitch decay pan
//! ```

use stave::face::photo::hex;
use stave::face::{CapStyle, Coat, Finish, Hardware, Palette};
use stave::prelude::*;

use crate::kit::{ARTICULATIONS, COUNT};
use crate::library;
use crate::params::SplinterParams;
use crate::plugin::SplinterTaps;

/// Strips per row.
const ROW: usize = 3;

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

    let strips: Vec<FaceNode> = (0..COUNT / ROW)
        .map(|r| {
            row((r * ROW..(r + 1) * ROW).map(|k| strip(p, k, gap)).collect())
                .gap(theme.space(1))
                .align(Align::Stretch)
        })
        .collect();

    let mut body = vec![header];
    if let Some(error) = library::error() {
        body.push(Plate::titled("LOAD ERROR").around(Caption::new(error).node()));
    }
    body.push(column(strips).gap(theme.space(1)).align(Align::Stretch));
    let body = column(body).gap(theme.space(2)).align(Align::Stretch);
    // A flat faceplate: no screws, a thin desk margin (the Ableton look).
    let panel = Panel { margin: 8.0, pad: 16.0, screws: false, ..Panel::pedal() };
    Face::new(theme, panel.around(body))
}
