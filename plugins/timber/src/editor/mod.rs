//! Timber's face: an obsidian studio drum console with warm amber phosphor
//! hardware. Top deck exposes the three modeling tiers (`MODEL`: CIRCUIT,
//! PUNCH, NEURAL, VARY), the studio multi-mic matrix (`MICS`: CLOSE, OH, ROOM,
//! SIZE, BLEED), and the master kit bus (`KIT`: PEDAL, TONE, OUTPUT, ACTIVE,
//! bypass). The studio deck holds the live kit screen (top-down kit lit by
//! each piece's level, plus the room-smash gain-reduction bar), `ROOM` (SPACE,
//! SMASH, SYMPATHY), `GROOVE` (style, PLAY, SWING, FEEL) and the `TRACK` sidechain
//! sensitivity. Below sit two editor-local pages (`SHELLS` and `METAL + CLAP`)
//! covering all ten drum strips.

use drumcore::PieceId;
use stave::face::photo::hex;
use stave::face::{CapStyle, Coat, Finish, Hardware, Palette};
use stave::prelude::*;

use crate::params::TimberParams;
use crate::plugin::TimberTaps;

const ROW: usize = 3;
const STRIP_W: f64 = 356.0;
const PAGES: u32 = 1;

/// Editor-local pages: every `PieceId` appears on exactly one page.
pub const STRIP_PAGES: [(&str, &[usize]); 2] = [
    // Kick, Snare, Rim/Stick, Low Tom, Mid Tom, High Tom
    ("SHELLS", &[0, 1, 2, 3, 4, 5]),
    // Hi-Hat, Ride, Crash, Clap
    ("METAL + CLAP", &[6, 7, 8, 9]),
];

fn theme() -> Theme {
    let base = Theme::graphite();
    let amber = Color::rgba(1.0, 0.69, 0.22, 1.0);
    Theme {
        name: "timber",
        finish: Finish {
            coat: Coat::Powder,
            surface: hex(0x161413),
            plate: hex(0x0E0D0C),
            desk: hex(0x090808),
            radius: 6.0,
        },
        palette: Palette {
            ink: Color::rgba(0.92, 0.89, 0.84, 1.0),
            ink_soft: Color::rgba(0.92, 0.89, 0.84, 0.52),
            accent: amber,
            screen: Color::rgba(0.04, 0.03, 0.02, 1.0),
            phosphor: amber,
        },
        hardware: Hardware {
            caps: CapStyle::Soft,
            cap: hex(0x25211E),
            pointer: amber,
            lamp: [1.7, 1.15, 0.32],
        },
        ..base
    }
}

/// Top-down kit layout on the screen (x, y in 0..1, base radius in 0..1 of height).
const KIT_SPOTS: [(f64, f64, f64); 10] = [
    (0.50, 0.70, 0.20), // Kick
    (0.33, 0.55, 0.12), // Snare
    (0.27, 0.66, 0.05), // Rim / stick
    (0.68, 0.58, 0.15), // Low tom
    (0.56, 0.30, 0.11), // Mid tom
    (0.42, 0.30, 0.10), // High tom
    (0.16, 0.48, 0.10), // Hi-hat
    (0.84, 0.36, 0.15), // Ride
    (0.24, 0.20, 0.13), // Crash
    (0.84, 0.78, 0.07), // Clap
];

fn kit_screen(f: &Frame<'_>, r: Rect, s: &mut Scene) {
    screens::grid(f, r, s, 8, 4);
    let ph = f.theme.palette.phosphor;
    let tint = |a: f64| Color::rgba(ph.r, ph.g, ph.b, ph.a * a);
    let bar_w = 10.0;
    let kit_w = r.w - bar_w - 12.0;
    for (k, &(x, y, rad)) in KIT_SPOTS.iter().enumerate() {
        let level = f.tap(TimberTaps::PIECES[k]).clamp(0.0, 1.0);
        let lit = (level * 2.2).min(1.0);
        let c = pt(r.x + 6.0 + x * kit_w, r.y + y * r.h);
        let radius = rad * r.h;
        if lit > 0.002 {
            s.solid(Path::circle(c, radius * (1.0 + 0.35 * lit)), tint(0.10 + 0.35 * lit));
        }
        s.stroke(Path::circle(c, radius), Stroke::new(tint(0.35 + 0.65 * lit), 1.4));
    }
    // Room smash gain-reduction bar (grows down from the top).
    let gr = f.tap(TimberTaps::SMASH).clamp(0.0, 1.0);
    let bx = r.x + r.w - bar_w - 6.0;
    let (by, bh) = (r.y + 6.0, r.h - 12.0);
    let frame = Path::new()
        .move_to(pt(bx, by))
        .line_to(pt(bx + bar_w, by))
        .line_to(pt(bx + bar_w, by + bh))
        .line_to(pt(bx, by + bh))
        .close();
    s.stroke(frame, Stroke::new(tint(0.35), 1.0));
    if gr > 0.002 {
        let h = bh * gr;
        let fill = Path::new()
            .move_to(pt(bx, by))
            .line_to(pt(bx + bar_w, by))
            .line_to(pt(bx + bar_w, by + h))
            .line_to(pt(bx, by + h))
            .close();
        s.solid(fill, tint(0.85));
    }
}

