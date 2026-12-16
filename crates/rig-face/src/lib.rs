//! The amp heads' rig face (Anvil, Halo): flat app chrome for the header
//! — the window's controls (input, views, presets, output, bypass) drawn
//! as software, not hardware, the way amp sims set a plain toolbar above
//! the rendered rig — the stage the rig stands on, and the die-cast pedal
//! enclosure. stave-face's parts are all hardware, so these live here
//! until the look settles.

use std::f64::consts::PI;
use std::string::String;

use stave::face::part::Bake;
use stave::face::{leaf, Area, Bind, Gesture, Grab, MenuList, Part, PartId, Reads};
use stave::prelude::*;

const BAR: Color = Color::rgba(0.055, 0.052, 0.058, 1.0);
const HAIR: Color = Color::rgba(1.0, 1.0, 1.0, 0.07);
const FIELD: Color = Color::rgba(0.0, 0.0, 0.0, 0.42);
const FIELD_EDGE: Color = Color::rgba(1.0, 1.0, 1.0, 0.11);
const INK: Color = Color::rgba(0.95, 0.93, 0.89, 1.0);
const SOFT: Color = Color::rgba(0.95, 0.93, 0.89, 0.52);
const DIM: Color = Color::rgba(0.95, 0.93, 0.89, 0.28);
const ACCENT: Color = Color::rgba(0.98, 0.62, 0.30, 1.0);

fn font(weight: u16, tracking: f64) -> Font {
    Font::new(Family::Sans, weight).tracking(tracking)
}

fn left(mut f: Font) -> Font {
    f.align = TextAlign::Left;
    f
}

/// A rounded rectangle.
fn rounded(x: f64, y: f64, w: f64, h: f64, r: f64) -> Path {
    Path::new()
        .move_to(pt(x + r, y))
        .line_to(pt(x + w - r, y))
        .quad_to(pt(x + w, y), pt(x + w, y + r))
        .line_to(pt(x + w, y + h - r))
        .quad_to(pt(x + w, y + h), pt(x + w - r, y + h))
        .line_to(pt(x + r, y + h))
        .quad_to(pt(x, y + h), pt(x, y + h - r))
        .line_to(pt(x, y + r))
        .quad_to(pt(x, y), pt(x + r, y))
        .close()
}

fn outline(s: &mut Scene, p: Path, c: Color, w: f64) {
    s.stroke(p, Stroke::round(c, w));
}

// ----------------------------------------------------------------- bar

/// The toolbar's ground: flat, with a hairline under it.
pub struct Bar;

impl Part for Bar {
    fn paint(&self, r: Rect, _f: &Frame<'_>, s: &mut Scene) {
        s.solid(Path::rect(pt(r.x, r.y), r.w, r.h), BAR);
        s.solid(Path::rect(pt(r.x, r.y + r.h - 1.0), r.w, 1.0), HAIR);
    }
    fn id(&self) -> Option<PartId> {
        Some(PartId::Name("bar"))
    }
}

/// The toolbar behind `content`, full width.
pub fn bar(content: FaceNode) -> FaceNode {
    stack(vec![leaf(Bar, 0.0, 0.0).width(Dim::Fill(1.0)).height(Dim::Fill(1.0)), content]).align(Align::Stretch)
}

// ---------------------------------------------------------------- stage

/// The ground the rig stands on: a dark room, lit from above.
pub struct Stage;

