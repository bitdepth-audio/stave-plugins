//! The anvil face — the whole window, a pure function of params. A
//! modern high-gain head: black tolex with red piping, a black grille
//! band carrying the chrome badge, and a black crinkle faceplate with
//! ivory chicken-heads. The faceplate reads like the amp's signal
//! path: the drop pedal in front, then the preamp, the stack and the
//! master on top (large), the
//! voicing, the power section and COLLAPSE (the loops after the head)
//! beneath.

use stave::face::photo::hex;
use stave::face::{CapStyle, Cloth, Coat, Coverings, Finish, Hardware, Palette, Typography};
use stave::prelude::*;

use crate::params::AnvilParameters;

/// Black crinkle faceplate, chrome print, ivory chicken-heads, black
/// tolex with red piping.
fn theme() -> Theme {
    let base = Theme::graphite();
    Theme {
        name: "anvil",
        finish: Finish {
            coat: Coat::Anodized,
            surface: hex(0x2A2C30),
            plate: hex(0x1E2023),
            desk: hex(0x0A0A0B),
            radius: 10.0,
        },
        palette: Palette {
            ink: Color::rgba(0.92, 0.90, 0.86, 1.0),
            ink_soft: Color::rgba(0.92, 0.90, 0.86, 0.5),
            accent: Color::rgba(0.88, 0.47, 0.24, 1.0),
            screen: Color::rgba(0.03, 0.03, 0.03, 1.0),
            phosphor: Color::rgba(0.95, 0.55, 0.28, 1.0),
        },
        hardware: Hardware {
            caps: CapStyle::Aluminium,
            cap: hex(0x141416),
            pointer: Color::rgba(0.07, 0.07, 0.08, 1.0),
            lamp: [1.7, 0.55, 0.16],
        },
        coverings: Coverings {
            tolex: hex(0x0C0C0D),
            piping: hex(0x6B4A33),
            grille: hex(0x17171A),
            badge: [0.78, 0.58, 0.42],
        },
        // Engraved print: lighter, wider-set legends; captions in the accent.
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
    column(vec![Caption::new(title).node(), row(knobs).gap(gap).align(Align::End)])
        .gap(6.0)
        .align(Align::Center)
}

pub fn face(p: &AnvilParameters) -> Face {
    let theme = theme();
    let gap = theme.space(3);
    let wide = theme.space(5);

    let preamp = section(
        "PREAMP",
        vec![
            Knob::new(p.preamp_gain.bind()).large().numbered().node(),
            Knob::new(p.topology_separation_amount.bind()).large().numbered().node(),
        ],
        gap,
    );
    let tone = section(
        "TONE STACK",
        vec![
            Knob::new(p.bass_tone.bind()).large().numbered().node(),
            Knob::new(p.midrange_tone.bind()).large().numbered().node(),
            Knob::new(p.treble_tone.bind()).large().numbered().node(),
        ],
        gap,
    );
    let master = section("MASTER", vec![Knob::new(p.output_level.bind()).centered().numbered().node()], gap);
    // DROP sits first, as the pedal in front of the amp.
    let drop_pedal = section(
        "DROP",
        vec![
            Stepper::new(p.drop_tuning.bind()).label("TUNE").width(100.0).node(),
            Knob::new(p.drop_blend.bind()).numbered().node(),
        ],
        gap,
    );
    let top = row(vec![
        column(vec![Lamp::pilot().label("POWER").node(), Presets::default().node()])
            .gap(gap)
            .align(Align::Start),
        drop_pedal,
        spacer(),
        preamp,
        tone,
        master,
    ])
    .gap(wide)
    .align(Align::End);

    let voicing = section(
        "VOICING",
        vec![
            Knob::new(p.input_low_cut.bind()).numbered().node(),
            Knob::new(p.difference_tone.bind()).numbered().node(),
            Knob::new(p.high_frequency_emphasis.bind()).numbered().node(),
        ],
        gap,
    );
    let power = section(
        "POWER",
        vec![
            Knob::new(p.power_pair_overdrive.bind()).numbered().node(),
            Knob::new(p.presence_tone.bind()).centered().numbered().node(),
            Knob::new(p.depth_tone.bind()).centered().numbered().node(),
        ],
        gap,
    );
    let collapse = section(
        "COLLAPSE",
        vec![
            Toggle::new(p.collapse.bind()).label("LOOPS").node(),
            Knob::new(p.collapse_time.bind()).numbered().node(),
            Knob::new(p.collapse_life.bind()).numbered().node(),
            Knob::new(p.collapse_mix.bind()).numbered().node(),
        ],
        gap,
    );
    let bottom = row(vec![
        voicing,
        power,
        collapse,
        spacer(),
        Footswitch::bypass(p.bypass.bind()).compact().node(),
    ])
    .gap(wide)
    .align(Align::End);

    let body = column(vec![top, bottom]).gap(theme.space(4)).align(Align::Stretch);
    Face::new(theme, Panel::amp_head().grille(Side::Top, 116.0, Some("ANVIL")).cloth(Cloth::Mesh).letters().around(body))
}
