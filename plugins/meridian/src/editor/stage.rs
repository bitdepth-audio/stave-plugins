//! The stage — the main view, usable by anyone. On top, where the sound
//! is and how big, in plain words. Under it two speakers, and the sound
//! as a big glowing bar on a track between them:
//! * drag the bar's middle to move it (PAN);
//! * pull either white end to stretch it, both ends together (WIDTH);
//!   pulling past a speaker goes over 100%, shown as a pink spill;
//! * press the empty track and the sound jumps there (and follows);
//! * double-click the middle to centre it, an end to make it normal;
//! * the wheel above or below the track, or on an end, changes the size.
//!
//! The speakers pulse with the output levels. Under the stage, two plain
//! sliders (PAN, WIDTH: click anywhere on one to set it), then big
//! buttons: Left / Middle / Right, Tiny / Normal / Huge, Start over.
//!
//! The face runtime has no "set this value" button for a continuous
//! parameter, so the big buttons are pads whose mapping area is so large
//! that every point of the button reads the same value: one axis the
//! button's target, the other the value it holds. "Start over" is a
//! preset step that always lands on preset 0 (INIT).

use stave::face::{leaf, Area, Gesture, Grab, Part};
use stave::prelude::*;

use super::{alpha, plain, sans, AMBER, DIM, INK, LINE, PINK, RAISE, TEAL, VIOLET, WELL};
use crate::params::MeridianParams;
use crate::MeridianTaps;

pub(super) const W: f64 = 960.0;
pub(super) const H: f64 = 488.0;
/// The readout band on top, the stage under it, the two plain sliders
/// (pan, width) under that, then the buttons.
const SAY_H: f64 = 80.0;
const STAGE_H: f64 = 250.0;
const SLIDERS_TOP: f64 = SAY_H + STAGE_H + 12.0;
const SLIDERS_H: f64 = 64.0;
const SLIDER_TRACK: f64 = 22.0;
const QUICK_TOP: f64 = SLIDERS_TOP + SLIDERS_H + 12.0;
const QUICK_H: f64 = 56.0;
const SPEAKER: f64 = 92.0;
const BAR: f64 = 56.0;
const HANDLE_R: f64 = 18.0;
/// The handles never come closer than this to the bar's middle, so the
/// middle can always be grabbed.
const SEP: f64 = 38.0;
/// A vertical drag over the air of this many points sweeps the width.
const AIR_TRAVEL: f64 = 200.0;
/// "Huge".
const HUGE: f64 = 1.6;

struct Stage {
    pan: Bind,
    width: Bind,
    mode: Bind,
    swap: Bind,
    mono_check: Bind,
    bypass: Bind,
}

pub(super) fn node(p: &MeridianParams) -> FaceNode {
    let stage = Stage {
        pan: p.pan.bind(),
        width: p.width.bind(),
        mode: p.mode.bind(),
        swap: p.swap.bind(),
        mono_check: p.mono_check.bind(),
        bypass: p.bypass.bind(),
    };
    leaf(stage, W, H).id("stage")
}

/// Where everything sits for the part's rect `r`.
#[derive(Copy, Clone)]
struct Geo {
    r: Rect,
    cx: f64,
    half: f64,
    top: f64,
    ty: f64,
}

impl Geo {
    fn of(r: Rect) -> Self {
        let top = r.y + SAY_H;
        Geo { r, cx: r.x + r.w / 2.0, half: r.w / 2.0 - SPEAKER - 70.0, top, ty: top + STAGE_H * 0.5 }
    }

    fn x_of(&self, p: f64) -> f64 {
        self.cx + p * self.half
    }

    /// The bar's true ends, and where its two handles sit.
    fn bar(&self, pan: f64, width: f64) -> (f64, f64, f64, f64) {
        let span = width.min(1.0);
        let (a, b) = (self.x_of((pan - span).max(-1.0)), self.x_of((pan + span).min(1.0)));
        let mid = self.x_of(pan);
        (a, b, a.min(mid - SEP), b.max(mid + SEP))
    }

    fn track(&self) -> Rect {
        Rect { x: self.x_of(-1.0), y: self.ty - BAR / 2.0 - 6.0, w: 2.0 * self.half, h: BAR + 12.0 }
    }

