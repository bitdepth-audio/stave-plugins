//! The fracture face — an aubergine powder coat, magenta print and a
//! cyan screen: one instrument in signal order, VOWEL and STUTTER (the
//! two knobs the instrument is) huge.
//!
//! ```text
//! header   FRACTURE · presets · bypass
//! VOWEL    the mouth (formant screen) · VOWEL · FOCUS   GLITCH  STUTTER · RATE · EDGE
//! VOICE    ATTACK RELEASE DETUNE SUB    COLOUR  SHIMMER DRIVE SCATTER    OUTPUT
//! ```
//!
//! * `mouth.rs` — the screen: the vowel filter's response, the five
//!   vowels under it and where VOWEL sits between them; it brightens and
//!   dims with the chopper's gate.
//!
//! Every gap is on the 8-point scale (`theme.space`: 3 = 16, 4 = 24).
//! Controls in a plate sit bottoms-aligned, so every legend in a row
//! reads on one line. Plates share their row's spare width equally, and
//! the body's width is chosen so that share comes out the same in both
//! rows: every plate has the same margin either side of what it holds.

use stave::face::photo::hex;
use stave::face::{CapStyle, Coat, Finish, Hardware, Palette};
use stave::prelude::*;

use crate::engine::FractureTaps;
use crate::params::FractureParams;

mod mouth;

pub(crate) const MAGENTA: Color = Color::rgba(1.0, 0.33, 0.66, 1.0);
pub(crate) const CYAN: Color = Color::rgba(0.36, 0.92, 0.96, 1.0);
pub(crate) const INK: Color = Color::rgba(0.93, 0.90, 0.96, 1.0);

/// The screen's size (points): with its 10-point bezel, as tall as a
/// huge knob with its legend, so the top row's tops and bottoms meet.
const MOUTH_W: f64 = 224.0;
const MOUTH_H: f64 = 108.0;
/// The body's width. Each plate's natural width is what it holds plus
/// 18 on each side; a row's spare width is shared equally among its
/// plates. With the bezel 10, huge knobs 100 wide, medium 66 and the
/// gaps 24, the top row holds MOUTH_W + 224 and 280 (two plates, one 16
/// gap), the bottom row 336, 246 and 66 (three plates, two gaps): equal
/// margins need BODY_W = 3·MOUTH_W + 200 — margins of 32 at a 224
/// screen, on the 8-point scale.
const BODY_W: f64 = 3.0 * MOUTH_W + 200.0;

fn theme() -> Theme {
    let base = Theme::graphite();
    Theme {
        name: "fracture",
        finish: Finish { coat: Coat::Powder, surface: hex(0x1C1622), plate: hex(0x120E17), desk: hex(0x09080B), radius: 12.0 },
        palette: Palette {
            ink: INK,
            ink_soft: Color::rgba(INK.r, INK.g, INK.b, 0.55),
            accent: MAGENTA,
            screen: Color::rgba(0.02, 0.025, 0.04, 1.0),
            phosphor: CYAN,
        },
        hardware: Hardware { caps: CapStyle::Soft, cap: hex(0x2A2232), pointer: MAGENTA, lamp: [1.9, 0.35, 0.95] },
        ..base
    }
}

/// A titled plate around one row of controls, bottoms aligned (one
/// line of legends), filling the plate's height.
fn plate(title: &'static str, controls: Vec<FaceNode>, gap: f64) -> FaceNode {
    Plate::titled(title).around(row(controls).gap(gap).align(Align::End).height(Dim::Fill(1.0)))
}

pub fn face(p: &FractureParams) -> Face {
    let theme = theme();
    let (s3, s4) = (theme.space(3), theme.space(4));

    let header = row(vec![
        Title::new("FRACTURE").tagline("formant choir · glitch synth").node(),
        spacer(),
        Presets { width: 184.0 }.node(),
        Footswitch::bypass(p.bypass.bind()).compact().node(),
    ])
    .gap(s3)
    .align(Align::Center);

    let mouth = Display::new(MOUTH_W, MOUTH_H, mouth::draw).reads(&[p.vowel.bind(), p.focus.bind()])
        .taps(&[FractureTaps::CHOP])
        .node()
        .id("mouth");
    let top = row(vec![
        plate(
            "VOWEL",
            vec![mouth, Knob::new(p.vowel.bind()).huge().node(), Knob::new(p.focus.bind()).node()],
            s4,
        ),
        plate(
            "GLITCH",
            vec![
                Knob::new(p.stutter.bind()).huge().node(),
                Knob::new(p.rate.bind()).node(),
                Knob::new(p.edge.bind()).node(),
            ],
            s4,
        ),
    ])
    .gap(s3)
    .align(Align::Stretch);

    let bottom = row(vec![
        plate(
            "VOICE",
            vec![
                Knob::new(p.attack.bind()).node(),
                Knob::new(p.release.bind()).node(),
                Knob::new(p.detune.bind()).node(),
                Knob::new(p.sub.bind()).node(),
            ],
            s4,
        ),
        plate(
            "COLOUR",
            vec![Knob::new(p.shimmer.bind()).node(), Knob::new(p.drive.bind()).node(), Knob::new(p.scatter.bind()).node()],
            s4,
        ),
        plate("OUTPUT", vec![Knob::new(p.output.bind()).node()], s4),
    ])
    .gap(s3)
    .align(Align::Stretch);

    let body = column(vec![header, top, bottom]).gap(s3).align(Align::Stretch).width(Dim::Px(BODY_W));
    Face::new(theme, Panel::default().around(body))
}