impl Part for Stage {
    // Baked, so the hardware baked over it stays on top.
    fn bake(&self, r: Rect, cx: &mut Bake<'_>) {
        let s = &mut cx.scene;
        s.fill(
            Path::rect(pt(r.x, r.y), r.w, r.h),
            Brush::Linear {
                from: pt(r.x, r.y),
                to: pt(r.x, r.y + r.h),
                stops: vec![(0.0, Color::rgba(0.085, 0.078, 0.074, 1.0)), (0.7, Color::rgba(0.045, 0.042, 0.040, 1.0)), (1.0, Color::rgba(0.03, 0.028, 0.027, 1.0))],
            },
        );
        s.fill(
            Path::rect(pt(r.x, r.y), r.w, r.h),
            Brush::Radial {
                centre: pt(r.x + r.w / 2.0, r.y + r.h * 0.35),
                radius: r.w * 0.55,
                stops: vec![(0.0, Color::rgba(1.0, 0.62, 0.32, 0.07)), (1.0, Color::rgba(1.0, 0.62, 0.32, 0.0))],
            },
        );
    }
    fn id(&self) -> Option<PartId> {
        Some(PartId::Name("stage"))
    }
}

/// The stage behind `content`, filling the rest of the window.
pub fn stage(content: FaceNode) -> FaceNode {
    stack(vec![leaf(Stage, 0.0, 0.0).width(Dim::Fill(1.0)).height(Dim::Fill(1.0)), content]).align(Align::Stretch)
}

/// A head standing on the stage: its own height, centred in the view
/// (the pedals set the view's height).
pub fn on_stage(head: FaceNode) -> FaceNode {
    column(vec![spacer(), head, spacer()]).align(Align::Stretch)
}

// ----------------------------------------------------------- view tabs

/// Line icons for the view tabs.
#[derive(Copy, Clone)]
pub enum Icon {
    Pedal,
    Amp,
    Cab,
}

fn icon(s: &mut Scene, i: Icon, c: Pt, col: Color) {
    let w = 1.5;
    match i {
        Icon::Pedal => {
            // A stompbox from above: two knobs across the top, the
            // footswitch low, a jack stub on each side.
            outline(s, rounded(c.x - 7.0, c.y - 9.0, 14.0, 18.0, 2.5), col, w);
            s.solid(Path::circle(pt(c.x - 3.2, c.y - 4.6), 1.6), col);
            s.solid(Path::circle(pt(c.x + 3.2, c.y - 4.6), 1.6), col);
            outline(s, Path::new().move_to(pt(c.x - 4.5, c.y - 0.5)).line_to(pt(c.x + 4.5, c.y - 0.5)), col, 1.0);
            outline(s, Path::circle(pt(c.x, c.y + 4.4), 2.2), col, w);
            outline(s, Path::new().move_to(pt(c.x - 9.5, c.y - 3.0)).line_to(pt(c.x - 7.0, c.y - 3.0)), col, w);
            outline(s, Path::new().move_to(pt(c.x + 7.0, c.y - 3.0)).line_to(pt(c.x + 9.5, c.y - 3.0)), col, w);
        }
        Icon::Amp => {
            outline(s, rounded(c.x - 10.0, c.y - 6.5, 20.0, 13.0, 2.0), col, w);
            outline(s, Path::new().move_to(pt(c.x - 10.0, c.y - 2.0)).line_to(pt(c.x + 10.0, c.y - 2.0)), col, w);
            for k in 0..4 {
                s.solid(Path::circle(pt(c.x - 6.0 + 4.0 * f64::from(k), c.y - 4.3), 0.8), col);
            }
            outline(s, Path::new().move_to(pt(c.x - 4.0, c.y - 9.0)).line_to(pt(c.x + 4.0, c.y - 9.0)), col, w);
        }
        Icon::Cab => {
            // A 4x12 from the front: the box and its four speakers.
            outline(s, rounded(c.x - 9.0, c.y - 9.0, 18.0, 18.0, 2.0), col, w);
            for (dx, dy) in [(-4.2, -4.2), (4.2, -4.2), (-4.2, 4.2), (4.2, 4.2)] {
                outline(s, Path::circle(pt(c.x + dx, c.y + dy), 2.9), col, 1.2);
                s.solid(Path::circle(pt(c.x + dx, c.y + dy), 0.9), col);
            }
        }
    }
}