    fn air(&self, above: bool) -> Rect {
        let (x, w) = (self.x_of(-1.0) - 40.0, 2.0 * self.half + 80.0);
        if above {
            let y = self.top + 4.0;
            Rect { x, y, w, h: self.ty - BAR / 2.0 - 12.0 - y }
        } else {
            let y = self.ty + BAR / 2.0 + 12.0;
            Rect { x, y, w, h: self.top + STAGE_H - 4.0 - y }
        }
    }

    /// The two plain sliders: PAN on the left, WIDTH on the right. Each
    /// is (label row y, track rect).
    fn sliders(&self) -> [Rect; 2] {
        const GAP: f64 = 40.0;
        let w = (self.r.w - 32.0 - GAP) / 2.0;
        let y = self.r.y + SLIDERS_TOP + 28.0;
        core::array::from_fn(|i| Rect { x: self.r.x + 16.0 + i as f64 * (w + GAP), y, w, h: SLIDER_TRACK })
    }

    /// The big buttons: (label, rect), in three groups.
    fn buttons(&self) -> [(&'static str, Rect); 7] {
        const GAP: f64 = 8.0;
        const GROUP: f64 = 24.0;
        let x0 = self.r.x + 16.0;
        let bw = (self.r.w - 32.0 - 4.0 * GAP - 2.0 * GROUP) / 7.0;
        let y = self.r.y + QUICK_TOP;
        let labels = ["Left", "Middle", "Right", "Tiny", "Normal", "Huge", "Start over"];
        core::array::from_fn(|i| {
            let groups = (i / 3).min(2) as f64;
            let gaps = (i - (i / 3).min(2)) as f64;
            (labels[i], Rect { x: x0 + i as f64 * bw + gaps * GAP + groups * GROUP, y, w: bw, h: QUICK_H })
        })
    }
}

/// A pad axis (origin, span) on which every point of the face reads `n`
/// exactly: the span is so large a point's position vanishes in it.
fn fixed(n: f64) -> (f64, f64) {
    let span = 2f64.powi(1000);
    if n <= 0.0 {
        (1e9, 1.0)
    } else if n >= 1.0 {
        (-1e9, 1.0)
    } else {
        (-n * span, span)
    }
}

/// A pad area whose x reads `nx` and whose y reads `ny` everywhere
/// (`None` maps that axis to `real` instead).
fn pad_area(nx: Option<f64>, ny: f64, real: Rect) -> Rect {
    let (x, w) = nx.map_or((real.x, real.w), fixed);
    // y reads 1 − (p − origin) / span.
    let (y, h) = fixed(1.0 - ny);
    Rect { x, y, w, h }
}

/// The pan as a console shows it: C, L32, R100.
pub(crate) fn pan_text(pan: f64) -> String {
    let a = (pan.abs() * 100.0).round();
    if a < 0.5 {
        "C".into()
    } else {
        format!("{}{a:.0}", if pan < 0.0 { "L" } else { "R" })
    }
}

/// Where the sound is, in words.
pub(crate) fn say_where(pan: f64) -> String {
    let (a, side) = (pan.abs(), if pan < 0.0 { "left" } else { "right" });
    if a < 0.06 {
        "In the middle".into()
    } else if a < 0.4 {
        format!("A little to the {side}")
    } else if a < 0.85 {
        format!("Over on the {side}")
    } else {
        format!("All the way {side}")
    }
}

/// How big it is, in words.
pub(crate) fn say_size(width: f64) -> &'static str {
    match width {
        w if w < 0.05 => "Tiny, one spot",
        w if w < 0.45 => "Small",
        w if w < 0.85 => "Medium",
        w if w < 1.15 => "Normal size",
        w if w < 1.5 => "Big",
        _ => "Huge, past the speakers",
    }
}

fn level(v: f64) -> f64 {
    if !(v.is_finite() && v > 0.0) {
        return 0.0;
    }
    ((20.0 * v.log10() + 36.0) / 36.0).clamp(0.0, 1.0)
}

fn rrect(x: f64, y: f64, w: f64, h: f64, rad: f64) -> Path {
    rrect_path(Rect { x, y, w, h }, rad)
}

