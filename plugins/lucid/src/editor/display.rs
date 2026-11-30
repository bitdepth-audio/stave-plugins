//! The display: the main view. On top, in plain words, what Lucid is
//! doing. Under it, log frequency across (20 Hz – 20 kHz), the input's
//! live spectrum faint behind, and the EQ curve as it is realized now
//! (the bells' summed response): teal where it is bringing a band up,
//! amber where it is calming one. The focus range is the clear part;
//! outside it is shaded; its two handles (LOW, HIGH) drag sideways, and
//! the same limits sit as bars under the plot.

use stave::face::part::Bake;
use stave::face::{leaf, Area, Gesture, Grab, Part};
use stave::prelude::*;
use stave::telemetry::CAPTURE_LEN;

use super::controls::{draw_value, BAR_H, LABEL_H, TRAVEL};
use super::words::describe;
use super::{alpha, fill_rect, frame_rect, plain, AMBER, DIM, INK, LINE, PINK, SCREEN, TEAL};
use crate::bands::BANDS;
use crate::feed::{point_hz, CURVE, GAINS, GATED, HIGH_HZ, LEN, LOW_HZ, MATCH, POINTS, RATE, SPECTRUM};
use crate::params::LucidParams;

const SAY_H: f64 = 64.0;
const PAD_L: f64 = 40.0;
const PAD_R: f64 = 40.0;
const PAD_B: f64 = 24.0;
/// The strip under the plot: the LOW and HIGH limits as value bars.
/// They live in this part because they move its handles (a face keeps
/// every grab of one part still while another part is dragged).
const STRIP_H: f64 = LABEL_H + BAR_H + 10.0;
const STRIP_W: f64 = 150.0;
/// The curve's scale (± dB): the curve's own limit.
const SCALE_DB: f64 = 12.0;
const HANDLE_W: f64 = 16.0;
const HANDLE_H: f64 = 30.0;

pub struct Display {
    recover: Bind,
    tame: Bind,
    brighten: Bind,
    low: Bind,
    high: Bind,
    delta: Bind,
    level_match: Bind,
    bypass: Bind,
}

pub fn node(p: &LucidParams, w: f64, h: f64) -> FaceNode {
    let part = Display {
        recover: p.recover.bind(),
        tame: p.tame.bind(),
        brighten: p.brighten.bind(),
        low: p.low.bind(),
        high: p.high.bind(),
        delta: p.delta.bind(),
        level_match: p.level_match.bind(),
        bypass: p.bypass.bind(),
    };
    leaf(part, w, h).id("display")
}

/// The plot and its axes.
#[derive(Copy, Clone)]
struct Geo {
    plot: Rect,
}

impl Geo {
    fn of(r: Rect) -> Geo {
        Geo { plot: Rect { x: r.x + PAD_L, y: r.y + SAY_H, w: r.w - PAD_L - PAD_R, h: r.h - SAY_H - PAD_B - STRIP_H } }
    }
    fn x(&self, hz: f64) -> f64 {
        self.plot.x + (hz / LOW_HZ).ln() / (HIGH_HZ / LOW_HZ).ln() * self.plot.w
    }
    fn hz(&self, x: f64) -> f64 {
        LOW_HZ * (HIGH_HZ / LOW_HZ).powf(((x - self.plot.x) / self.plot.w).clamp(0.0, 1.0))
    }
    fn y(&self, db: f64) -> f64 {
        self.plot.y + self.plot.h / 2.0 - db.clamp(-1.25 * SCALE_DB, 1.25 * SCALE_DB) / SCALE_DB * self.plot.h * 0.42
    }
    fn mid(&self) -> f64 {
        self.y(0.0)
    }
    /// The analyzer's −100…0 dB over the plot, tilted 3 dB/oct about
    /// 1 kHz so pink noise lies flat.
    fn y_spectrum(&self, db: f64, hz: f64) -> f64 {
        let v = (db + 3.0 * (hz / 1_000.0).log2() + 10.0).clamp(-100.0, 0.0);
        self.plot.y + (-v / 100.0) * self.plot.h
    }
    /// A focus handle: LOW hangs from the top, HIGH stands on the
    /// bottom, so the two never cover each other.
    fn handle(&self, hz: f64, top: bool) -> Rect {
        let y = if top { self.plot.y + 4.0 } else { self.plot.y + self.plot.h - 4.0 - HANDLE_H };
        Rect { x: self.x(hz) - HANDLE_W / 2.0, y, w: HANDLE_W, h: HANDLE_H }
    }
}

