//! The Strata face — a hammertone enclosure with glossy dome knobs, and
//! a hero display that plays with the sound:
//!
//! ```text
//!  ┌ METATRON ─┬──────── OUTPUT, over the five strata ────────┬─ TRANSFER ─┐
//!  │ the cube  │ glowing scope; the active state's layer lit,  │ glow curve │
//!  │ unfolds   │ bloom pulsing with level                      │ + the ball │
//!  │ into 3D   │                                               │ riding it  │
//!  └───────────┴───────────────────────────────────────────────┴────────────┘
//!   STATE   FUZZ (GAIN, VOLTAGE)   TONE (BASS, TREBLE)   OUT (VOLUME, MIX)
//!   QUALITY (ADAA, OVERSAMPLING, FILTER, BIAS)                 IN ▮ ▮ OUT
//! ```
//!
//! Metatron's cube is the flat 13-circle figure with every centre joined
//! (78 lines). The cube hidden in it — the inner and outer hexagons are
//! a cube seen corner-on — lifts out of the plane as the fuzz works: the
//! louder the output and the harder the stages block, the deeper the
//! figure unfolds into 3D and the hotter it glows. It always turns.

use stave::face::photo::hex;
use stave::face::{CapStyle, Coat, Finish, Hardware, Palette};
use stave::prelude::*;

use crate::engine::StrataTaps;
use crate::params::{StrataParams, STATE_NAMES};

const AMBER: Color = Color::rgba(1.0, 0.70, 0.22, 1.0);
const HOT: Color = Color::rgba(1.0, 0.93, 0.74, 1.0);
const EMBER: Color = Color::rgba(1.0, 0.36, 0.10, 1.0);

/// Each state's layer colour, I (top) … V (bottom).
const LAYERS: [Color; 5] = [
    Color::rgba(1.0, 0.72, 0.30, 1.0),  // silicon: amber
    Color::rgba(0.78, 0.30, 0.16, 1.0), // low: oxide red
    Color::rgba(0.45, 0.85, 0.60, 1.0), // germanium: verdigris
    Color::rgba(1.0, 0.18, 0.22, 1.0),  // LED: red diode
    Color::rgba(1.0, 0.55, 0.95, 1.0),  // riot: hot magenta
];

pub fn theme() -> Theme {
    let base = Theme::graphite();
    Theme {
        name: "strata",
        finish: Finish { coat: Coat::Enamel, surface: hex(0x140F0B), plate: hex(0x080605), desk: hex(0x050403), radius: 10.0 },
        palette: Palette {
            ink: Color::rgba(1.0, 0.95, 0.88, 1.0),
            ink_soft: Color::rgba(1.0, 0.95, 0.88, 0.55),
            accent: EMBER,
            screen: Color::rgba(0.018, 0.012, 0.01, 1.0),
            phosphor: AMBER,
        },
        hardware: Hardware { caps: CapStyle::Dome, cap: hex(0x1A1410), pointer: AMBER, lamp: [2.2, 0.9, 0.25] },
        ..base
    }
}

pub fn face(p: &StrataParams) -> Face {
    let theme = theme();
    let gap = theme.space(3);
    let header = row(vec![
        Title::new("STRATA").tagline("five-state fuzz").node(),
        spacer(),
        Presets { width: 176.0 }.node(),
        Footswitch::bypass(p.bypass.bind()).compact().node(),
    ])
    .gap(gap)
    .align(Align::Start);
    let view = Display::new(858.0, 236.0, draw)
        .reads(&[p.state.bind(), p.gain.bind()])
        .taps(&[
            StrataTaps::BLOCK,
            StrataTaps::SAG,
            StrataTaps::STARVE,
            StrataTaps::LEVEL_IN,
            StrataTaps::LEVEL_OUT,
            StrataTaps::SPAN,
        ])
        .animated()
        .node();
    let knobs = |ks: Vec<FaceNode>| row(ks).gap(gap).align(Align::Center);
    let state = Plate::titled("STATE").around(knobs(vec![Selector::new(p.state.bind()).node()]));
    let fuzz = Plate::titled("FUZZ").around(knobs(vec![
        Knob::new(p.gain.bind()).huge().node(),
        Knob::new(p.voltage.bind()).large().node(),
    ]));
    let tone = Plate::titled("TONE").around(knobs(vec![
        Knob::new(p.bass.bind()).large().node(),
        Knob::new(p.treble.bind()).large().node(),
    ]));
    let out = Plate::titled("OUT").around(knobs(vec![
        Knob::new(p.volume.bind()).large().node(),
        Knob::new(p.mix.bind()).node(),
    ]));
    let quality = Plate::titled("QUALITY").around(knobs(vec![
        Selector::new(p.adaa.bind()).label("ADAA").node(),
        Stepper::new(p.oversampling.bind()).width(96.0).node(),
        Toggle::new(p.filter.bind()).node(),
        Knob::new(p.bias.bind()).small().node(),
    ]));
    let meters = Plate::titled("SIGNAL").around(knobs(vec![
        Meter::db(StrataTaps::LEVEL_IN).label("IN").height(96.0).node(),
        Meter::db(StrataTaps::LEVEL_OUT).label("OUT").height(96.0).node(),
    ]));
    let body = column(vec![
        header,
        view,
        row(vec![state, fuzz, tone, out]).gap(gap).align(Align::Stretch),
        row(vec![quality, meters]).gap(gap).align(Align::Stretch),
    ])
    .gap(gap)
    .align(Align::Stretch);
    Face::new(theme, Panel::default().around(body))
}

