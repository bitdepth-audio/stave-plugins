//! The lodestone face — dark, flat, the neon kept for meaning. The field
//! window is the instrument: on the left the floor of wells seen from
//! the side, the ball (amber) sitting in one; to its right the scope on
//! the same scale, the input as a pale line, the ball's path glowing
//! amber over it, and the wells as teal rails, so you watch the wave
//! stick to a rail and slip to the next. Below: FIELD (MAGNET, GRID,
//! FOLLOW), BALL (PULL, WOBBLE, DRIFT) and OUT (MIX).

use stave::face::photo::hex;
use stave::face::{CapStyle, Coat, Finish, Hardware, Palette};
use stave::prelude::*;

use crate::params::LodestoneParams;
use crate::{LodestoneTaps, SCOPE_RATE};

const AMBER: Color = Color::rgba(1.0, 0.68, 0.2, 1.0);
const TEAL: Color = Color::rgba(0.21, 0.95, 0.82, 1.0);

fn alpha(c: Color, a: f64) -> Color {
    Color::rgba(c.r, c.g, c.b, a)
}

/// Blue-black anodized, pale print, amber light.
fn theme() -> Theme {
    let base = Theme::graphite();
    Theme {
        name: "ferrite",
        finish: Finish { coat: Coat::Anodized, surface: hex(0x0C1019), plate: hex(0x080A12), desk: hex(0x040508), radius: 8.0 },
        palette: Palette {
            ink: Color::rgba(0.86, 0.87, 0.92, 1.0),
            ink_soft: Color::rgba(0.86, 0.87, 0.92, 0.5),
            accent: AMBER,
            screen: Color::rgba(0.014, 0.016, 0.03, 1.0),
            phosphor: AMBER,
        },
        hardware: Hardware { caps: CapStyle::Soft, cap: hex(0x171A24), pointer: AMBER, lamp: [1.9, 1.2, 0.35] },
        ..base
    }
}

pub fn face(p: &LodestoneParams) -> Face {
    let theme = theme();
    let gap = theme.space(3);
    let header = row(vec![
        Title::new("LODESTONE").tagline("magnetic distortion · the wave sticks in the wells and slips free").node(),
        spacer(),
        Presets { width: 184.0 }.node(),
        Footswitch::bypass(p.bypass.bind()).compact().node(),
    ])
    .gap(theme.space(3))
    .align(Align::Start);
    let field = Display::new(SCREEN_W, SCREEN_H, draw_field).taps(LodestoneTaps::ALL).animated().node();
    let plate = |name, nodes: Vec<FaceNode>| Plate::titled(name).around(row(nodes).gap(gap).align(Align::Center));
    let controls = row(vec![
        plate("FIELD", vec![
            Knob::new(p.magnet.bind()).large().node(),
            Knob::new(p.grid.bind()).node(),
            Knob::new(p.follow.bind()).node(),
        ]),
        plate("BALL", vec![
            Knob::new(p.pull.bind()).node(),
            Knob::new(p.wobble.bind()).node(),
            Knob::new(p.drift.bind()).small().node(),
        ]),
        plate("OUT", vec![Knob::new(p.mix.bind()).node()]),
    ])
    .gap(gap)
    .align(Align::Stretch);
    let body = column(vec![header, field, controls]).gap(theme.space(3)).align(Align::Stretch);
    Face::new(theme, Panel::default().around(body))
}

// ------------------------------------------------------------- the field

const SCREEN_W: f64 = 820.0;
const SCREEN_H: f64 = 230.0;
/// The side view of the wells, left of the scope.
const FLOOR_W: f64 = 120.0;
/// The scope shows this long (s), triggered on the input.
const SPAN_S: f64 = 0.02;

/// The y of amplitude `v` in the field `r`, `full` amplitude at the
/// edges' margin.
fn level_y(r: Rect, v: f64, full: f64) -> f64 {
    r.y + r.h / 2.0 - 0.44 * r.h * (v / full)
}