fn speaker(s: &mut Scene, cx: f64, cy: f64, lv: f64, col: Color, label: &str) {
    let k = SPEAKER;
    let body = rrect(cx - k * 0.42, cy - k * 0.62, k * 0.84, k * 1.24, 10.0);
    s.solid(body.clone(), Color::rgba(0.071, 0.098, 0.157, 1.0));
    s.stroke(body, Stroke::new(Color::rgba(0.165, 0.204, 0.282, 1.0), 2.0));
    let (wc, wr) = (pt(cx, cy + k * 0.14), k * 0.3 * (1.0 + lv * 0.18));
    if lv > 0.02 {
        s.solid(Path::circle(wc, wr + 10.0 * lv), alpha(col, 0.10 * lv));
    }
    s.solid(Path::circle(wc, wr), WELL);
    s.stroke(Path::circle(wc, wr), Stroke::new(alpha(col, 0.35 + 0.65 * lv), 3.0));
    s.solid(Path::circle(wc, wr * 0.32), alpha(col, 0.12 + 0.3 * lv));
    s.solid(Path::circle(pt(cx, cy - k * 0.36), k * 0.11), WELL);
    s.text_in(pt(cx, cy + k * 0.62 + 20.0), label, 13.0, DIM, sans(700).tracking(0.1));
}

fn chevrons(s: &mut Scene, hx: f64, ty: f64, dir: f64) {
    let ink = Color::rgba(0.031, 0.043, 0.071, 1.0);
    for off in [-5.0, 1.0] {
        let x = hx + off * dir;
        let p = Path::new().move_to(pt(x, ty - 6.0)).line_to(pt(x + 6.0 * dir, ty)).line_to(pt(x, ty + 6.0));
        s.stroke(p, Stroke::round(ink, 2.5));
    }
}

impl Part for Stage {
    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        let g = Geo::of(r);
        let (pan, width) = (plain(f, self.pan), plain(f, self.width));
        let (swap, mono, bypass) = (plain(f, self.swap) >= 0.5, plain(f, self.mono_check) >= 0.5, plain(f, self.bypass) >= 0.5);
        let balance = plain(f, self.mode) >= 0.5;
        let tap = |id| Some(f.tap(id)).filter(|v: &f64| v.is_finite()).unwrap_or(0.0);
        let (lv_l, lv_r) = (level(tap(MeridianTaps::LEVEL_L)), level(tap(MeridianTaps::LEVEL_R)));
        let lv = 0.5 * (lv_l + lv_r);

        // The readout.
        s.text_in(pt(g.cx, r.y + 40.0), say_where(pan), 32.0, INK, sans(700));
        s.text_in(pt(g.cx, r.y + 66.0), say_size(width), 16.0, DIM, sans(500));

        // The ground.
        s.solid(rrect(r.x, g.top, r.w, STAGE_H, 12.0), Color::rgba(0.039, 0.055, 0.086, 1.0));
        if bypass {
            s.text_in(pt(r.x + 16.0, g.top + 24.0), "Effect off", 14.0, AMBER, sans(700).align(TextAlign::Left));
        } else if mono {
            s.text_in(pt(r.x + 16.0, g.top + 24.0), "Mono check on", 14.0, AMBER, sans(700).align(TextAlign::Left));
        }
        if balance {
            s.text_in(pt(r.x + r.w - 16.0, g.top + 24.0), "Balance", 14.0, DIM, sans(700).align(TextAlign::Right));
        }

        speaker(s, r.x + 16.0 + SPEAKER / 2.0, g.ty, lv_l, TEAL, "LEFT");
        speaker(s, r.x + r.w - 16.0 - SPEAKER / 2.0, g.ty, lv_r, VIOLET, "RIGHT");

