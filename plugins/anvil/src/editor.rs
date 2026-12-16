//! The anvil face: three views, flipped from the header.
//!
//! - PEDALS: the two pedals around the head, each its own enclosure.
//!   DROP sits in front of the amp (interval, sub, blend); COLLAPSE sits
//!   in the effects loop after it (loops of the head that decay).
//! - AMP: the head itself, one row of printed sections in signal order:
//!   preamp, tone stack, power amp, voicing.
//! - CAB: the cabinet after the head, the same head-and-grille build:
//!   the impulse response (three factory 4x12s or a file), its response
//!   through the cuts, the cuts, and the cab's on/off and mix.
//!
//! The header carries what every view needs: the view tabs, the preset
//! browser, the output level and bypass.

use stave::face::photo::hex;
use stave::face::{CapStyle, Cloth, Coat, Coverings, Finish, Hardware, Palette, Typography};
use stave::prelude::*;

use cab::face::{controls, CabBinds};
use rig_face::{bar, on_stage, pedal, power, preset_field, ring, stage, view_tabs, Icon};

use crate::AnvilTaps;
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

/// The editor-local page set the header's tabs flip.
const VIEWS: u32 = 1;

/// The grille under the AMP and CAB controls: the badge's strip, the
/// same on both pages, so the controls keep the height.
const GRILLE_H: f64 = 64.0;

/// A titled section: one row of controls, bottoms aligned.
fn section(title: &'static str, controls: Vec<FaceNode>, gap: f64) -> FaceNode {
    Plate::titled(title).around(row(controls).gap(gap).align(Align::End))
}

pub fn face(p: &AnvilParameters) -> Face {
    let theme = theme();
    let gap = theme.space(3);

    // ---- header: identity · view tabs · presets, output, bypass ----
    let tabs = vec![("PEDALS", Icon::Pedal), ("AMP", Icon::Amp), ("CAB", Icon::Cab)];
    // ---- toolbar: flat software chrome, not hardware -------------------
    // input · (views over presets, centred) · output, bypass. The two
    // sides are the same width so the centre column sits dead centre.
    const SIDE: f64 = 140.0;
    let header = bar(
        row(vec![
            row(vec![ring(p.input_level.bind(), "INPUT"), spacer()]).align(Align::Center).width(Dim::Px(SIDE)),
            spacer(),
            column(vec![view_tabs(VIEWS, tabs), preset_field(224.0)]).gap(theme.space(2)).align(Align::Center),
            spacer(),
            row(vec![spacer(), ring(p.output_level.bind(), "OUTPUT"), power(p.bypass.bind())])
                .gap(theme.space(3))
                .align(Align::Center)
                .width(Dim::Px(SIDE)),
        ])
        .align(Align::Center)
        .width(Dim::Fill(1.0))
        .pad(theme.space(3)),
    );

    // ---- AMP ---------------------------------------------------------
    let amp = row(vec![
        section(
            "PREAMP",
            vec![
                Knob::new(p.preamp_gain.bind()).large().numbered().node(),
                Knob::new(p.topology_separation_amount.bind()).large().numbered().node(),
            ],
            gap,
        ),
        section(
            "TONE STACK",
            vec![
                Knob::new(p.bass_tone.bind()).numbered().node(),
                Knob::new(p.midrange_tone.bind()).numbered().node(),
                Knob::new(p.treble_tone.bind()).numbered().node(),
            ],
            gap,
        ),
        section(
            "POWER AMP",
            vec![
                Knob::new(p.presence_tone.bind()).centered().numbered().node(),
                Knob::new(p.depth_tone.bind()).centered().numbered().node(),
                Knob::new(p.power_pair_overdrive.bind()).numbered().node(),
            ],
            gap,
        ),
        section(
            "VOICING",
            vec![
                Knob::new(p.input_low_cut.bind()).numbered().node(),
                Knob::new(p.high_frequency_emphasis.bind()).numbered().node(),
            ],
            gap,
        ),
    ])
    .gap(gap)
    .align(Align::Stretch);
    let amp = Panel { margin: 0.0, ..Panel::amp_head() }.grille(Side::Bottom, GRILLE_H, Some("ANVIL")).cloth(Cloth::Mesh).letters().around(amp);
    let amp = on_stage(amp);

    // ---- CAB -----------------------------------------------------------
    let binds = CabBinds {
        on: p.cab_on.bind(),
        ir: p.cab_ir.bind(),
        low_cut: p.cab_low_cut.bind(),
        high_cut: p.cab_high_cut.bind(),
        mix: p.cab_mix.bind(),
    };
    let cab = controls(&p.cab_library, binds, Tabs::of(&p.cab_ir).node(), AnvilTaps::CAB, theme.space(4));
    let cab = row(vec![
        section("CABINET", vec![cab.cabinet], gap),
        section("RESPONSE", vec![cab.response], gap),
        section("FILTER", cab.filter, gap),
        section("OUTPUT", cab.output, gap),
    ])
    .gap(gap)
    .align(Align::Stretch)
    .width(Dim::Fill(1.0));
    let cab = Panel { margin: 0.0, ..Panel::amp_head() }.grille(Side::Bottom, GRILLE_H, Some("ANVIL")).cloth(Cloth::Mesh).letters().around(cab);
    let cab = on_stage(cab);

    // ---- PEDALS --------------------------------------------------------
    // Two stompboxes in signal order: controls across the top, the name
    // printed in the middle, the footswitch and its LED at the bottom.
    let cream = Color::rgba(0.96, 0.87, 0.78, 1.0);
    let drop_pedal = pedal(
        (0.42, 0.07, 0.08),
        "DROP",
        "POLYPHONIC DROP TUNE",
        cream,
        column(vec![
            row(vec![Knob::new(p.difference_tone.bind()).node(), Knob::new(p.drop_blend.bind()).node()])
                .gap(theme.space(6))
                .align(Align::Start),
            Selector::new(p.drop_tuning.bind()).label("INTERVAL").node(),
        ])
        .gap(theme.space(1))
        .align(Align::Center),
        Footswitch::new(p.drop_on.bind()).label(" ").node(),
    );
    let collapse_pedal = pedal(
        (0.13, 0.13, 0.15),
        "COLLAPSE",
        "LOOPS THAT DECAY",
        Color::rgba(0.93, 0.72, 0.52, 1.0),
        row(vec![
            Knob::new(p.collapse_time.bind()).node(),
            Knob::new(p.collapse_life.bind()).node(),
            Knob::new(p.collapse_mix.bind()).node(),
        ])
        .gap(theme.space(2))
        .align(Align::Start),
        Footswitch::new(p.collapse.bind()).label(" ").node(),
    );
    let pedals = row(vec![spacer(), drop_pedal, collapse_pedal, spacer()])
        .gap(theme.space(7))
        .align(Align::Center);

    let views = vec![pedals, amp, cab];
    // No case around the window: the toolbar, then the rig on a plain
    // backdrop, so the amp head and the pedals are the only hardware.
    let stage = stage(pages(VIEWS, views).pad(theme.space(6)));
    let body = column(vec![header, stage]).align(Align::Stretch);
    Face::new(theme, body)
}
