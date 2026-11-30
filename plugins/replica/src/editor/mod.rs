//! The replica face — a 2U studio rack unit, the lab instrument of the
//! family: blue-black crinkle faceplate with handles, ice-white print,
//! spun-aluminium knobs, and a wide glacier-cyan screen that names what
//! is loaded and how well it learned. Top: the model chooser, the
//! screen, the IR chooser; beneath: the model's drive and switch, the
//! response's switch and mix, the master.
//!
//! * `chooser.rs` — the file choosers (dropdowns of the captures folder)
//! * `screen.rs`  — the screen

mod chooser;
mod screen;

use stave::face::photo::hex;
use stave::face::{CapStyle, Coat, Coverings, Finish, Hardware, Palette, Typography};
use stave::prelude::*;

use self::chooser::Chooser;
use self::screen::Screen;
use crate::library::catalog::Kind;
use crate::params::ReplicaParameters;

/// Ice-white print.
const ICE: Color = Color::rgba(0.86, 0.93, 0.96, 1.0);
/// The screen's light.
const GLACIER: Color = Color::rgba(0.42, 0.93, 1.0, 1.0);
/// A load that failed, a meter past full scale.
pub(crate) const WARN: Color = Color::rgba(1.0, 0.45, 0.32, 1.0);

fn theme() -> Theme {
    let base = Theme::graphite();
    Theme {
        name: "replica",
        finish: Finish {
            coat: Coat::Crinkle,
            surface: hex(0x1B2129),
            plate: hex(0x141920),
            desk: hex(0x0C0E11),
            radius: 6.0,
        },
        palette: Palette {
            ink: ICE,
            ink_soft: Color::rgba(0.86, 0.93, 0.96, 0.5),
            accent: GLACIER,
            screen: Color::rgba(0.012, 0.030, 0.040, 1.0),
            phosphor: GLACIER,
        },
        hardware: Hardware {
            caps: CapStyle::Aluminium,
            cap: hex(0x15181C),
            pointer: Color::rgba(0.08, 0.09, 0.10, 1.0),
            lamp: [0.25, 1.35, 1.9],
        },
        coverings: Coverings { badge: [0.80, 0.86, 0.90], ..base.coverings },
        typography: Typography {
            legend: Font::new(Family::Sans, 620).tracking(0.16),
            caption: Font::new(Family::Sans, 650).tracking(0.26),
            ..base.typography
        },
        ..base
    }
}

/// A printed section: its name over its controls.
fn section(title: &'static str, nodes: Vec<FaceNode>, gap: f64) -> FaceNode {
    column(vec![Caption::new(title).node(), row(nodes).gap(gap).align(Align::End)])
        .gap(6.0)
        .align(Align::Center)
}

pub fn face(p: &ReplicaParameters) -> Face {
    let theme = theme();
    let gap = theme.space(3);
    let wide = theme.space(5);
    let shared = &p.shared;

    let brand = column(vec![
        Title::new("REPLICA").tagline("captured hardware").node(),
        row(vec![Lamp::pilot().label("POWER").node(), Presets::default().node()]).gap(gap).align(Align::End),
    ])
    .gap(gap)
    .align(Align::Start);
    let choosers = column(vec![
        Chooser::node(p.model_file.bind(), Kind::Model, "MODEL", shared),
        Chooser::node(p.ir_file.bind(), Kind::Ir, "IMPULSE RESPONSE", shared),
    ])
    .gap(gap)
    .align(Align::Stretch);
    let top = row(vec![brand, spacer(), choosers, Screen::node(shared)]).gap(wide).align(Align::Center);

    let model = section(
        "MODEL",
        vec![
            Knob::new(p.input.bind()).large().centered().numbered().node(),
            Toggle::new(p.model_on.bind()).label("MODEL").node(),
        ],
        gap,
    );
    let ir = section(
        "IMPULSE",
        vec![Toggle::new(p.ir_on.bind()).label("IR").node(), Knob::new(p.ir_mix.bind()).numbered().node()],
        gap,
    );
    let master = section(
        "MASTER",
        vec![Knob::new(p.mix.bind()).numbered().node(), Knob::new(p.output.bind()).centered().numbered().node()],
        gap,
    );
    let bottom = row(vec![model, spacer(), ir, spacer(), master, Footswitch::bypass(p.bypass.bind()).compact().node()])
        .gap(wide)
        .align(Align::End);

    let body = column(vec![top, bottom]).gap(theme.space(4)).align(Align::Stretch);
    Face::new(theme, Panel::rack(3).handles().around(body))
}