        // The track, its marks and its middle.
        let tr = g.track();
        s.solid(rrect(tr.x - BAR / 2.0, tr.y, tr.w + BAR, tr.h, tr.h / 2.0), Color::rgba(0.114, 0.145, 0.216, 1.0));
        for p in [-1.0, -0.5, 0.0, 0.5, 1.0] {
            let h = if p == 0.0 { 12.0 } else { 7.0 };
            s.solid(Path::rect(pt(g.x_of(p) - 1.0, tr.y + tr.h + 6.0, ), 2.0, h), Color::rgba(0.227, 0.271, 0.376, 1.0));
        }
        s.text_in(pt(g.cx, tr.y + tr.h + 34.0), "MIDDLE", 12.0, Color::rgba(0.227, 0.271, 0.376, 1.0), sans(600).tracking(0.1));

        let (pan_d, width_d) = if bypass { (0.0, 1.0) } else { (pan, width) };
        let (a, b, hl, hr) = g.bar(pan_d, width_d);

        // Past the speakers: the pink spill.
        if width_d > 1.001 {
            let extra = (width_d - 1.0) * g.half * 0.25;
            s.solid(rrect(a - BAR / 2.0 - extra, g.ty - BAR / 2.0 - 9.0, b - a + BAR + 2.0 * extra, BAR + 18.0, BAR / 2.0 + 9.0), alpha(PINK, 0.32));
        }
        // The reach between the handles, then the sound and its glow.
        s.solid(rrect(hl, g.ty - BAR / 2.0 + 6.0, hr - hl, BAR - 12.0, BAR / 2.0), alpha(INK, 0.08));
        let (c0, c1) = if swap { (VIOLET, TEAL) } else { (TEAL, VIOLET) };
        let pulse = 0.5 + 0.5 * lv;
        for (grow, al) in [(26.0, 0.05), (16.0, 0.08), (8.0, 0.14)] {
            let gl = rrect(a - BAR / 2.0 - grow, g.ty - BAR / 2.0 - grow, b - a + BAR + 2.0 * grow, BAR + 2.0 * grow, BAR / 2.0 + grow);
            s.solid(gl, alpha(TEAL, al * (0.6 + 0.8 * pulse)));
        }
        let brush = Brush::Linear { from: pt(a - BAR / 2.0, g.ty), to: pt(b + BAR / 2.0, g.ty), stops: vec![(0.0, c0), (1.0, c1)] };
        s.fill(rrect(a - BAR / 2.0, g.ty - BAR / 2.0, b - a + BAR, BAR, BAR / 2.0), brush);

        // The middle's grip, and the two stretch handles.
        let mid = g.x_of(pan_d);
        s.solid(Path::circle(pt(mid, g.ty), 12.0), Color::rgba(0.031, 0.043, 0.071, 0.55));
        for d in [-5.0, 0.0, 5.0] {
            s.solid(Path::circle(pt(mid + d, g.ty), 1.9), INK);
        }
        let grow = if f.focus.hover || f.focus.active { 2.0 } else { 0.0 };
        for (hx, dir) in [(hl, -1.0), (hr, 1.0)] {
            s.solid(Path::circle(pt(hx, g.ty), HANDLE_R + grow), Color::rgba(1.0, 1.0, 1.0, 1.0));
            chevrons(s, hx, g.ty, dir);
        }

        let hint = if f.focus.active { "Let go when it sounds right" } else { "Drag the middle to move it  ·  pull the white ends to stretch" };
        s.text_in(pt(g.cx, g.ty - BAR / 2.0 - 30.0), hint, 13.0, DIM, sans(600));