/// A segmented control flipping an editor-local page set: icon and name
/// per view, the shown one raised.
pub struct ViewTabs {
    pub key: u32,
    pub views: Vec<(&'static str, Icon)>,
}

const TAB_W: f64 = 104.0;
const TAB_H: f64 = 28.0;
const TAB_PAD: f64 = 3.0;

impl ViewTabs {
    fn cell(&self, r: Rect, i: usize) -> Rect {
        Rect {
            x: r.x + TAB_PAD + i as f64 * (TAB_W + TAB_PAD),
            y: r.y + TAB_PAD,
            w: TAB_W,
            h: TAB_H,
        }
    }
}

impl Part for ViewTabs {
    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        s.solid(rounded(r.x, r.y, r.w, r.h, 8.0), Color::rgba(1.0, 1.0, 1.0, 0.045));
        outline(s, rounded(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, 8.0), HAIR, 1.0);
        let on = f.page(self.key) as usize;
        for (i, &(name, ic)) in self.views.iter().enumerate() {
            let c = self.cell(r, i);
            let lit = i == on;
            if lit {
                s.solid(rounded(c.x, c.y, c.w, c.h, 7.0), Color::rgba(1.0, 1.0, 1.0, 0.10));
                outline(s, Path::new().move_to(pt(c.x + 7.0, c.y + 0.5)).line_to(pt(c.x + c.w - 7.0, c.y + 0.5)), Color::rgba(1.0, 1.0, 1.0, 0.10), 1.0);
            }
            let col = if lit { INK } else { SOFT };
            let mid = c.y + c.h / 2.0;
            icon(s, ic, pt(c.x + 28.0, mid), col);
            s.text_in(pt(c.x + 44.0, mid + 3.4), name, 10.0, col, left(font(650, 0.18)));
        }
    }
    fn grabs(&self, r: Rect, _f: &Frame<'_>, out: &mut Vec<Grab>) {
        for i in 0..self.views.len() {
            out.push(Grab {
                area: Area::Rect(self.cell(r, i)),
                gesture: Gesture::Page { key: self.key, page: i as u32 },
            });
        }
    }
    fn id(&self) -> Option<PartId> {
        Some(PartId::Name("views"))
    }
}

// -------------------------------------------------------------- preset

/// The preset field: ‹ name ▾ ›, flat.
pub struct PresetField {
    pub width: f64,
}

const FIELD_H: f64 = 30.0;
const STEP_W: f64 = 30.0;
const FIELD_GAP: f64 = 6.0;

impl PresetField {
    fn parts(&self, r: Rect) -> (Rect, Rect, Rect) {
        let y = r.y + (r.h - FIELD_H) / 2.0;
        let prev = Rect { x: r.x, y, w: STEP_W, h: FIELD_H };
        let win = Rect { x: r.x + STEP_W + FIELD_GAP, y, w: self.width, h: FIELD_H };
        let next = Rect { x: win.x + win.w + FIELD_GAP, y, w: STEP_W, h: FIELD_H };
        (prev, win, next)
    }
}

fn chevron(s: &mut Scene, c: Pt, dir: f64, col: Color) {
    let p = Path::new().move_to(pt(c.x + 2.5 * dir, c.y - 5.0)).line_to(pt(c.x - 2.5 * dir, c.y)).line_to(pt(c.x + 2.5 * dir, c.y + 5.0));
    outline(s, p, col, 1.6);
}

