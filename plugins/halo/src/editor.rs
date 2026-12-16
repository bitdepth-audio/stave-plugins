//! The halo face: three views, flipped from the shared top bar (INPUT ·
//! the views over the presets · OUTPUT and power), the rig on the stage.
//!
//! - PEDALS: STILL (the opto compressor) and DRIFT (the bucket-brigade
//!   chorus), die-cast, in signal order.
//! - AMP: the head as a boutique clean amp — cream tolex with dark
//!   piping, an oatmeal weave grille across the top with the name in
//!   dark metal, and a brushed champagne faceplate printed in signal
//!   order: the preamp's gain, the stack, the headroom pair, the bloom
//!   pair, and the three power reservoirs lit live (the head's own
//!   idea: bass cannot drain the chime).
//! - CAB: the shared CAB section on the same champagne head.

use stave::face::photo::hex;
use stave::face::{CapStyle, Cloth, Coat, Coverings, Finish, Hardware, Palette, Typography};
use stave::prelude::*;

use cab::face::{controls, CabBinds};
use rig_face::{bar, on_stage, pedal, power, preset_field, ring, stage, view_tabs, Icon};

use crate::params::HaloParameters;
use crate::HaloTaps;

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

/// The editor-local page set the header's tabs flip.
const VIEWS: u32 = 1;

/// The grille across the top of the AMP and CAB heads: the badge's strip.
const GRILLE_H: f64 = 64.0;

/// A printed section of the faceplate: its name on the faceplate's one
/// caption line, its controls' bottoms on the one control line (the
/// row stretches every section to the same height).
fn section(title: &'static str, controls: Vec<FaceNode>, gap: f64) -> FaceNode {
    column(vec![Caption::new(title).node(), spacer(), row(controls).gap(gap).align(Align::End)])
        .gap(8.0)
        .align(Align::Center)
}

/// A champagne head on the stage: the weave grille across its top.
fn head(content: FaceNode) -> FaceNode {
    on_stage(
        Panel { margin: 0.0, ..Panel::amp_head() }
            .grille(Side::Top, GRILLE_H, Some("HALO"))
            .cloth(Cloth::Weave)
            .letters()
            .around(content),
    )
}

pub fn face(p: &HaloParameters) -> Face {
    let theme = theme();
    let gap = theme.space(3);
    let wide = theme.space(5);

    // ---- toolbar: input · (views over presets) · output, bypass --------
    const SIDE: f64 = 140.0;
    let tabs = vec![("PEDALS", Icon::Pedal), ("AMP", Icon::Amp), ("CAB", Icon::Cab)];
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

    // ---- PEDALS ------------------------------------------------------
    // Pale paints, so the faceplate's dark print reads on them: a studio
    // grey-blue for the compressor, the classic chorus's pale aqua.
    let print = Color::rgba(0.07, 0.08, 0.09, 1.0);
    let still = pedal(
        (0.58, 0.64, 0.70),
        "STILL",
        "OPTICAL COMPRESSOR",
        print,
        row(vec![Knob::new(p.still_peak.bind()).node(), Knob::new(p.still_level.bind()).node()])
            .gap(theme.space(6))
            .align(Align::Start),
        Footswitch::new(p.still_on.bind()).label(" ").node(),
    );
    let drift = pedal(
        (0.42, 0.70, 0.72),
        "DRIFT",
        "BUCKET-BRIGADE CHORUS",
        print,
        row(vec![
            Knob::new(p.drift_rate.bind()).node(),
            Knob::new(p.drift_depth.bind()).node(),
            Knob::new(p.drift_mix.bind()).label("MIX").node(),
        ])
        .gap(theme.space(2))
        .align(Align::Start),
        Footswitch::new(p.drift_on.bind()).label(" ").node(),
    );
    let pedals = row(vec![spacer(), still, drift, spacer()]).gap(theme.space(7)).align(Align::Center);

    // ---- AMP ---------------------------------------------------------
    let reservoirs = section(
        "RESERVOIRS",
        vec![
            Meter::unit(HaloTaps::LOW_RESERVOIR).label("LOW").height(96.0).node(),
            Meter::unit(HaloTaps::MID_RESERVOIR).label("MID").height(96.0).node(),
            Meter::unit(HaloTaps::HIGH_RESERVOIR).label("HIGH").height(96.0).node(),
        ],
        gap,
    );
    let amp = row(vec![
        column(vec![spacer(), Lamp::pilot().label("POWER").node()]).align(Align::Center),
        section("PREAMP", vec![Knob::new(p.preamp_gain.bind()).large().numbered().node()], gap),
        section(
            "TONE",
            vec![
                Knob::new(p.bass_tone.bind()).large().numbered().node(),
                Knob::new(p.midrange_tone.bind()).large().numbered().node(),
                Knob::new(p.treble_tone.bind()).large().numbered().node(),
            ],
            gap,
        ),
        section("HEADROOM", vec![Knob::new(p.headroom.bind()).numbered().node(), Knob::new(p.reserve.bind()).numbered().node()], gap),
        section("BLOOM", vec![Knob::new(p.bloom.bind()).numbered().node(), Knob::new(p.response.bind()).numbered().node()], gap),
        reservoirs,
    ])
    .gap(wide)
    .align(Align::Stretch)
    .justify(Justify::SpaceBetween)
    .width(Dim::Fill(1.0))
    .pad(theme.space(2));
    let amp = head(amp);

    // ---- CAB ---------------------------------------------------------
    let binds = CabBinds {
        on: p.cab_on.bind(),
        ir: p.cab_ir.bind(),
        low_cut: p.cab_low_cut.bind(),
        high_cut: p.cab_high_cut.bind(),
        mix: p.cab_mix.bind(),
    };
    let cab = controls(&p.cab_library, binds, Tabs::of(&p.cab_ir).node(), HaloTaps::CAB, theme.space(4));
    let cab = row(vec![
        section("CABINET", vec![cab.cabinet], gap),
        section("RESPONSE", vec![cab.response], gap),
        section("FILTER", cab.filter, gap),
        section("OUTPUT", cab.output, gap),
    ])
    .gap(wide)
    .align(Align::Stretch)
    .justify(Justify::SpaceBetween)
    .width(Dim::Fill(1.0))
    .pad(theme.space(2));
    let cab = head(cab);

    let views = vec![pedals, amp, cab];
    let stage = stage(pages(VIEWS, views).pad(theme.space(6)));
    Face::new(theme, column(vec![header, stage]).align(Align::Stretch))
}