/// Strip control `i` (0 LOW, 1 HIGH): the whole control, label and bar.
fn strip(r: Rect, i: usize) -> Rect {
    let x = r.x + r.w - PAD_R - (STRIP_W + 12.0) * (2 - i) as f64 + 12.0;
    Rect { x, y: r.y + r.h - STRIP_H, w: STRIP_W, h: LABEL_H + BAR_H }
}

fn strip_bar(r: Rect, i: usize) -> Rect {
    let c = strip(r, i);
    Rect { y: c.y + LABEL_H, h: BAR_H, ..c }
}

impl Part for Display {
    fn bake(&self, r: Rect, cx: &mut Bake<'_>) {
        fill_rect(cx.scene, r, SCREEN);
        frame_rect(cx.scene, r, LINE);
        let g = Geo::of(r);
        let plot = g.plot;
        let s = &mut *cx.scene;
        let small = Font::new(Family::Sans, 600);
        for hz in [30.0, 40.0, 50.0, 60.0, 80.0, 100.0, 200.0, 300.0, 400.0, 500.0, 600.0, 800.0, 1e3, 2e3, 3e3, 4e3, 5e3, 6e3, 8e3, 1e4] {
            let x = g.x(hz);
            let major = hz == 100.0 || hz == 1e3 || hz == 1e4;
            let c = if major { Color::rgba(0.11, 0.14, 0.21, 1.0) } else { Color::rgba(0.06, 0.08, 0.13, 1.0) };
            s.stroke(Path::new().move_to(pt(x, plot.y)).line_to(pt(x, plot.y + plot.h)), Stroke::new(c, 1.0));
        }
        for (hz, name) in [(20.0, "20"), (50.0, "50"), (100.0, "100"), (200.0, "200"), (500.0, "500"), (1e3, "1k"), (2e3, "2k"), (5e3, "5k"), (1e4, "10k"), (2e4, "20k")] {
            s.text_in(pt(g.x(hz), plot.y + plot.h + 16.0), name, 11.0, DIM, small);
        }
        for (name, hz) in [("LOWS", 80.0), ("MIDS", 700.0), ("UPPER MIDS", 3_500.0), ("HIGHS", 11_000.0)] {
            s.text_in(pt(g.x(hz), plot.y + plot.h - 8.0), name, 10.5, alpha(DIM, 0.55), small.tracking(0.15));
        }
        let right = small.align(TextAlign::Right);
        for db in [-12.0, -6.0, 0.0, 6.0, 12.0] {
            let y = g.y(db);
            let c = if db == 0.0 { Color::rgba(0.16, 0.2, 0.3, 1.0) } else { Color::rgba(0.06, 0.08, 0.13, 1.0) };
            s.stroke(Path::new().move_to(pt(plot.x, y)).line_to(pt(plot.x + plot.w, y)), Stroke::new(c, 1.0));
            let text = if db > 0.0 { format!("+{db:.0}") } else if db < 0.0 { format!("−{:.0}", -db) } else { "0".into() };
            s.text_in(pt(plot.x - 8.0, y + 4.0), text, 11.0, DIM, right);
        }
    }

    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        let g = Geo::of(r);
        let plot = g.plot;
        let mut feed = vec![0.0f32; CAPTURE_LEN];
        let have = f.controller.capture(0, &mut feed) >= LEN;
        let sr = if have && feed[RATE] > 1_000.0 { f64::from(feed[RATE]) } else { 48_000.0 };
        let bypassed = plain(f, self.bypass) >= 0.5;
        let resting = plain(f, self.recover) == 0.0 && plain(f, self.tame) == 0.0 && plain(f, self.brighten) == 0.0;
        let gated = have && feed[GATED] >= 0.5;