fn draw_field(f: &Frame<'_>, r: Rect, s: &mut Scene) {
    let ty = f.theme.typography;
    let ink = f.theme.palette.ink;
    let spacing = Some(f.tap(LodestoneTaps::SPACING)).filter(|v| v.is_finite() && *v > 0.0).unwrap_or(0.06);
    let ball = f.tap(LodestoneTaps::BALL);
    let stuck = f.tap(LodestoneTaps::STUCK).clamp(0.0, 1.0);

    let (mut input, mut path) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    let n = f.controller.capture(0, &mut input).min(f.controller.capture(1, &mut path));
    let span = ((SPAN_S * f64::from(SCOPE_RATE)) as usize).min(n.saturating_sub(1));
    let mut start = n.saturating_sub(span);
    if span >= 32 {
        let search = (span / 2).min(start);
        for i in (start - search + 1..=start).rev() {
            if input[i - 1] < 0.0 && input[i] >= 0.0 {
                start = i;
                break;
            }
        }
    }
    let window = start..(start + span).min(n);
    let peak = window.clone().map(|i| input[i].abs().max(path[i].abs())).fold(0.0f32, f32::max);
    // The scale: the loudest of the window, never finer than three wells.
    let full = f64::from(peak).max(3.0 * spacing);

    // The rails: the wells, across the floor and the scope.
    let field = Rect { x: r.x + 10.0, y: r.y + 10.0, w: r.w - 20.0, h: r.h - 20.0 };
    let wells = (full / spacing).floor() as i64;
    let fine = wells > 24;
    for k in -wells..=wells {
        let y = level_y(field, k as f64 * spacing, full);
        let a = if k == 0 { 0.32 } else if fine { 0.07 } else { 0.16 };
        s.stroke(Path::new().move_to(pt(field.x + FLOOR_W * 0.55, y)).line_to(pt(field.x + field.w, y)), Stroke::new(alpha(TEAL, a), 0.7));
    }

    // The floor from the side: the wells as a ridged wall, the ball in one.
    let floor = Rect { x: field.x, y: field.y, w: FLOOR_W - 16.0, h: field.h };
    let wall = |v: f64| floor.x + floor.w * (0.55 + 0.3 * (0.5 - 0.5 * (core::f64::consts::TAU * v / spacing).cos()));
    let steps = 160;
    let ridge: Vec<_> = (0..=steps)
        .map(|i| {
            let v = full * (1.0 - 2.0 * i as f64 / steps as f64);
            pt(wall(v), level_y(field, v, full))
        })
        .collect();
    s.stroke(Path::polyline(&ridge), Stroke::round(alpha(TEAL, 0.55), 1.2));
    let by = level_y(field, ball.clamp(-full, full), full);
    let bx = wall(ball) - 6.0;
    s.solid(Path::circle(pt(bx, by), 11.0), alpha(AMBER, 0.12 + 0.18 * stuck));
    s.solid(Path::circle(pt(bx, by), 5.0), AMBER);

    // The scope: the input pale, the ball's path amber over the rails.
    let sc = Rect { x: field.x + FLOOR_W, y: field.y, w: field.w - FLOOR_W, h: field.h };
    s.stroke(Path::new().move_to(pt(sc.x, sc.y)).line_to(pt(sc.x, sc.y + sc.h)), Stroke::new(alpha(ink, 0.12), 0.6));
    if window.len() >= 32 {
        let len = window.len() as f64;
        let at = |i: usize, v: f32| pt(sc.x + sc.w * (i - start) as f64 / len, level_y(sc, f64::from(v), full));
        let line = |v: &[f32]| Path::polyline(&window.clone().map(|i| at(i, v[i])).collect::<Vec<_>>());
        s.stroke(line(&input), Stroke::round(alpha(ink, 0.4), 1.0));
        s.stroke(line(&path), Stroke::round(alpha(AMBER, 0.14), 7.0));
        s.stroke(line(&path), Stroke::round(AMBER, 1.7));
    }

    // The readout: how stuck, and how far apart the wells are.
    let right = ty.caption.align(TextAlign::Right);
    let x = r.x + r.w - 16.0;
    // Nothing coming in: the ball is home, and FOLLOW has shrunk the
    // wells to nothing; say so rather than "100% stuck".
    if peak < 1e-4 {
        s.text_in(pt(x, r.y + 26.0), "AT REST", ty.value_size, alpha(ink, 0.5), ty.value.align(TextAlign::Right));
        return;
    }
    s.text_in(pt(x, r.y + 26.0), format!("STUCK {:.0}%", 100.0 * stuck), ty.value_size, alpha(AMBER, 0.9), ty.value.align(TextAlign::Right));
    let db = 20.0 * spacing.log10();
    s.text_in(pt(x, r.y + 42.0), format!("WELLS {db:.0} dB APART"), ty.caption_size, alpha(TEAL, 0.7), right);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn louder_sits_higher() {
        let r = Rect { x: 0.0, y: 0.0, w: 10.0, h: 100.0 };
        assert!(level_y(r, 0.5, 1.0) < level_y(r, 0.0, 1.0));
        assert_eq!(level_y(r, 0.0, 1.0), 50.0);
    }
}