impl Part for PresetField {
    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        let (prev, win, next) = self.parts(r);
        for b in [prev, win, next] {
            s.solid(rounded(b.x, b.y, b.w, b.h, 8.0), FIELD);
            outline(s, rounded(b.x + 0.5, b.y + 0.5, b.w - 1.0, b.h - 1.0, 8.0), FIELD_EDGE, 1.0);
        }
        let hot = f.focus.hover || f.focus.active;
        chevron(s, pt(prev.x + prev.w / 2.0, prev.y + prev.h / 2.0), 1.0, if hot { INK } else { SOFT });
        chevron(s, pt(next.x + next.w / 2.0, next.y + next.h / 2.0), -1.0, if hot { INK } else { SOFT });
        let presets = f.controller.presets();
        let name = match f.controller.preset() {
            Some(i) => presets.get(i).map(|p| String::from(p.name)).unwrap_or_default(),
            None => String::from("Init"),
        };
        let mid = win.y + win.h / 2.0;
        s.text_in(pt(win.x + win.w / 2.0, mid + 4.0), name.to_uppercase(), 11.5, INK, font(600, 0.12));
        // The dropdown caret.
        let cx = win.x + win.w - 15.0;
        outline(s, Path::new().move_to(pt(cx - 4.0, mid - 2.0)).line_to(pt(cx, mid + 2.0)).line_to(pt(cx + 4.0, mid - 2.0)), SOFT, 1.5);
    }
    fn grabs(&self, r: Rect, _f: &Frame<'_>, out: &mut Vec<Grab>) {
        let (prev, win, next) = self.parts(r);
        out.extend([
            Grab { area: Area::Rect(win), gesture: Gesture::Menu { list: MenuList::Presets, anchor: win } },
            Grab { area: Area::Rect(prev), gesture: Gesture::Preset { delta: -1 } },
            Grab { area: Area::Rect(next), gesture: Gesture::Preset { delta: 1 } },
        ]);
    }
    fn id(&self) -> Option<PartId> {
        Some(PartId::Name("presets"))
    }
}

// ---------------------------------------------------------------- ring

/// A flat ring knob: label over it, value under it.
pub struct Ring {
    pub bind: Bind,
    pub label: &'static str,
}

const RING_R: f64 = 14.0;
const RING_W: f64 = 64.0;
const RING_H: f64 = 68.0;

fn ring_angle(v: f64) -> f64 {
    PI * 0.75 + v * PI * 1.5
}

/// The ring's arc from `v0` to `v1` of travel, as a polyline (the
/// travel crosses 0°, which an arc segment would take the short way).
fn travel(c: Pt, r: f64, v0: f64, v1: f64) -> Path {
    let n = (((v1 - v0) * 96.0).ceil() as usize).max(2);
    let pts: Vec<Pt> = (0..=n)
        .map(|i| {
            let a = ring_angle(v0 + (v1 - v0) * i as f64 / n as f64);
            pt(c.x + a.cos() * r, c.y + a.sin() * r)
        })
        .collect();
    Path::polyline(&pts)
}

impl Ring {
    fn centre(r: Rect) -> Pt {
        pt(r.x + r.w / 2.0, r.y + 14.0 + RING_R + 4.0)
    }
}

impl Part for Ring {
    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        let c = Ring::centre(r);
        let v = f.value(self.bind);
        let hot = f.focus.hover || f.focus.active;
        s.text_in(pt(c.x, r.y + 8.0), self.label, 9.0, INK, font(650, 0.16));
        // Track, then the travelled arc.
        s.stroke(travel(c, RING_R + 4.0, 0.0, 1.0), Stroke::round(Color::rgba(1.0, 1.0, 1.0, 0.2), 2.5));
        if v > 0.001 {
            s.stroke(travel(c, RING_R + 4.0, 0.0, v), Stroke::round(if hot { ACCENT } else { INK }, 2.5));
        }
        // The knob: a dark disc with a lit edge and a pointer.
        s.fill(
            Path::circle(c, RING_R - 1.0),
            Brush::Linear {
                from: pt(c.x, c.y - RING_R),
                to: pt(c.x, c.y + RING_R),
                stops: vec![(0.0, Color::rgba(0.22, 0.21, 0.23, 1.0)), (1.0, Color::rgba(0.07, 0.07, 0.08, 1.0))],
            },
        );
        outline(s, Path::circle(c, RING_R - 1.0), Color::rgba(1.0, 1.0, 1.0, 0.10), 1.0);
        let a = ring_angle(v);
        let (ca, sa) = (a.cos(), a.sin());
        outline(s, Path::new().move_to(pt(c.x + ca * 5.0, c.y + sa * 5.0)).line_to(pt(c.x + ca * (RING_R - 5.0), c.y + sa * (RING_R - 5.0))), INK, 2.0);
        s.text_in(pt(c.x, r.y + r.h - 2.0), f.controller.value_text(self.bind.id), 9.0, if hot { ACCENT } else { SOFT }, font(500, 0.04));
    }
    fn grabs(&self, r: Rect, _f: &Frame<'_>, out: &mut Vec<Grab>) {
        out.push(Grab {
            area: Area::Circle { c: Ring::centre(r), r: RING_R + 8.0 },
            gesture: Gesture::Rotary { bind: self.bind, travel: 220.0 },
        });
    }
    fn reads(&self) -> Reads {
        Reads::params(&[self.bind])
    }
}