        // The spectrum, faint.
        if have {
            let line: Vec<Pt> = (0..POINTS)
                .map(|p| {
                    let hz = point_hz(p);
                    pt(g.x(hz), g.y_spectrum(f64::from(feed[SPECTRUM + p]), hz))
                })
                .collect();
            let mut area = Path::new().move_to(pt(plot.x, plot.y + plot.h));
            for p in &line {
                area = area.line_to(*p);
            }
            s.fill(area.line_to(pt(plot.x + plot.w, plot.y + plot.h)).close(), Brush::Linear {
                from: pt(0.0, plot.y),
                to: pt(0.0, plot.y + plot.h),
                stops: vec![(0.0, alpha(INK, 0.10)), (1.0, alpha(INK, 0.01))],
            });
            s.stroke(Path::polyline(&line), Stroke::new(alpha(INK, 0.22), 1.0));
        }

        // The focus range: shade outside, a handle at each end.
        let (lo, hi) = (plain(f, self.low), plain(f, self.high));
        let (lo, hi) = (lo.min(hi), hi.max(lo));
        let shade = Color::rgba(0.01, 0.015, 0.03, 0.62);
        let (xl, xh) = (g.x(lo), g.x(hi));
        fill_rect(s, Rect { x: plot.x, y: plot.y, w: xl - plot.x, h: plot.h }, shade);
        fill_rect(s, Rect { x: xh, y: plot.y, w: plot.x + plot.w - xh, h: plot.h }, shade);

        // The curve, as the bells realize it.
        let gains: [f32; BANDS] = if have && !bypassed { core::array::from_fn(|k| feed[GAINS + k]) } else { [0.0; BANDS] };
        let n = (plot.w / 3.0) as usize;
        let curve: Vec<(f64, f64)> = (0..=n)
            .map(|i| {
                let x = plot.x + plot.w * i as f64 / n as f64;
                (x, crate::bands::response(&gains, g.hz(x), sr))
            })
            .collect();
        let mid = g.mid();
        for (sign, color) in [(1.0, TEAL), (-1.0, AMBER)] {
            let mut area = Path::new().move_to(pt(plot.x, mid));
            for (x, db) in &curve {
                area = area.line_to(pt(*x, g.y((sign * db).max(0.0) * sign)));
            }
            let area = area.line_to(pt(plot.x + plot.w, mid)).close();
            let far = g.y(sign * SCALE_DB);
            s.fill(area, Brush::Linear { from: pt(0.0, far), to: pt(0.0, mid), stops: vec![(0.0, alpha(color, 0.55)), (1.0, alpha(color, 0.12))] });
        }
        let pts: Vec<Pt> = curve.iter().map(|(x, db)| pt(*x, g.y(*db))).collect();
        s.stroke(Path::polyline(&pts), Stroke::round(alpha(INK, 0.12), 6.0));
        s.stroke(Path::polyline(&pts), Stroke::round(Color::rgba(0.92, 0.95, 1.0, 1.0), 2.0));

        for (hz, name) in [(lo, "LOW"), (hi, "HIGH")] {
            let h = g.handle(hz, name == "LOW");
            s.stroke(Path::new().move_to(pt(h.x + h.w / 2.0, plot.y)).line_to(pt(h.x + h.w / 2.0, plot.y + plot.h)), Stroke::new(alpha(INK, 0.25), 1.0));
            fill_rect(s, h, alpha(INK, if f.focus.hover || f.focus.active { 0.9 } else { 0.7 }));
            for dy in [-5.0, 0.0, 5.0] {
                let y = h.y + h.h / 2.0 + dy;
                s.stroke(Path::new().move_to(pt(h.x + 4.0, y)).line_to(pt(h.x + h.w - 4.0, y)), Stroke::new(SCREEN, 1.2));
            }
            let font = Font::new(Family::Sans, 700).tracking(0.12);
            let (tx, font) = if name == "LOW" { (h.x + h.w + 5.0, font.align(TextAlign::Left)) } else { (h.x - 5.0, font.align(TextAlign::Right)) };
            s.text_in(pt(tx, h.y + 12.0), name, 10.5, alpha(INK, 0.6), font);
        }

