//! The ballast face — the whole window, a pure function of params. A
//! boutique bass head: graphite tolex with brass piping, a dark
//! oxblood weave grille with the name set in brass letters, and a deep
//! oxblood anodized faceplate printed in brass with black dome knobs
//! on numbered dials. Top row: the harmonic ladder (the note as it
//! leaves, and each harmonic the generator is making) and the three
//! harmonic controls (large); beneath: SOLO, the mix and the master.

use stave::face::photo::hex;
use stave::face::{CapStyle, Cloth, Coat, Coverings, Finish, Hardware, Palette, Typography};
use stave::prelude::*;

use crate::params::BallastParameters;
use crate::BallastTaps;

/// Brass print and light.
const BRASS: Color = Color::rgba(0.86, 0.69, 0.40, 1.0);
/// The odd harmonics: paler, the tight end of CHARACTER.
const CHAMPAGNE: Color = Color::rgba(0.96, 0.88, 0.70, 1.0);

fn alpha(c: Color, a: f64) -> Color {
    Color::rgba(c.r, c.g, c.b, a)
}

/// Oxblood anodized faceplate, brass print, black domes, graphite
/// tolex with brass piping.
fn theme() -> Theme {
    let base = Theme::graphite();
    Theme {
        name: "ballast",
        finish: Finish {
            coat: Coat::Anodized,
            surface: hex(0x4C171B),
            plate: hex(0x3B1115),
            desk: hex(0x110C0C),
            radius: 10.0,
        },
        palette: Palette {
            ink: BRASS,
            ink_soft: alpha(BRASS, 0.55),
            accent: Color::rgba(0.95, 0.78, 0.45, 1.0),
            screen: Color::rgba(0.035, 0.022, 0.02, 1.0),
            phosphor: BRASS,
        },
        hardware: Hardware {
            caps: CapStyle::Dome,
            cap: hex(0x120E0D),
            pointer: Color::rgba(0.93, 0.80, 0.55, 1.0),
            lamp: [1.9, 1.05, 0.3],
        },
        coverings: Coverings {
            tolex: hex(0x1A1818),
            piping: hex(0x8C6B3A),
            grille: hex(0x3A2422),
            badge: [0.84, 0.66, 0.36],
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

/// A printed section of the faceplate: its name over its controls.
fn section(title: &'static str, nodes: Vec<FaceNode>, gap: f64) -> FaceNode {
    column(vec![Caption::new(title).node(), row(nodes).gap(gap).align(Align::End)])
        .gap(6.0)
        .align(Align::Center)
}

pub fn face(p: &BallastParameters) -> Face {
    let theme = theme();
    let gap = theme.space(3);
    let wide = theme.space(5);

    let ladder = Display::new(LADDER_W, LADDER_H, draw_ladder)
        .taps(BallastTaps::ALL)
        .reads(&[p.frequency.bind()])
        .animated()
        .node();
    let harmonics = section(
        "HARMONICS",
        vec![
            Knob::new(p.frequency.bind()).large().numbered().node(),
            Knob::new(p.intensity.bind()).large().numbered().node(),
            Knob::new(p.character.bind()).large().numbered().node(),
        ],
        gap,
    );
    let top = row(vec![
        column(vec![Lamp::pilot().label("POWER").node(), Presets::default().node()])
            .gap(gap)
            .align(Align::Start),
        ladder,
        spacer(),
        harmonics,
    ])
    .gap(wide)
    .align(Align::End);

    let listen = section("LISTEN", vec![Toggle::new(p.solo.bind()).label("HARMONICS").node()], gap);
    let mix = section(
        "MIX",
        vec![
            Knob::new(p.original.bind()).numbered().node(),
            Knob::new(p.output.bind()).centered().numbered().node(),
        ],
        gap,
    );
    let bottom = row(vec![listen, spacer(), mix, Footswitch::bypass(p.bypass.bind()).compact().node()])
        .gap(wide)
        .align(Align::End);

    let body = column(vec![top, bottom]).gap(theme.space(4)).align(Align::Stretch);
    Face::new(
        theme,
        Panel::amp_head().grille(Side::Top, 116.0, Some("BALLAST")).cloth(Cloth::Weave).letters().around(body),
    )
}

// ------------------------------------------------------- the harmonic ladder

const LADDER_W: f64 = 250.0;
const LADDER_H: f64 = 128.0;
/// The ladder's span, dBFS.
const FLOOR_DB: f64 = -48.0;
/// One LED rung per this many dB.
const RUNG_DB: f64 = 3.0;
const NAMES: [&str; 5] = ["F", "2", "3", "4", "5"];

/// How many of a column's rungs `level` (linear) lights, fractional.
fn lit_rungs(level: f64) -> f64 {
    let db = 20.0 * level.max(1e-9).log10();
    ((db - FLOOR_DB) / RUNG_DB).clamp(0.0, -FLOOR_DB / RUNG_DB)
}

fn draw_ladder(f: &Frame<'_>, r: Rect, s: &mut Scene) {
    let ty = f.theme.typography;
    let taps = [
        BallastTaps::FUNDAMENTAL,
        BallastTaps::SECOND,
        BallastTaps::THIRD,
        BallastTaps::FOURTH,
        BallastTaps::FIFTH,
    ];
    let split_hz = f.param(0).map_or(90.0, |p| p.denormalize(f.bound(0)));
    let rungs = (-FLOOR_DB / RUNG_DB) as usize;
    let (top, bottom) = (r.y + 22.0, r.y + r.h - 20.0);
    let rung_h = (bottom - top) / rungs as f64;
    let (left, right) = (r.x + 30.0, r.x + r.w - 14.0);
    let col_w = (right - left) / taps.len() as f64;

    // dB scale on the left.
    let scale = ty.caption.align(TextAlign::Right);
    for db in [0.0, -12.0, -24.0, -36.0, -48.0] {
        let y = bottom - (db - FLOOR_DB) / -FLOOR_DB * (bottom - top);
        s.text_in(pt(left - 6.0, y + 2.5), format!("{db:.0}"), 6.5, alpha(BRASS, 0.45), scale);
    }
    for (k, tap) in taps.iter().enumerate() {
        let color = match k {
            0 => Color::rgba(0.92, 0.90, 0.86, 1.0),
            1 | 3 => BRASS,
            _ => CHAMPAGNE,
        };
        let lit = lit_rungs(f.tap(*tap).max(0.0));
        let x = left + col_w * k as f64 + col_w * 0.18;
        let w = col_w * 0.64;
        for i in 0..rungs {
            let y = bottom - rung_h * (i as f64 + 1.0) + 1.0;
            let on = (lit - i as f64).clamp(0.0, 1.0);
            s.solid(Path::rect(pt(x, y), w, rung_h - 2.0), alpha(color, 0.07 + 0.85 * on));
        }
        let label = ty.caption.align(TextAlign::Center);
        s.text_in(pt(x + w / 2.0, bottom + 13.0), NAMES[k], ty.caption_size, alpha(color, 0.8), label);
    }
    // The split, over the ladder.
    let readout = ty.caption.align(TextAlign::Right);
    s.text_in(pt(right, r.y + 13.0), format!("SPLIT {split_hz:.0} HZ"), 6.5, alpha(BRASS, 0.55), readout);
    let title = ty.caption.align(TextAlign::Left);
    s.text_in(pt(left - 22.0, r.y + 13.0), "HARMONIC LADDER", 6.5, alpha(BRASS, 0.55), title);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ladder_lights_by_level() {
        assert_eq!(lit_rungs(1.0), 16.0);
        assert_eq!(lit_rungs(0.0), 0.0);
        assert!((lit_rungs(db_to_amp(-24.0) as f64) - 8.0).abs() < 1e-3);
    }
}