// --------------------------------------------------------------- power

/// Bypass as a power button: lit while the plugin runs.
pub struct Power {
    pub bind: Bind,
}

const POWER: f64 = 30.0;

impl Part for Power {
    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        let running = f.value(self.bind) < 0.5;
        let c = pt(r.x + r.w / 2.0, r.y + r.h / 2.0);
        s.solid(rounded(r.x, r.y, r.w, r.h, 9.0), FIELD);
        outline(s, rounded(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0, 9.0), FIELD_EDGE, 1.0);
        let col = if running { ACCENT } else { DIM };
        s.stroke(Path::arc(c, 6.0, -PI * 0.5 + 0.7, PI * 1.5 - 0.7, false), Stroke::round(col, 1.6));
        outline(s, Path::new().move_to(pt(c.x, c.y - 7.5)).line_to(pt(c.x, c.y - 1.5)), col, 1.6);
    }
    fn grabs(&self, r: Rect, _f: &Frame<'_>, out: &mut Vec<Grab>) {
        out.push(Grab { area: Area::Rect(r), gesture: Gesture::Latch { bind: self.bind } });
    }
    fn reads(&self) -> Reads {
        Reads::params(&[self.bind])
    }
}

// --------------------------------------------------------------- nodes

pub fn view_tabs(key: u32, views: Vec<(&'static str, Icon)>) -> FaceNode {
    let n = views.len() as f64;
    leaf(ViewTabs { key, views }, n * TAB_W + (n + 1.0) * TAB_PAD, TAB_H + 2.0 * TAB_PAD)
}
pub fn preset_field(width: f64) -> FaceNode {
    leaf(PresetField { width }, width + 2.0 * (STEP_W + FIELD_GAP), FIELD_H)
}
pub fn ring(bind: Bind, label: &'static str) -> FaceNode {
    leaf(Ring { bind, label }, RING_W, RING_H)
}
pub fn power(bind: Bind) -> FaceNode {
    leaf(Power { bind }, POWER, POWER)
}

// -------------------------------------------------------------- pedals

/// A pedal's enclosure, baked under its controls: a painted die-cast
/// case with a lit top edge, a darker wall and four screws.
pub struct Enclosure {
    pub paint: (f64, f64, f64),
}

const CASE_R: f64 = 14.0;

impl Part for Enclosure {
    fn bake(&self, r: Rect, cx: &mut Bake<'_>) {
        let s = &mut cx.scene;
        let (cr, cg, cb) = self.paint;
        let shade = |k: f64, a: f64| Color::rgba(cr * k, cg * k, cb * k, a);
        // Contact shadow, then the wall, then the face.
        s.fill(
            rounded(r.x - 6.0, r.y + 10.0, r.w + 12.0, r.h + 4.0, CASE_R + 6.0),
            Brush::Radial { centre: pt(r.x + r.w / 2.0, r.y + r.h * 0.6), radius: r.h * 0.75, stops: vec![(0.0, Color::rgba(0.0, 0.0, 0.0, 0.55)), (1.0, Color::rgba(0.0, 0.0, 0.0, 0.0))] },
        );
        s.solid(rounded(r.x, r.y + 6.0, r.w, r.h - 6.0, CASE_R), shade(0.45, 1.0));
        s.fill(
            rounded(r.x, r.y, r.w, r.h - 8.0, CASE_R),
            Brush::Linear { from: pt(r.x, r.y), to: pt(r.x + r.w * 0.35, r.y + r.h), stops: vec![(0.0, shade(1.18, 1.0)), (0.55, shade(1.0, 1.0)), (1.0, shade(0.78, 1.0))] },
        );
        // A soft sheen across the top, and the lit rim.
        s.fill(
            rounded(r.x, r.y, r.w, r.h * 0.35, CASE_R),
            Brush::Linear { from: pt(r.x, r.y), to: pt(r.x, r.y + r.h * 0.35), stops: vec![(0.0, Color::rgba(1.0, 1.0, 1.0, 0.10)), (1.0, Color::rgba(1.0, 1.0, 1.0, 0.0))] },
        );
        outline(s, rounded(r.x + 0.75, r.y + 0.75, r.w - 1.5, r.h - 9.5, CASE_R - 0.75), Color::rgba(1.0, 1.0, 1.0, 0.16), 1.5);
        for (x, y) in [(r.x + 14.0, r.y + 14.0), (r.x + r.w - 14.0, r.y + 14.0), (r.x + 14.0, r.y + r.h - 22.0), (r.x + r.w - 14.0, r.y + r.h - 22.0)] {
            s.fill(Path::circle(pt(x, y), 4.2), Brush::Radial { centre: pt(x - 1.2, y - 1.4), radius: 5.0, stops: vec![(0.0, Color::rgba(0.95, 0.95, 0.93, 1.0)), (1.0, Color::rgba(0.35, 0.35, 0.36, 1.0))] });
            outline(s, Path::new().move_to(pt(x - 2.6, y + 1.2)).line_to(pt(x + 2.6, y - 1.2)), Color::rgba(0.1, 0.1, 0.1, 0.8), 1.0);
        }
    }
    fn id(&self) -> Option<PartId> {
        Some(PartId::Name("enclosure"))
    }
}

/// A pedal's printed name and line, centred.
pub struct PedalName {
    pub name: &'static str,
    pub line: &'static str,
    pub ink: Color,
}

impl Part for PedalName {
    fn bake(&self, r: Rect, cx: &mut Bake<'_>) {
        let s = &mut cx.scene;
        let mid = r.x + r.w / 2.0;
        s.text_in(pt(mid, r.y + 26.0), self.name, 26.0, self.ink, font(750, 0.3));
        let soft = Color::rgba(self.ink.r, self.ink.g, self.ink.b, 0.62);
        s.text_in(pt(mid, r.y + 46.0), self.line, 8.5, soft, font(650, 0.26));
    }
    fn id(&self) -> Option<PartId> {
        Some(PartId::Name("pedal name"))
    }
}

pub const PEDAL_W: f64 = 280.0;
pub const PEDAL_H: f64 = 420.0;
/// Every pedal's control area is this tall, so names line up.
const CONTROLS_H: f64 = 196.0;

/// A pedal: `controls` across the top, the name in the middle, the
/// footswitch at the bottom, on a case painted `paint`.
pub fn pedal(paint: (f64, f64, f64), name: &'static str, line: &'static str, ink: Color, controls: FaceNode, foot: FaceNode) -> FaceNode {
    stack(vec![
        leaf(Enclosure { paint }, PEDAL_W, PEDAL_H),
        column(vec![controls.height(Dim::Px(CONTROLS_H)), spacer(), leaf(PedalName { name, line, ink }, PEDAL_W - 40.0, 56.0), spacer(), foot])
            .align(Align::Center)
            .width(Dim::Px(PEDAL_W))
            .height(Dim::Px(PEDAL_H - 8.0))
            .pad(26.0),
    ])
    .align(Align::Start)
}