// ───────────────────────────── drawing kit ─────────────────────────────

fn al(c: Color, k: f64) -> Color {
    Color::rgba(c.r, c.g, c.b, (c.a * k).clamp(0.0, 1.0))
}

fn mix(a: Color, b: Color, t: f64) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::rgba(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, a.a + (b.a - a.a) * t)
}

/// A neon stroke: three widening haloes under a bright core.
fn glow(s: &mut Scene, path: &Path, c: Color, w: f64, heat: f64) {
    let h = 0.6 + 0.8 * heat.clamp(0.0, 1.5);
    s.stroke(path.clone(), Stroke::round(al(c, 0.05 * h), w * 9.0));
    s.stroke(path.clone(), Stroke::round(al(c, 0.10 * h), w * 4.5));
    s.stroke(path.clone(), Stroke::round(al(c, 0.28 * h), w * 2.2));
    s.stroke(path.clone(), Stroke::round(mix(c, HOT, 0.35 * heat), w));
}

/// A soft radial bloom.
fn bloom(s: &mut Scene, c: Pt, r: f64, col: Color, k: f64) {
    if r <= 0.5 || k <= 0.0 {
        return;
    }
    s.fill(
        Path::circle(c, r),
        Brush::Radial { centre: c, radius: r, stops: vec![(0.0, al(col, 0.55 * k)), (0.35, al(col, 0.18 * k)), (1.0, al(col, 0.0))] },
    );
}

/// An inset glass well: a darker ground, a top shadow, a lit lower lip.
fn well(s: &mut Scene, r: Rect) {
    let p = Path::rect(pt(r.x, r.y), r.w, r.h);
    s.fill(
        p.clone(),
        Brush::Linear {
            from: pt(r.x, r.y),
            to: pt(r.x, r.y + r.h),
            stops: vec![(0.0, Color::rgba(0.0, 0.0, 0.0, 0.62)), (0.5, Color::rgba(0.02, 0.012, 0.008, 0.45)), (1.0, Color::rgba(0.0, 0.0, 0.0, 0.55))],
        },
    );
    s.stroke(Path::new().move_to(pt(r.x, r.y + 0.5)).line_to(pt(r.x + r.w, r.y + 0.5)), Stroke::new(Color::rgba(0.0, 0.0, 0.0, 0.9), 1.0));
    s.stroke(
        Path::new().move_to(pt(r.x, r.y + r.h - 0.5)).line_to(pt(r.x + r.w, r.y + r.h - 0.5)),
        Stroke::new(Color::rgba(1.0, 0.8, 0.5, 0.10), 1.0),
    );
    s.stroke(p, Stroke::new(al(AMBER, 0.12), 1.0));
}

/// Output level (dBFS) → 0..1 "how hard it's going".
fn drive_of(db: f64) -> f64 {
    ((db + 42.0) / 36.0).clamp(0.0, 1.0)
}

// ─────────────────────────────── the hero ──────────────────────────────