        // The limits, as bars.
        for (i, (bind, label)) in [(self.low, "LOW LIMIT"), (self.high, "HIGH LIMIT")].into_iter().enumerate() {
            draw_value(s, f, strip(r, i), bind, label, INK, false);
        }
        let hint = Font::new(Family::Sans, 600).align(TextAlign::Left);
        s.text_in(pt(plot.x, r.y + r.h - STRIP_H + 30.0), "DRAG THE WHITE HANDLES (OR THE BARS) TO KEEP LUCID TO A RANGE", 11.0, alpha(DIM, 0.8), hint);

        // The words.
        let (say, color) = if bypassed {
            ("Off (bypassed)".to_string(), DIM)
        } else if resting {
            ("Resting: turn up RECOVER or TAME".to_string(), DIM)
        } else if !have || gated {
            ("Waiting for sound".to_string(), DIM)
        } else {
            let c: [f32; BANDS] = core::array::from_fn(|k| feed[CURVE + k]);
            (describe(&c), INK)
        };
        s.text_in(pt(r.x + r.w / 2.0, r.y + 38.0), say, 26.0, color, Font::new(Family::Sans, 700));
        let mut note = Vec::new();
        if plain(f, self.delta) >= 0.5 && !bypassed {
            note.push(("HEARING ONLY THE DIFFERENCE".to_string(), PINK));
        }
        if plain(f, self.level_match) >= 0.5 && have && !bypassed {
            let m = f64::from(feed[MATCH]);
            note.push((format!("LEVEL MATCH {}{:.1} dB", if m < -0.05 { "−" } else { "+" }, m.abs()), DIM));
        }
        let mut y = r.y + 22.0;
        for (text, c) in note {
            s.text_in(pt(r.x + r.w - 16.0, y), text, 11.0, c, Font::new(Family::Sans, 700).tracking(0.1).align(TextAlign::Right));
            y += 16.0;
        }
        let legend = Font::new(Family::Sans, 700).tracking(0.1).align(TextAlign::Left);
        s.solid(Path::rect(pt(r.x + 16.0, r.y + 14.0), 10.0, 10.0), TEAL);
        s.text_in(pt(r.x + 32.0, r.y + 23.0), "UP", 11.0, alpha(TEAL, 0.9), legend);
        s.solid(Path::rect(pt(r.x + 16.0, r.y + 30.0), 10.0, 10.0), AMBER);
        s.text_in(pt(r.x + 32.0, r.y + 39.0), "DOWN", 11.0, alpha(AMBER, 0.9), legend);
    }

    fn grabs(&self, r: Rect, f: &Frame<'_>, out: &mut Vec<Grab>) {
        let g = Geo::of(r);
        // A sideways drag counts half: this travel makes the handle follow the pointer.
        let travel = 0.5 * g.plot.w;
        for (i, bind) in [self.low, self.high].into_iter().enumerate() {
            out.push(Grab { area: Area::Rect(strip_bar(r, i)), gesture: Gesture::Rotary { bind, travel: TRAVEL } });
        }
        let (lo, hi) = (plain(f, self.low), plain(f, self.high));
        out.push(Grab { area: Area::Rect(g.handle(lo, true)), gesture: Gesture::Rotary { bind: self.low, travel } });
        out.push(Grab { area: Area::Rect(g.handle(hi, false)), gesture: Gesture::Rotary { bind: self.high, travel } });
    }

    fn reads(&self) -> Reads {
        Reads::params(&[self.recover, self.tame, self.brighten, self.low, self.high, self.delta, self.level_match, self.bypass])
    }

    fn animating(&self, _f: &Frame<'_>) -> bool {
        true
    }
}
