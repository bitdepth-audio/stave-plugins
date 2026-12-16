//! Flat controls, Ableton-dense: a value bar (label over a bar that
//! fills to the value and prints it), a segmented choice, a latching
//! button, a section around a group, and a section head. One ground,
//! hairlines, and colour only where it means something.

use stave::face::part::Bake;
use stave::face::{leaf, Area, Gesture, Grab, Part};
use stave::prelude::*;

// ------------------------------------------------------------ palette

pub const GROUND: Color = rgb(0x08, 0x0B, 0x12);
pub const PANEL: Color = rgb(0x0E, 0x13, 0x1D);
pub const RAISE: Color = rgb(0x15, 0x1B, 0x28);
pub const WELL: Color = rgb(0x07, 0x0A, 0x10);
pub const LINE: Color = rgb(0x22, 0x2A, 0x3B);
pub const LINE_HI: Color = rgb(0x3A, 0x47, 0x63);
pub const INK: Color = rgb(0xCF, 0xD6, 0xE4);
pub const DIM: Color = rgb(0x6C, 0x76, 0x90);
pub const TEAL: Color = rgb(0x37, 0xE3, 0xCF);
pub const AMBER: Color = rgb(0xFF, 0xB5, 0x47);
pub const PINK: Color = rgb(0xFF, 0x4F, 0x9A);
pub const VIOLET: Color = rgb(0x9D, 0x82, 0xFF);

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::rgba(r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0, 1.0)
}

pub fn alpha(c: Color, a: f64) -> Color {
    Color::rgba(c.r, c.g, c.b, a)
}

pub fn fill_rect(s: &mut Scene, r: Rect, c: Color) {
    s.solid(Path::rect(pt(r.x, r.y), r.w, r.h), c);
}

pub fn frame_rect(s: &mut Scene, r: Rect, c: Color) {
    s.stroke(Path::rect(pt(r.x + 0.5, r.y + 0.5), r.w - 1.0, r.h - 1.0), Stroke::new(c, 1.0));
}

/// Small caps label font, left-aligned.
fn label_font(th: &Theme) -> Font {
    th.typography.caption.align(TextAlign::Left)
}

/// The value a control reads, as its parameter shows it.
fn plain(f: &Frame<'_>, b: Bind) -> f64 {
    f.controller.param(b.id).map_or(0.0, |p| p.value())
}

// ------------------------------------------------------------ value bar

/// The label row over a bar.
pub const LABEL_H: f64 = 13.0;
pub const BAR_H: f64 = 22.0;
/// A value bar's drag: this many points sweep its range.
pub const TRAVEL: f64 = 160.0;

/// A value bar's label, over `r` (the whole control).
pub fn draw_label(s: &mut Scene, th: &Theme, r: Rect, label: &str, color: Color) {
    s.text_in(pt(r.x + 1.0, r.y + 8.5), label, th.typography.caption_size, color, label_font(th));
}

/// A value bar in `bar`: the fill (from zero when the range spans it),
/// the position line, the frame (brighter when `lit`) and the value.
pub fn draw_bar(s: &mut Scene, f: &Frame<'_>, bar: Rect, bind: Bind, color: Color, lit: bool) {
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
    let ty = &f.theme.typography;
    let text = f.controller.value_text(bind.id);
    s.text_in(pt(bar.x + bar.w / 2.0, bar.y + bar.h / 2.0 + 3.5), text, ty.value_size, INK, ty.value);
}

/// A labelled bar: drag (up or right) to change, double-click to reset,
/// scroll to nudge. Bipolar ranges fill from zero.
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
        draw_label(cx.scene, cx.theme, r, self.label, DIM);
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

// ------------------------------------------------------------ segmented

/// One of a few options, side by side; the chosen one lit amber.
pub struct Choice {
    bind: Bind,
    label: Option<&'static str>,
    options: &'static [&'static str],
}

impl Choice {
    pub fn node(bind: Bind, label: Option<&'static str>, options: &'static [&'static str], w: f64) -> FaceNode {
        let h = if label.is_some() { LABEL_H + BAR_H } else { BAR_H };
        leaf(Choice { bind, label, options }, w, h)
    }

    fn cell(&self, r: Rect, i: usize) -> Rect {
        let top = if self.label.is_some() { LABEL_H } else { 0.0 };
        let w = r.w / self.options.len() as f64;
        Rect { x: r.x + w * i as f64, y: r.y + top, w, h: BAR_H }
    }
}

impl Part for Choice {
    fn bake(&self, r: Rect, cx: &mut Bake<'_>) {
        let th = cx.theme;
        let s = &mut *cx.scene;
        if let Some(l) = self.label {
            s.text_in(pt(r.x + 1.0, r.y + 8.5), l, th.typography.caption_size, DIM, label_font(th));
        }
    }

    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        let n = self.options.len() as u32;
        let at = stave::face::step_of(f.value(self.bind), n) as usize;
        let ty = &f.theme.typography;
        for (i, name) in self.options.iter().enumerate() {
            let c = self.cell(r, i);
            let on = i == at;
            fill_rect(s, Rect { x: c.x + 0.5, y: c.y, w: c.w - 1.0, h: c.h }, if on { AMBER } else { WELL });
            s.text_in(pt(c.x + c.w / 2.0, c.y + c.h / 2.0 + 3.0), *name, ty.caption_size + 0.5, if on { GROUND } else { DIM }, ty.caption);
        }
        frame_rect(s, Rect { x: r.x, y: self.cell(r, 0).y, w: r.w, h: BAR_H }, LINE);
    }