fn draw(f: &Frame<'_>, r: Rect, s: &mut Scene) {
    let th = f.theme;
    let ty = &th.typography;
    let state = (f.bound(0) * 4.0).round().clamp(0.0, 4.0) as usize;
    let gain = f.bound(1);
    let heat = drive_of(f.tap(StrataTaps::LEVEL_OUT));
    let block = f.tap(StrataTaps::BLOCK).clamp(0.0, 1.0);
    let starve = f.tap(StrataTaps::STARVE).clamp(0.0, 1.0);
    let t = f.time;

    strata(s, r, state, heat, t);

    let pad = 10.0;
    let side = r.h - 2.0 * pad;
    let meta = Rect { x: r.x + pad, y: r.y + pad, w: side, h: side };
    let curve_r = Rect { x: r.x + r.w - pad - side * 0.92, y: r.y + pad, w: side * 0.92, h: side };
    let scope_r = Rect { x: meta.x + meta.w + pad, y: r.y + pad, w: curve_r.x - (meta.x + meta.w) - 2.0 * pad, h: side };

    // Depth: louder, harder blocking and more gain unfold the cube.
    let depth = (0.15 * gain + 0.7 * heat + 0.4 * block).clamp(0.0, 1.0) * (1.0 - 0.6 * starve);
    metatron(s, meta, depth, heat, t, LAYERS[state]);
    scope(f, s, scope_r, heat, LAYERS[state]);
    transfer(f, s, curve_r, LAYERS[state]);

    let cap = ty.caption.align(TextAlign::Left);
    let name = format!("{}  ·  {}", ["I", "II", "III", "IV", "V"][state], STATE_NAMES[state]);
    s.text_in(pt(scope_r.x + 10.0, scope_r.y + 16.0), name, ty.caption_size, mix(LAYERS[state], HOT, 0.3), cap);
    let info = format!(
        "BLOCK {:>3.0}%   SAG {:>3.0}%   STARVE {:>3.0}%",
        100.0 * block,
        100.0 * f.tap(StrataTaps::SAG).clamp(0.0, 1.0),
        100.0 * starve,
    );
    s.text_in(pt(scope_r.x + scope_r.w - 10.0, scope_r.y + scope_r.h - 10.0), info, ty.caption_size, al(AMBER, 0.75), ty.caption.align(TextAlign::Right));
}

/// The five sediment layers behind everything, wavy and slowly drifting;
/// the active state's layer is lit and its top edge glows with the level.
fn strata(s: &mut Scene, r: Rect, active: usize, heat: f64, t: f64) {
    let band = r.h / 5.0;
    for (i, col) in LAYERS.iter().enumerate() {
        let y0 = r.y + band * i as f64;
        let edge = |x: f64| {
            let u = (x - r.x) / r.w;
            y0 + 3.0 * (u * 9.0 + i as f64 * 1.7 + t * 0.15).sin() + 2.0 * (u * 23.0 - i as f64 + t * 0.07).sin()
        };
        let steps = 48;
        let mut top = Path::new().move_to(pt(r.x, edge(r.x)));
        for k in 1..=steps {
            let x = r.x + r.w * k as f64 / steps as f64;
            top = top.line_to(pt(x, edge(x)));
        }
        let bottom = (y0 + band + 4.0).min(r.y + r.h);
        let body = top.clone().line_to(pt(r.x + r.w, bottom)).line_to(pt(r.x, bottom)).close();
        let lit = i == active;
        let k = if lit { 0.20 + 0.18 * heat } else { 0.05 };
        s.fill(body, Brush::Linear { from: pt(r.x, y0), to: pt(r.x, y0 + band), stops: vec![(0.0, al(*col, k)), (1.0, al(*col, k * 0.25))] });
        if lit {
            glow(s, &top, *col, 1.2, 0.4 + heat);
        } else if i > 0 {
            s.stroke(top, Stroke::new(al(*col, 0.12), 1.0));
        }
    }
}

