//! Flat controls, Ableton-dense: a dial (label over a ring lit to the
//! value, the value under it), a segmented choice, a latching button, a
//! section around a group, and a section head. One ground,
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

/// The label row over a control.
pub const LABEL_H: f64 = 13.0;
pub const BAR_H: f64 = 22.0;
/// A dial's drag: this many points sweep its range.
pub const TRAVEL: f64 = 160.0;

// ------------------------------------------------------------ dial

/// A dial's cap radius, and its cell: label over the dial, value under it.
pub const DIAL_R: f64 = 17.0;
pub const DIAL_W: f64 = 66.0;
pub const DIAL_H: f64 = LABEL_H + 3.0 + 2.0 * DIAL_R + 16.0;

/// The dial's centre in its cell `r`.
pub fn dial_centre(r: Rect) -> Pt {
    pt(r.x + r.w / 2.0, r.y + LABEL_H + 3.0 + DIAL_R)
}

/// Where a press grabs the dial in its cell `r`.
pub fn dial_hit(r: Rect) -> Rect {
    let c = dial_centre(r);
    Rect { x: c.x - DIAL_R - 6.0, y: c.y - DIAL_R - 6.0, w: 2.0 * DIAL_R + 12.0, h: 2.0 * DIAL_R + 12.0 }
}

/// The 270° sweep's angle (radians, y-down) at normalized `v`.
fn sweep(v: f64) -> f64 {
    (135.0 + 270.0 * v.clamp(0.0, 1.0)).to_radians()
}

fn arc(c: Pt, r: f64, a: f64, b: f64) -> Path {
    let n = (((b - a).abs() / 0.08).ceil() as usize).max(2);
    let pts: Vec<Pt> = (0..=n).map(|i| {
        let t = a + (b - a) * i as f64 / n as f64;
        pt(c.x + t.cos() * r, c.y + t.sin() * r)
    }).collect();
    Path::polyline(&pts)
}

/// How a dial is drawn: at rest, lit (hovered or dragged), or dimmed (the
/// selected band ignores it).
#[derive(Copy, Clone, PartialEq, Eq)]
pub enum Look {
    Rest,
    Lit,
    Dim,
}

/// A flat dial in its cell `r`: the label over it, a track ring with the
/// value lit in `color` (from zero when the range spans it), a pointer,
/// and the value under it.
pub fn draw_dial(s: &mut Scene, f: &Frame<'_>, r: Rect, bind: Bind, label: &str, color: Color, look: Look) {
    let (lit, dim) = (look == Look::Lit, look == Look::Dim);
    let ty = &f.theme.typography;
    let c = dial_centre(r);
    let fade = if dim { 0.35 } else { 1.0 };
    s.text_in(pt(c.x, r.y + 8.5), label, ty.caption_size, alpha(DIM, fade), ty.caption);
    let n = f.value(bind).clamp(0.0, 1.0);
    let zero = f.controller.param(bind.id).map_or(0.0, |p| {
        let (lo, hi) = (p.denormalize(0.0), p.denormalize(1.0));
        if lo < 0.0 && hi > 0.0 && !p.display_log() { p.normalize(0.0) } else { 0.0 }
    });
    let ring = DIAL_R - 2.0;
    s.stroke(arc(c, ring, sweep(0.0), sweep(1.0)), Stroke::new(if lit { LINE_HI } else { LINE }, 3.0));
    let (a, b) = (n.min(zero), n.max(zero));
    if b - a > 0.002 {
        s.stroke(arc(c, ring, sweep(a), sweep(b)), Stroke::new(alpha(color, 0.9 * fade), 3.0));
    }
    s.solid(Path::circle(c, DIAL_R - 6.0), RAISE);
    s.stroke(Path::circle(c, DIAL_R - 6.0), Stroke::new(if lit { LINE_HI } else { LINE }, 1.0));
    let t = sweep(n);
    let (dx, dy) = (t.cos(), t.sin());
    let inner = (DIAL_R - 6.0) * 0.25;
    let outer = DIAL_R - 6.0;
    s.stroke(
        Path::new().move_to(pt(c.x + dx * inner, c.y + dy * inner)).line_to(pt(c.x + dx * outer, c.y + dy * outer)),
        Stroke::round(alpha(if dim { DIM } else { INK }, fade), 2.0),
    );
    let text = f.controller.value_text(bind.id);
    s.text_in(pt(c.x, c.y + DIAL_R + 12.0), text, ty.value_size, alpha(INK, 0.9 * fade), ty.value);
}

/// A labelled dial: drag up to raise, double-click to reset, scroll to nudge.
pub struct Dial {
    bind: Bind,
    label: &'static str,
    color: Color,
}

impl Dial {
    pub fn node(bind: Bind, label: &'static str, color: Color) -> FaceNode {
        leaf(Dial { bind, label, color }, DIAL_W, DIAL_H)
    }
}

impl Part for Dial {
    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        let look = if f.focus.hover || f.focus.active { Look::Lit } else { Look::Rest };
        draw_dial(s, f, r, self.bind, self.label, self.color, look);
    }

    fn grabs(&self, r: Rect, _f: &Frame<'_>, out: &mut Vec<Grab>) {
        out.push(Grab { area: Area::Rect(dial_hit(r)), gesture: Gesture::Rotary { bind: self.bind, travel: TRAVEL } });
    }

    fn reads(&self) -> Reads {
        Reads::params(&[self.bind])
    }
}

/// A thin vertical rule between dial groups, `h` tall.
pub struct Rule;

impl Rule {
    pub fn node(h: f64) -> FaceNode {
        leaf(Rule, 9.0, h)
    }
}

impl Part for Rule {
    fn bake(&self, r: Rect, cx: &mut Bake<'_>) {
        fill_rect(cx.scene, Rect { x: r.x + 4.0, y: r.y + 4.0, w: 1.0, h: r.h - 8.0 }, LINE);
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
    sized_section(content, Dim::Fill(1.0))
}

/// [`section`], `width` wide.
pub fn sized_section(content: FaceNode, width: Dim) -> FaceNode {
    let ground = stave::face::measured(Ground).width(Dim::Fill(1.0)).height(Dim::Fill(1.0));
    stack(vec![ground, content.margin(12.0)]).width(width)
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