        // The plain sliders: pan and width, click anywhere to set.
        let sliders = g.sliders();
        for (i, (name, value, n, bipolar, col)) in [
            ("PAN", pan_text(pan), f.value(self.pan), true, TEAL),
            ("WIDTH", format!("{:.0}%", width * 100.0), f.value(self.width), false, VIOLET),
        ]
        .into_iter()
        .enumerate()
        {
            let t = sliders[i];
            s.text_in(pt(t.x, t.y - 10.0), name, 12.0, DIM, sans(700).tracking(0.12).align(TextAlign::Left));
            s.text_in(pt(t.x + t.w, t.y - 10.0), &value, 15.0, INK, super::mono(600).align(TextAlign::Right));
            s.solid(rrect(t.x, t.y, t.w, t.h, t.h / 2.0), WELL);
            s.stroke(rrect(t.x, t.y, t.w, t.h, t.h / 2.0), Stroke::new(LINE, 1.0));
            let x = t.x + t.w * n;
            let from = if bipolar { t.x + t.w / 2.0 } else { t.x };
            let (x0, x1) = (from.min(x), from.max(x));
            if x1 - x0 > 0.5 {
                s.solid(rrect(x0, t.y + 3.0, x1 - x0, t.h - 6.0, (t.h - 6.0) / 2.0), alpha(col, 0.45));
            }
            for k in 0..=4 {
                let tx = t.x + t.w * k as f64 / 4.0;
                s.solid(Path::rect(pt(tx - 0.5, t.y + t.h + 4.0), 1.0, if k == 2 { 7.0 } else { 4.0 }), LINE);
            }
            if !bipolar {
                // 100% (normal) sits at the middle of the width slider.
                s.solid(Path::rect(pt(t.x + t.w / 2.0 - 0.5, t.y + 3.0), 1.0, t.h - 6.0), alpha(INK, 0.25));
            }
            s.solid(Path::circle(pt(x, t.y + t.h / 2.0), t.h / 2.0 + 4.0), INK);
            s.solid(Path::circle(pt(x, t.y + t.h / 2.0), 4.0), col);
        }

