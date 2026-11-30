//! The halo face — the whole window, a pure function of params. A
//! boutique high-headroom clean head: cream tolex with dark piping, an
//! oatmeal weave grille with the name set in dark metal over an oxblood
//! rule, and a brushed champagne faceplate with black dome knobs on
//! numbered dials. The top row is the preamp and the stack
//! (large); the four headroom controls and the master sit beneath.

use stave::face::photo::hex;
use stave::face::{CapStyle, Cloth, Coat, Coverings, Finish, Hardware, Palette, Typography};
use stave::prelude::*;

use crate::params::HaloParameters;

/// Brushed champagne faceplate, near-black print and knobs, oxblood
/// accent, cream tolex, oatmeal grille.
fn theme() -> Theme {
    let ink = Color::rgba(0.11, 0.09, 0.07, 1.0);
    let base = Theme::graphite();
    Theme {
        name: "halo",
        finish: Finish {
            coat: Coat::Anodized,
            surface: hex(0xCDBF9E),
            plate: hex(0xBFB08E),
            desk: hex(0x1F1D1B),
            radius: 12.0,
        },
        palette: Palette {
            ink,
            ink_soft: Color::rgba(0.11, 0.09, 0.07, 0.6),
            accent: Color::rgba(0.55, 0.10, 0.10, 1.0),
            screen: Color::rgba(0.07, 0.06, 0.05, 1.0),
            phosphor: Color::rgba(1.0, 0.70, 0.42, 1.0),
        },
        hardware: Hardware {
            caps: CapStyle::Dome,
            cap: hex(0x111012),
            pointer: Color::rgba(0.96, 0.95, 0.92, 1.0),
            lamp: [1.9, 0.25, 0.12],
        },
        coverings: Coverings {
            tolex: hex(0xD9C9A0),
            piping: hex(0x2A2018),
            grille: hex(0x9A927F),
            badge: [0.16, 0.13, 0.11],
        },
        // Engraved print: lighter, wider-set legends.
        typography: Typography {
            legend: Font::new(Family::Sans, 560).tracking(0.18),
            legend_size: 9.0,
            caption: Font::new(Family::Sans, 600).tracking(0.24),
            caption_size: 7.5,
            ..base.typography
        },
        ..base
    }
}

/// A printed section of the faceplate: its name over its knobs.
fn section(title: &'static str, knobs: Vec<FaceNode>, gap: f64) -> FaceNode {
    column(vec![
        Caption::new(title).node(),
        row(knobs).gap(gap).align(Align::End),
    ])
    .gap(6.0)
    .align(Align::Center)
}

pub fn face(p: &HaloParameters) -> Face {
    let theme = theme();
    let gap = theme.space(3);
    let wide = theme.space(5);

    let preamp = section(
        "PREAMP",
        vec![Knob::new(p.preamp_gain.bind()).large().numbered().node()],
        gap,
    );
    let tone = section(
        "TONE",
        vec![
            Knob::new(p.bass_tone.bind()).large().numbered().node(),
            Knob::new(p.midrange_tone.bind()).large().numbered().node(),
            Knob::new(p.treble_tone.bind()).large().numbered().node(),
        ],
        gap,
    );
    let top = row(vec![
        column(vec![
            Lamp::pilot().label("POWER").node(),
            Presets::default().node(),
        ])
        .gap(gap)
        .align(Align::Start),
        spacer(),
        preamp,
        tone,
    ])
    .gap(wide)
    .align(Align::End);

    let dynamics = section(
        "DYNAMICS",
        vec![
            Knob::new(p.headroom.bind()).numbered().node(),
            Knob::new(p.bloom.bind()).numbered().node(),
            Knob::new(p.reserve.bind()).numbered().node(),
            Knob::new(p.response.bind()).numbered().node(),
        ],
        gap,
    );
    let master = section(
        "MASTER",
        vec![Knob::new(p.output_level.bind()).centered().numbered().node()],
        gap,
    );
    let bottom = row(vec![
        dynamics,
        spacer(),
        master,
        Footswitch::bypass(p.bypass.bind()).compact().node(),
    ])
    .gap(wide)
    .align(Align::End);

    let body = column(vec![top, bottom])
        .gap(theme.space(4))
        .align(Align::Stretch);
    Face::new(
        theme,
        Panel::amp_head()
            .grille(Side::Top, 116.0, Some("HALO"))
            .cloth(Cloth::Weave)
            .letters()
            .around(body),
    )
}
