//! The controls, flat: a big dial (a ring that fills in its colour, the
//! value large in the middle, its name and what it does under it), a
//! value bar (label over a bar that fills to the value), a latching
//! button, and a section ground. One ground, hairlines, colour only
//! where it means something.

use stave::face::part::Bake;
use stave::face::{leaf, Area, Gesture, Grab, Part};
use stave::prelude::*;

use super::{alpha, fill_rect, frame_rect, DIM, GROUND, INK, LINE, LINE_HI, PANEL, RAISE, WELL};

// ------------------------------------------------------------ the dial

pub const DIAL_W: f64 = 176.0;
pub const DIAL_H: f64 = 214.0;
const RING_R: f64 = 58.0;
const RING_W: f64 = 11.0;
/// The ring's sweep: 270°, open at the bottom.
const SWEEP: f64 = 1.5 * core::f64::consts::PI;
/// A drag of this many points sweeps a dial's range.
const DIAL_TRAVEL: f64 = 220.0;

/// The point on a ring of radius `r` about `c` at share `t` of the sweep
/// (0 lower left, 1 lower right, clockwise over the top).
fn on_ring(c: Pt, r: f64, t: f64) -> Pt {
    let a = 0.75 * core::f64::consts::PI + t * SWEEP;
    pt(c.x + r * a.cos(), c.y + r * a.sin())
}

fn ring(c: Pt, r: f64, from: f64, to: f64) -> Path {
    let (a, b) = (from.min(to), from.max(to));
    let n = ((b - a) * 96.0).ceil().max(2.0) as usize;
    let pts: Vec<Pt> = (0..=n).map(|i| on_ring(c, r, a + (b - a) * i as f64 / n as f64)).collect();
    Path::polyline(&pts)
}

/// A big dial: drag up or right to raise, double-click to reset.
/// Bipolar ranges fill from the top.
pub struct Dial {
    bind: Bind,
    name: &'static str,
    note: &'static str,
    color: Color,
}

impl Dial {
    pub fn node(bind: Bind, name: &'static str, note: &'static str, color: Color) -> FaceNode {
        leaf(Dial { bind, name, note, color }, DIAL_W, DIAL_H)
    }

    fn centre(r: Rect) -> Pt {
        pt(r.x + r.w / 2.0, r.y + 12.0 + RING_R + RING_W)
    }
}

impl Part for Dial {
    fn bake(&self, r: Rect, cx: &mut Bake<'_>) {
        let c = Self::centre(r);
        cx.scene.stroke(ring(c, RING_R, 0.0, 1.0), Stroke::round(WELL, RING_W + 4.0));
        cx.scene.stroke(ring(c, RING_R, 0.0, 1.0), Stroke::round(RAISE, RING_W));
        let y = c.y + RING_R + RING_W + 24.0;
        cx.scene.text_in(pt(c.x, y), self.name, 17.0, INK, Font::new(Family::Sans, 800).tracking(0.12));
        cx.scene.text_in(pt(c.x, y + 20.0), self.note, 12.5, DIM, Font::new(Family::Sans, 500));
    }

    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        let c = Self::centre(r);
        let n = f.value(self.bind).clamp(0.0, 1.0);
        let zero = f.controller.param(self.bind.id).map_or(0.0, |p| {
            let (lo, hi) = (p.denormalize(0.0), p.denormalize(1.0));
            if lo < 0.0 && hi > 0.0 && !p.display_log() {
                p.normalize(0.0)
            } else {
                0.0
            }
        });
        let lit = f.focus.hover || f.focus.active;
        if (n - zero).abs() > 1e-4 {
            s.stroke(ring(c, RING_R, zero, n), Stroke::round(alpha(self.color, 0.18), RING_W + 10.0));
            s.stroke(ring(c, RING_R, zero, n), Stroke::round(self.color, RING_W));
        }
        let tip = on_ring(c, RING_R, n);
        s.solid(Path::circle(tip, RING_W * 0.5 + 3.0), if lit { INK } else { alpha(INK, 0.85) });
        let text = f.controller.value_text(self.bind.id);
        s.text_in(pt(c.x, c.y + 10.0), text, 27.0, INK, Font::new(Family::Mono, 600));
    }

    fn grabs(&self, r: Rect, _f: &Frame<'_>, out: &mut Vec<Grab>) {
        let c = Self::centre(r);
        let e = RING_R + RING_W;
        let area = Rect { x: c.x - e, y: c.y - e, w: 2.0 * e, h: 2.0 * e };
        out.push(Grab { area: Area::Rect(area), gesture: Gesture::Rotary { bind: self.bind, travel: DIAL_TRAVEL } });
    }

    fn reads(&self) -> Reads {
        Reads::params(&[self.bind])
    }
}

// ------------------------------------------------------------ value bar

pub const LABEL_H: f64 = 16.0;
pub const BAR_H: f64 = 28.0;
/// A value bar's drag: this many points sweep its range.
pub const TRAVEL: f64 = 180.0;

fn draw_label(s: &mut Scene, r: Rect, label: &str) {
    s.text_in(pt(r.x + 1.0, r.y + 10.0), label, 11.5, DIM, Font::new(Family::Sans, 700).tracking(0.1).align(TextAlign::Left));
}