    fn grabs(&self, r: Rect, _f: &Frame<'_>, out: &mut Vec<Grab>) {
        for i in 0..self.options.len() {
            out.push(Grab { area: Area::Rect(self.cell(r, i)), gesture: Gesture::Choose { bind: self.bind, step: i as u32 } });
        }
    }

    fn reads(&self) -> Reads {
        Reads::params(&[self.bind])
    }
}

// ------------------------------------------------------------ button

/// A latching button: lit in its colour while on. Its text can change
/// with the state (`OFF` / `ON`).
pub struct Button {
    bind: Bind,
    off: &'static str,
    on: &'static str,
    /// Lit while on (None: an action that never lights, like DELETE).
    color: Option<Color>,
}

impl Button {
    pub fn node(bind: Bind, off: &'static str, on: &'static str, color: Color, w: f64) -> FaceNode {
        leaf(Button { bind, off, on, color: Some(color) }, w, BAR_H)
    }

    /// A button that only names what a click does.
    pub fn action(bind: Bind, off: &'static str, on: &'static str, w: f64) -> FaceNode {
        leaf(Button { bind, off, on, color: None }, w, BAR_H)
    }
}

impl Part for Button {
    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        let on = f.value(self.bind) >= 0.5;
        let lamp = self.color.filter(|_| on);
        fill_rect(s, r, lamp.unwrap_or(RAISE));
        let lit = f.focus.hover || f.focus.active;
        if lamp.is_none() {
            frame_rect(s, r, if lit { LINE_HI } else { LINE });
        }
        let ty = &f.theme.typography;
        let text = if on { self.on } else { self.off };
        s.text_in(pt(r.x + r.w / 2.0, r.y + r.h / 2.0 + 3.0), text, ty.caption_size + 0.5, if lamp.is_some() { GROUND } else { INK }, ty.caption);
    }

    fn grabs(&self, r: Rect, _f: &Frame<'_>, out: &mut Vec<Grab>) {
        out.push(Grab { area: Area::Rect(r), gesture: Gesture::Latch { bind: self.bind } });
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
    stack(vec![ground, content.margin(12.0)]).width(Dim::Fill(1.0))
}

/// A section's head: its name, and a note after it, in the head's colour.
pub struct Head {
    title: &'static str,
    note: &'static str,
    color: Color,
}

impl Head {
    pub fn node(title: &'static str, note: &'static str, color: Color, w: f64) -> FaceNode {
        leaf(Head { title, note, color }, w, BAR_H)
    }
}

impl Part for Head {
    fn bake(&self, r: Rect, cx: &mut Bake<'_>) {
        let th = cx.theme;
        let ty = &th.typography;
        let y = r.y + r.h / 2.0 + 3.5;
        cx.scene.text_in(pt(r.x, y), self.title, ty.legend_size + 1.0, self.color, ty.legend.align(TextAlign::Left));
        let x = r.x + 9.0 * self.title.len() as f64 + 10.0;
        cx.scene.text_in(pt(x, y), self.note, ty.caption_size + 0.5, DIM, label_font(th));
    }
}

/// A band's head: its number in its colour, and whether the slot is in use.
pub struct BandHead {
    used: Bind,
    title: &'static str,
    color: Color,
}

impl BandHead {
    pub fn node(used: Bind, title: &'static str, color: Color, w: f64) -> FaceNode {
        leaf(BandHead { used, title, color }, w, BAR_H)
    }
}

impl Part for BandHead {
    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        let ty = &f.theme.typography;
        let y = r.y + r.h / 2.0;
        s.solid(Path::circle(pt(r.x + 5.0, y), 4.5), self.color);
        s.text_in(pt(r.x + 16.0, y + 3.5), self.title, ty.legend_size + 1.0, INK, ty.legend.align(TextAlign::Left));
        let note = if plain(f, self.used) >= 0.5 { "" } else { "EMPTY SLOT · ADD IT WITH +" };
        s.text_in(pt(r.x + 76.0, y + 3.0), note, ty.caption_size, DIM, label_font(f.theme));
    }

    fn reads(&self) -> Reads {
        Reads::params(&[self.used])
    }

    /// Only a readout: the bar's add and delete own the USED flag.
    fn id(&self) -> Option<stave::face::PartId> {
        None
    }
}