        // The big buttons, the chosen one lit.
        let on = [
            (pan + 1.0).abs() < 0.03,
            pan.abs() < 0.03,
            (pan - 1.0).abs() < 0.03,
            width < 0.03,
            (width - 1.0).abs() < 0.03,
            (width - HUGE).abs() < 0.03,
            false,
        ];
        for (i, (label, b)) in g.buttons().into_iter().enumerate() {
            let path = rrect(b.x, b.y, b.w, b.h, 12.0);
            s.solid(path.clone(), RAISE);
            let (edge, ink) = if on[i] { (AMBER, AMBER) } else if i == 6 { (LINE, DIM) } else { (LINE, INK) };
            s.stroke(path, Stroke::new(edge, 2.0));
            s.text_in(pt(b.x + b.w / 2.0, b.y + b.h / 2.0 + 5.5), label, 16.0, ink, sans(700));
        }
    }

    fn grabs(&self, r: Rect, f: &Frame<'_>, out: &mut Vec<Grab>) {
        let g = Geo::of(r);
        let (pan, width) = (plain(f, self.pan), plain(f, self.width));
        let (np, nw) = (f.value(self.pan), f.value(self.width));
        let (a, b, hl, hr) = g.bar(pan, width);
        let _ = (a, b);

        // The air above and below the track: the wheel (or a drag up)
        // makes the sound bigger.
        for above in [true, false] {
            out.push(Grab { area: Area::Rect(g.air(above)), gesture: Gesture::Rotary { bind: self.width, travel: AIR_TRAVEL } });
        }
        // The empty track: press and the sound jumps there.
        let tr = g.track();
        let jump = Gesture::Pad { x: self.pan, y: self.width, area: pad_area(None, nw, tr) };
        let (lx0, lx1) = (tr.x - 12.0, hl - HANDLE_R - 1.0);
        if lx1 - lx0 > 4.0 {
            out.push(Grab { area: Area::Rect(Rect { x: lx0, y: tr.y, w: lx1 - lx0, h: tr.h }), gesture: jump.clone() });
        }
        let (rx0, rx1) = (hr + HANDLE_R + 1.0, tr.x + tr.w + 12.0);
        if rx1 - rx0 > 4.0 {
            out.push(Grab { area: Area::Rect(Rect { x: rx0, y: tr.y, w: rx1 - rx0, h: tr.h }), gesture: jump });
        }
        // The middle moves it; the ends stretch it (the left end grows
        // to the left: a negative travel).
        out.push(Grab {
            area: Area::Rect(Rect { x: hl + HANDLE_R, y: g.ty - BAR / 2.0, w: hr - hl - 2.0 * HANDLE_R, h: BAR }),
            gesture: Gesture::Rotary { bind: self.pan, travel: g.half },
        });
        out.push(Grab { area: Area::Circle { c: pt(hl, g.ty), r: HANDLE_R }, gesture: Gesture::Rotary { bind: self.width, travel: -g.half } });
        out.push(Grab { area: Area::Circle { c: pt(hr, g.ty), r: HANDLE_R }, gesture: Gesture::Rotary { bind: self.width, travel: g.half } });

        // The plain sliders: the x of the press is the value; the other
        // parameter is held where it is.
        let sliders = g.sliders();
        let reach = |t: Rect| Rect { x: t.x, y: t.y - 26.0, w: t.w, h: t.h + 34.0 };
        let (pt_, wt) = (reach(sliders[0]), reach(sliders[1]));
        out.push(Grab { area: Area::Rect(Rect { x: pt_.x - 12.0, w: pt_.w + 24.0, ..pt_ }), gesture: Gesture::Pad { x: self.pan, y: self.width, area: pad_area(None, nw, sliders[0]) } });
        out.push(Grab { area: Area::Rect(Rect { x: wt.x - 12.0, w: wt.w + 24.0, ..wt }), gesture: Gesture::Pad { x: self.width, y: self.pan, area: pad_area(None, np, sliders[1]) } });

        // The big buttons. Left/Middle/Right: x holds the width, y sets
        // the pan; Tiny/Normal/Huge: x holds the pan, y sets the width.
        let buttons = g.buttons();
        let none = Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
        for (i, n) in [0.0, 0.5, 1.0].into_iter().enumerate() {
            let gesture = Gesture::Pad { x: self.width, y: self.pan, area: pad_area(Some(nw), n, none) };
            out.push(Grab { area: Area::Rect(buttons[i].1), gesture });
        }
        for (i, w) in [0.0, 1.0, HUGE].into_iter().enumerate() {
            let gesture = Gesture::Pad { x: self.pan, y: self.width, area: pad_area(Some(np), w / 2.0, none) };
            out.push(Grab { area: Area::Rect(buttons[3 + i].1), gesture });
        }
        // Start over: a preset step that lands on preset 0 from anywhere.
        let delta = f.controller.preset().map_or(1, |k| -(k as i32));
        out.push(Grab { area: Area::Rect(buttons[6].1), gesture: Gesture::Preset { delta } });
    }

    fn reads(&self) -> Reads {
        Reads::params(&[self.pan, self.width, self.mode, self.swap, self.mono_check, self.bypass])
            .and_taps(&[MeridianTaps::LEVEL_L, MeridianTaps::LEVEL_R])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: Rect = Rect { x: 0.0, y: 0.0, w: W, h: H };

    #[test]
    fn a_fixed_axis_reads_its_value_everywhere() {
        for n in [0.0, 0.25, 0.5, 0.8, 1.0, 0.123_456_789] {
            let (o, span) = fixed(n);
            for p in [0.0, 17.5, 960.0] {
                assert_eq!(((p - o) / span).clamp(0.0, 1.0), n);
            }
        }
        let a = pad_area(None, 0.5, R);
        assert_eq!(1.0 - (300.0 - a.y) / a.h, 0.5);
    }

    #[test]
    fn the_handles_never_cover_the_middle() {
        let g = Geo::of(R);
        for (pan, width) in [(0.0, 0.0), (-1.0, 0.0), (1.0, 2.0), (0.3, 0.01)] {
            let (_, _, hl, hr) = g.bar(pan, width);
            assert!(hr - hl >= 2.0 * SEP - 1e-9);
        }
    }

    #[test]
    fn the_layout_stacks() {
        let g = Geo::of(R);
        assert!(g.air(true).h > 20.0 && g.air(false).h > 20.0);
        assert!(g.top + STAGE_H < g.sliders()[0].y - 26.0);
        assert!(g.sliders()[0].y + SLIDER_TRACK + 8.0 < g.buttons()[0].1.y);
        assert!(g.sliders()[0].x + g.sliders()[0].w < g.sliders()[1].x);
        let last = g.buttons()[6].1;
        assert!((last.x + last.w - (W - 16.0)).abs() < 1e-9 && last.y + last.h <= H);
    }

    #[test]
    fn plain_words() {
        assert_eq!(say_where(-0.2), "A little to the left");
        assert_eq!(say_where(0.0), "In the middle");
        assert_eq!(say_size(1.0), "Normal size");
        assert_eq!(pan_text(-0.32), "L32");
        assert_eq!(pan_text(0.001), "C");
    }
}