/// A value bar in `bar`: the fill (from zero when the range spans it),
/// the position line, the frame (brighter when `lit`) and the value.
fn draw_bar(s: &mut Scene, f: &Frame<'_>, bar: Rect, bind: Bind, color: Color, lit: bool) {
    fill_rect(s, bar, WELL);
    let n = f.value(bind).clamp(0.0, 1.0);
    let zero = f.controller.param(bind.id).map_or(0.0, |p| {
        let (lo, hi) = (p.denormalize(0.0), p.denormalize(1.0));
        if lo < 0.0 && hi > 0.0 && !p.display_log() {
            p.normalize(0.0)
        } else {
            0.0
        }
    });
    let (a, b) = (n.min(zero), n.max(zero));
    fill_rect(s, Rect { x: bar.x + a * bar.w, y: bar.y, w: (b - a) * bar.w, h: bar.h }, alpha(color, 0.24));
    s.solid(Path::rect(pt(bar.x + n * bar.w - 1.0, bar.y), 2.0, bar.h), alpha(color, 0.9));
    frame_rect(s, bar, if lit { LINE_HI } else { LINE });
    let text = f.controller.value_text(bind.id);
    s.text_in(pt(bar.x + bar.w / 2.0, bar.y + bar.h / 2.0 + 4.5), text, 13.0, INK, Font::new(Family::Mono, 600));
}

/// A whole value control (label and bar) in `r`, for a part that draws
/// one inside itself.
pub fn draw_value(s: &mut Scene, f: &Frame<'_>, r: Rect, bind: Bind, label: &str, color: Color, lit: bool) {
    draw_label(s, r, label);
    draw_bar(s, f, Rect { x: r.x, y: r.y + LABEL_H, w: r.w, h: BAR_H }, bind, color, lit);
}

/// A labelled bar: drag (up or right) to change, double-click to reset.
pub struct Value {
    bind: Bind,
    label: &'static str,
    color: Color,
}

impl Value {
    pub fn node(bind: Bind, label: &'static str, color: Color, w: f64) -> FaceNode {
        leaf(Value { bind, label, color }, w, LABEL_H + BAR_H)
    }

    fn bar(r: Rect) -> Rect {
        Rect { x: r.x, y: r.y + LABEL_H, w: r.w, h: BAR_H }
    }
}

impl Part for Value {
    fn bake(&self, r: Rect, cx: &mut Bake<'_>) {
        draw_label(cx.scene, r, self.label);
    }

    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        draw_bar(s, f, Self::bar(r), self.bind, self.color, f.focus.hover || f.focus.active);
    }

    fn grabs(&self, r: Rect, _f: &Frame<'_>, out: &mut Vec<Grab>) {
        out.push(Grab { area: Area::Rect(Self::bar(r)), gesture: Gesture::Rotary { bind: self.bind, travel: TRAVEL } });
    }

    fn reads(&self) -> Reads {
        Reads::params(&[self.bind])
    }
}

// ------------------------------------------------------------ button

/// A latching button: lit in its colour while on, with a label over it
/// like a value bar's.
pub struct Button {
    bind: Bind,
    label: &'static str,
    off: &'static str,
    on: &'static str,
    color: Color,
}

impl Button {
    pub fn node(bind: Bind, label: &'static str, off: &'static str, on: &'static str, color: Color, w: f64) -> FaceNode {
        leaf(Button { bind, label, off, on, color }, w, LABEL_H + BAR_H)
    }

    fn face(r: Rect) -> Rect {
        Rect { x: r.x, y: r.y + LABEL_H, w: r.w, h: BAR_H }
    }
}

impl Part for Button {
    fn bake(&self, r: Rect, cx: &mut Bake<'_>) {
        cx.scene.text_in(pt(r.x + 1.0, r.y + 10.0), self.label, 11.5, DIM, Font::new(Family::Sans, 700).tracking(0.1).align(TextAlign::Left));
    }

    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        let b = Self::face(r);
        let on = f.value(self.bind) >= 0.5;
        fill_rect(s, b, if on { self.color } else { RAISE });
        if !on {
            frame_rect(s, b, if f.focus.hover || f.focus.active { LINE_HI } else { LINE });
        }
        let text = if on { self.on } else { self.off };
        s.text_in(pt(b.x + b.w / 2.0, b.y + b.h / 2.0 + 4.5), text, 12.5, if on { GROUND } else { INK }, Font::new(Family::Sans, 800).tracking(0.1));
    }

    fn grabs(&self, r: Rect, _f: &Frame<'_>, out: &mut Vec<Grab>) {
        out.push(Grab { area: Area::Rect(Self::face(r)), gesture: Gesture::Latch { bind: self.bind } });
    }

    fn reads(&self) -> Reads {
        Reads::params(&[self.bind])
    }
}

// ------------------------------------------------------------ sections

/// A section's flat ground.
struct Ground;

impl Part for Ground {
    fn bake(&self, r: Rect, cx: &mut Bake<'_>) {
        fill_rect(cx.scene, r, PANEL);
        frame_rect(cx.scene, r, LINE);
    }
}

/// `content` on a flat ground with a margin.
pub fn section(content: FaceNode) -> FaceNode {
    let ground = stave::face::measured(Ground).width(Dim::Fill(1.0)).height(Dim::Fill(1.0));
    stack(vec![ground, content.margin(14.0)]).width(Dim::Fill(1.0))
}