/// Metatron's cube, unfolding into 3D by `depth`.
fn metatron(s: &mut Scene, r: Rect, depth: f64, heat: f64, t: f64, tint: Color) {
    well(s, r);
    let c = pt(r.x + r.w / 2.0, r.y + r.h / 2.0);
    // The 13 centres: the centre, a hexagon at 1, one at 2 (unit = 2 circle
    // radii). Alternate vertices of each hexagon rise and fall — the cube
    // seen corner-on — the outer opposite to the inner.
    let mut p3 = [[0.0f64; 3]; 13];
    for k in 0..6 {
        let a = std::f64::consts::FRAC_PI_3 * k as f64 + std::f64::consts::FRAC_PI_6;
        let up = if k % 2 == 0 { 1.0 } else { -1.0 };
        p3[1 + k] = [a.cos(), a.sin(), 0.82 * up * depth];
        p3[7 + k] = [2.0 * a.cos(), 2.0 * a.sin(), -1.63 * up * depth];
    }
    // Spin always; tilt and wobble open up with depth.
    let spin = t * 0.22;
    let tilt = 0.95 * depth + 0.06 * (t * 0.9).sin() * depth;
    let yaw = 0.45 * depth * (t * 0.37).sin();
    let rot = |v: [f64; 3]| -> [f64; 3] {
        let (x, y, z) = (v[0] * spin.cos() - v[1] * spin.sin(), v[0] * spin.sin() + v[1] * spin.cos(), v[2]);
        let (y, z) = (y * tilt.cos() - z * tilt.sin(), y * tilt.sin() + z * tilt.cos());
        let (x, z) = (x * yaw.cos() + z * yaw.sin(), -x * yaw.sin() + z * yaw.cos());
        [x, y, z]
    };
    let scale = r.w / 2.0 / 2.75;
    let cam = 7.0;
    let proj: Vec<(Pt, f64, f64)> = p3
        .iter()
        .map(|v| {
            let q = rot(*v);
            let persp = cam / (cam - q[2]);
            (pt(c.x + q[0] * scale * persp, c.y + q[1] * scale * persp), q[2], persp)
        })
        .collect();

    bloom(s, c, r.w * (0.35 + 0.25 * heat), tint, 0.35 + 0.65 * heat);

    // The 13 circles (radius half a centre spacing): crisp when flat,
    // fading as the figure lifts.
    let flat = 1.0 - depth;
    if flat > 0.02 {
        for (pp, _, persp) in &proj {
            s.stroke(Path::circle(*pp, scale * 0.5 * persp), Stroke::new(al(tint, 0.30 * flat), 1.0));
        }
        s.stroke(Path::circle(c, scale * 2.5), Stroke::new(al(tint, 0.10 * flat), 1.0));
    }
    // The 78 lines, back to front: far ones dim, near ones hot.
    let mut lines: Vec<(f64, usize, usize)> = Vec::with_capacity(78);
    for i in 0..13 {
        for j in i + 1..13 {
            lines.push(((proj[i].1 + proj[j].1) * 0.5, i, j));
        }
    }
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (z, i, j) in &lines {
        let near = ((z / 1.8) * 0.5 + 0.5).clamp(0.0, 1.0);
        let k = 0.25 + 0.55 * near + 0.2 * heat;
        let path = Path::new().move_to(proj[*i].0).line_to(proj[*j].0);
        s.stroke(path.clone(), Stroke::round(al(tint, 0.08 * k), 4.0));
        s.stroke(path, Stroke::round(al(mix(tint, HOT, near * heat), 0.55 * k), 0.9));
    }
    // Nodes: glowing beads, bigger and brighter nearer the eye.
    for (pp, z, persp) in &proj {
        let near = ((z / 1.8) * 0.5 + 0.5).clamp(0.0, 1.0);
        let rr = (2.0 + 2.5 * heat) * persp;
        bloom(s, *pp, rr * 4.0, tint, 0.5 + 0.5 * near);
        s.solid(Path::circle(*pp, rr), mix(tint, HOT, 0.4 + 0.5 * near));
    }
}

/// The captured output, a glowing trace over a filled envelope.
fn scope(f: &Frame<'_>, s: &mut Scene, r: Rect, heat: f64, tint: Color) {
    well(s, r);
    let mut buf = vec![0f32; 2048];
    let n = f.controller.capture(0, &mut buf);
    let mid = r.y + r.h / 2.0;
    bloom(s, pt(r.x + r.w / 2.0, mid), r.w * 0.55, tint, 0.15 + 0.5 * heat);
    s.stroke(Path::new().move_to(pt(r.x + 6.0, mid)).line_to(pt(r.x + r.w - 6.0, mid)), Stroke::new(al(AMBER, 0.10), 1.0));
    if n < 2 {
        return;
    }
    let peak = buf[..n].iter().fold(1e-4f32, |m, v| m.max(v.abs()));
    let g = f64::from(1.0 / peak.max(0.05)).min(8.0);
    let half = r.h / 2.0 - 22.0;
    let cols = 220usize;
    let per = (n / cols).max(1);
    let mut upper = Vec::with_capacity(cols);
    let mut lower = Vec::with_capacity(cols);
    let mut trace = Vec::with_capacity(cols);
    for k in 0..cols {
        let a = (k * per).min(n - 1);
        let seg = &buf[a..((k + 1) * per).min(n).max(a + 1)];
        let (lo, hi) = seg.iter().fold((0f32, 0f32), |(a, b), v| (a.min(*v), b.max(*v)));
        let x = r.x + 6.0 + (r.w - 12.0) * k as f64 / (cols - 1) as f64;
        upper.push(pt(x, mid - (f64::from(hi) * g).clamp(-1.0, 1.0) * half));
        lower.push(pt(x, mid - (f64::from(lo) * g).clamp(-1.0, 1.0) * half));
        trace.push(pt(x, mid - (f64::from(seg[0]) * g).clamp(-1.0, 1.0) * half));
    }
    let mut env = Path::polyline(&upper);
    for p in lower.iter().rev() {
        env = env.line_to(*p);
    }
    s.fill(
        env.close(),
        Brush::Linear {
            from: pt(r.x, mid - half),
            to: pt(r.x, mid + half),
            stops: vec![(0.0, al(tint, 0.05)), (0.5, al(tint, 0.22 + 0.2 * heat)), (1.0, al(tint, 0.05))],
        },
    );
    glow(s, &Path::polyline(&trace), mix(tint, AMBER, 0.5), 1.3, heat);
}