fn kit_moving(f: &Frame<'_>) -> bool {
    f.tap(TimberTaps::ACTIVE) > 0.0 || f.tap(TimberTaps::SMASH) > 0.0
}

fn strip(p: &TimberParams, k: usize, gap: f64) -> FaceNode {
    let s = &p.strips[k];
    Plate::titled(PieceId::ALL[k].title()).around(
        row(vec![
            Lamp::tap(TimberTaps::PIECES[k], 0.002).node(),
            Knob::new(s.level.bind()).small().label("LEVEL").node(),
            Knob::new(s.tune.bind()).small().centered().label("TUNE").node(),
            Knob::new(s.decay.bind()).small().label("DECAY").node(),
            Knob::new(s.snap.bind()).small().label("SNAP").node(),
            Knob::new(s.pan.bind()).small().centered().label("PAN").node(),
        ])
        .gap(gap)
        .align(Align::Center),
    )
}

pub fn face(p: &TimberParams) -> Face {
    let theme = theme();
    let gap = theme.space(0);

    let header = row(vec![
        Title::new("TIMBER").tagline("full drum engine").node(),
        spacer(),
        Plate::titled("MODEL").around(
            row(vec![
                Knob::new(p.circuit.bind()).small().label("CIRCUIT").node(),
                Knob::new(p.punch.bind()).small().label("PUNCH").node(),
                Knob::new(p.neural.bind()).small().label("NEURAL").node(),
                Knob::new(p.variation.bind()).small().label("VARY").node(),
            ])
            .gap(gap)
            .align(Align::Center),
        ),
        Plate::titled("MICS").around(
            row(vec![
                Knob::new(p.close.bind()).small().label("CLOSE").node(),
                Knob::new(p.overhead.bind()).small().label("OH").node(),
                Knob::new(p.room.bind()).small().label("ROOM").node(),
                Knob::new(p.size.bind()).small().label("SIZE").node(),
                Knob::new(p.bleed.bind()).small().label("BLEED").node(),
            ])
            .gap(gap)
            .align(Align::Center),
        ),
        Plate::titled("KIT").around(
            row(vec![
                Knob::new(p.pedal.bind()).small().label("PEDAL").node(),
                Knob::new(p.tone.bind()).small().centered().label("TONE").node(),
                Knob::new(p.output.bind()).small().centered().label("OUTPUT").node(),
                Lamp::tap(TimberTaps::ACTIVE, 0.5).label("VOICES").node(),
                Footswitch::bypass(p.bypass.bind()).compact().node(),
            ])
            .gap(gap)
            .align(Align::Center),
        ),
    ])
    .gap(theme.space(1))
    .align(Align::Center);

    let mut screen_taps = TimberTaps::PIECES.to_vec();
    screen_taps.push(TimberTaps::SMASH);
    screen_taps.push(TimberTaps::ACTIVE);
    let studio = row(vec![
        Display::new(300.0, 120.0, kit_screen)
            .taps(&screen_taps)
            .animated_while(kit_moving)
            .node(),
        Plate::titled("ROOM").around(
            row(vec![
                Selector::new(p.space.bind()).label("SPACE").node(),
                Knob::new(p.smash.bind()).small().label("SMASH").node(),
                Knob::new(p.sympathy.bind()).small().label("SYMPATHY").node(),
            ])
            .gap(gap)
            .align(Align::Center),
        ),
        Plate::titled("GROOVE").around(
            row(vec![
                Stepper::new(p.groove.bind()).label("STYLE").width(116.0).node(),
                Toggle::new(p.play.bind()).label("PLAY").node(),
                Knob::new(p.swing.bind()).small().label("SWING").node(),
                Knob::new(p.feel.bind()).small().label("FEEL").node(),
            ])
            .gap(gap)
            .align(Align::Center),
        ),
        Plate::titled("TRACK").around(
            row(vec![Knob::new(p.tracker.bind()).small().label("SENS").node()])
                .gap(gap)
                .align(Align::Center),
        ),
    ])
    .gap(theme.space(1))
    .align(Align::Center);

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

    let body = column(vec![header, studio, strips])
        .gap(theme.space(2))
        .align(Align::Stretch);
    let panel = Panel {
        margin: 8.0,
        pad: 16.0,
        screws: false,
        ..Panel::pedal()
    };
    Face::new(theme, panel.around(body))
}