/// The live transfer: a filled, glowing curve, and a ball riding it at
/// the input's level (both polarities).
fn transfer(f: &Frame<'_>, s: &mut Scene, r: Rect, tint: Color) {
    well(s, r);
    let ys = f.controller.curve();
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let (hw, hh) = (r.w / 2.0 - 10.0, r.h / 2.0 - 14.0);
    for k in 1..4 {
        let x = r.x + r.w * f64::from(k) / 4.0;
        let y = r.y + r.h * f64::from(k) / 4.0;
        s.stroke(Path::new().move_to(pt(x, r.y + 4.0)).line_to(pt(x, r.y + r.h - 4.0)), Stroke::new(al(AMBER, 0.06), 1.0));
        s.stroke(Path::new().move_to(pt(r.x + 4.0, y)).line_to(pt(r.x + r.w - 4.0, y)), Stroke::new(al(AMBER, 0.06), 1.0));
    }
    s.stroke(Path::new().move_to(pt(cx - hw, cy + hh)).line_to(pt(cx + hw, cy - hh)), Stroke::new(al(AMBER, 0.14), 1.0));
    let ty = &f.theme.typography;
    s.text_in(pt(r.x + 8.0, r.y + 14.0), "TRANSFER", ty.caption_size, al(AMBER, 0.6), ty.caption.align(TextAlign::Left));
    if ys.len() < 2 {
        return;
    }
    let n = ys.len();
    let pts: Vec<Pt> = (0..n).map(|i| pt(cx - hw + 2.0 * hw * i as f64 / (n - 1) as f64, cy - f64::from(ys[i]).clamp(-1.1, 1.1) * hh)).collect();
    let mut fill = Path::new().move_to(pt(cx - hw, cy));
    for p in &pts {
        fill = fill.line_to(*p);
    }
    s.fill(
        fill.line_to(pt(cx + hw, cy)).close(),
        Brush::Linear { from: pt(cx, cy - hh), to: pt(cx, cy + hh), stops: vec![(0.0, al(tint, 0.28)), (0.5, al(tint, 0.02)), (1.0, al(tint, 0.28))] },
    );
    let heat = drive_of(f.tap(StrataTaps::LEVEL_OUT));
    glow(s, &Path::polyline(&pts), tint, 1.6, heat);
    let span = f.tap(StrataTaps::SPAN).max(1e-6);
    let level = 10f64.powf(f.tap(StrataTaps::LEVEL_IN) / 20.0);
    let u = (level / span).clamp(0.0, 1.0);
    for sgn in [1.0, -1.0] {
        let fi = (0.5 + 0.5 * sgn * u) * (n - 1) as f64;
        let i0 = (fi.floor() as usize).min(n - 2);
        let fr = fi - i0 as f64;
        let y = f64::from(ys[i0]) * (1.0 - fr) + f64::from(ys[i0 + 1]) * fr;
        let p = pt(cx - hw + 2.0 * hw * fi / (n - 1) as f64, cy - y.clamp(-1.1, 1.1) * hh);
        bloom(s, p, 16.0 + 18.0 * heat, tint, 0.4 + 0.6 * u);
        s.solid(Path::circle(p, 3.2 + 1.5 * u), HOT);
    }
}
