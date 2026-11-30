//! The studio strip — smaller, under the stage, for the engineer: eight
//! flat cells (PAN LAW, MODE, TIME PAN, MONO BELOW; FIX, OUTPUT, LISTEN
//! and the gain matrix), then a vectorscope and the correlation. A
//! slider drags sideways (or up), one cell's width a sweep; a segment
//! chooses; a switch flips. Amber is on, pink a polarity flip, and the
//! scope's dots turn pink where the sides fight.

use stave::face::{leaf, Area, Gesture, Grab, Part};
use stave::prelude::*;

use super::{alpha, mono, plain, sans, AMBER, DIM, INK, LINE, PINK, TEAL, WELL};
use crate::engine::image::{gain_matrix, target, Settings};
use crate::params::{MeridianParams, MONO_BELOW_MIN_HZ};
use crate::MeridianTaps;

pub(super) const W: f64 = super::stage::W;
pub(super) const H: f64 = 178.0;
const CELL_W: f64 = 148.0;
const CELL_H: f64 = 66.0;
const GAP: f64 = 8.0;
const TOP: f64 = 30.0;
const SCOPE: f64 = 140.0;

struct Studio {
    law: Bind,
    mode: Bind,
    time_pan: Bind,
    mono_below: Bind,
    swap: Bind,
    flip_l: Bind,
    flip_r: Bind,
    output: Bind,
    mono_check: Bind,
    bypass: Bind,
    pan: Bind,
    width: Bind,
}

pub(super) fn node(p: &MeridianParams) -> FaceNode {
    let studio = Studio {
        law: p.law.bind(),
        mode: p.mode.bind(),
        time_pan: p.time_pan.bind(),
        mono_below: p.mono_below.bind(),
        swap: p.swap.bind(),
        flip_l: p.flip_l.bind(),
        flip_r: p.flip_r.bind(),
        output: p.output.bind(),
        mono_check: p.mono_check.bind(),
        bypass: p.bypass.bind(),
        pan: p.pan.bind(),
        width: p.width.bind(),
    };
    leaf(studio, W, H).id("studio")
}

/// Cell `i` (0..8, two rows of four).
fn cell(r: Rect, i: usize) -> Rect {
    let (col, row) = ((i % 4) as f64, (i / 4) as f64);
    Rect { x: r.x + 16.0 + col * (CELL_W + GAP), y: r.y + TOP + row * (CELL_H + GAP), w: CELL_W, h: CELL_H }
}

/// The control well of a cell.
fn well(c: Rect) -> Rect {
    Rect { x: c.x + 10.0, y: c.y + 32.0, w: c.w - 20.0, h: 24.0 }
}

/// Segment `k` of `n` in well `w`.
fn segment(w: Rect, k: usize, n: usize) -> Rect {
    let sw = w.w / n as f64;
    Rect { x: w.x + sw * k as f64, y: w.y, w: sw, h: w.h }
}

fn scope_rect(r: Rect) -> Rect {
    Rect { x: cell(r, 3).x + CELL_W + 24.0, y: r.y + TOP, w: SCOPE, h: SCOPE }
}

fn side_x(r: Rect) -> (f64, f64) {
    let s = scope_rect(r);
    (s.x + s.w + 16.0, r.x + r.w - 16.0)
}

/// The slider cells and the switch cells, by cell.
const LAW: usize = 0;
const MODE: usize = 1;
const TIME: usize = 2;
const BASS: usize = 3;
const FIX: usize = 4;
const OUT: usize = 5;
const LISTEN: usize = 6;
const MATRIX: usize = 7;

fn db_text(v: f64) -> String {
    if v.abs() < 0.05 {
        "0.0 dB".into()
    } else {
        format!("{v:+.1} dB")
    }
}

impl Studio {
    fn switches(&self, i: usize) -> Vec<(Bind, &'static str, Color)> {
        match i {
            FIX => vec![(self.swap, "SWAP", AMBER), (self.flip_l, "FLIP L", PINK), (self.flip_r, "FLIP R", PINK)],
            _ => vec![(self.mono_check, "MONO", AMBER), (self.bypass, "BYPASS", AMBER)],
        }
    }
}

fn label(s: &mut Scene, c: Rect, name: &str, value: &str, value_color: Color) {
    s.text_in(pt(c.x + 10.0, c.y + 20.0), name, 10.0, DIM, sans(700).tracking(0.12).align(TextAlign::Left));
    if !value.is_empty() {
        s.text_in(pt(c.x + c.w - 10.0, c.y + 20.0), value, 11.0, value_color, mono(600).align(TextAlign::Right));
    }
}

fn well_ground(s: &mut Scene, w: Rect) {
    let p = rrect_path(w, 3.0);
    s.solid(p.clone(), WELL);
    s.stroke(p, Stroke::new(LINE, 1.0));
}

impl Part for Studio {
    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        // The strip's head.
        s.solid(Path::rect(pt(r.x, r.y), r.w, 1.0), LINE);
        s.text_in(pt(r.x + 16.0, r.y + 19.0), "STUDIO", 11.0, DIM, sans(700).tracking(0.16).align(TextAlign::Left));
        for i in 0..8 {
            let c = cell(r, i);
            s.solid(rrect_path(c, 6.0), Color::rgba(0.055, 0.075, 0.114, 1.0));
        }

        // Segments: the law and the mode.
        let law = plain(f, self.law).round() as usize;
        let mode = plain(f, self.mode).round() as usize;
        for (i, names, at, value) in [
            (LAW, &["0", "-3", "-4.5", "-6"][..], law, ["0 dB", "-3 dB", "-4.5 dB", "-6 dB"][law.min(3)]),
            (MODE, &["STEREO", "BALANCE"][..], mode, ["STEREO PAN", "BALANCE"][mode.min(1)]),
        ] {
            let c = cell(r, i);
            label(s, c, if i == LAW { "PAN LAW" } else { "MODE" }, value, INK);
            let w = well(c);
            well_ground(s, w);
            for (k, name) in names.iter().enumerate() {
                let seg = segment(w, k, names.len());
                let on = k == at;
                if on {
                    s.solid(rrect_path(Rect { x: seg.x + 1.0, y: seg.y + 1.0, w: seg.w - 2.0, h: seg.h - 2.0 }, 2.5), AMBER);
                } else if k > 0 {
                    s.solid(Path::rect(pt(seg.x, seg.y + 4.0), 1.0, seg.h - 8.0), LINE);
                }
                let ink = if on { WELL } else { DIM };
                s.text_in(pt(seg.x + seg.w / 2.0, seg.y + seg.h / 2.0 + 4.0), *name, 10.5, ink, mono(600));
            }
        }

        // Sliders: time pan, mono below, output.
        let time = plain(f, self.time_pan);
        let bass = plain(f, self.mono_below);
        let out = plain(f, self.output);
        for (i, name, bind, text, bipolar) in [
            (TIME, "TIME PAN", self.time_pan, if time < 0.005 { "OFF".to_string() } else { format!("{time:.2} ms") }, false),
            (BASS, "MONO BELOW", self.mono_below, if bass < MONO_BELOW_MIN_HZ { "OFF".to_string() } else { format!("{bass:.0} Hz") }, false),
            (OUT, "OUTPUT", self.output, db_text(out), true),
        ] {
            let c = cell(r, i);
            let off = text == "OFF";
            label(s, c, name, &text, if off { DIM } else { INK });
            let w = well(c);
            well_ground(s, w);
            let v = f.value(bind);
            let (x0, x1) = if bipolar { (w.x + w.w * v.min(0.5), w.x + w.w * v.max(0.5)) } else { (w.x, w.x + w.w * v) };
            if x1 - x0 > 0.5 {
                s.solid(Path::rect(pt(x0, w.y + 1.0), x1 - x0, w.h - 2.0), alpha(AMBER, 0.24));
            }
            let x = w.x + w.w * v;
            s.solid(Path::rect(pt(x - 1.0, w.y + 2.0), 2.0, w.h - 4.0), if off { DIM } else { AMBER });
            if bipolar {
                s.solid(Path::rect(pt(w.x + w.w / 2.0 - 0.5, w.y + 3.0), 1.0, w.h - 6.0), LINE);
            }
        }

        // Switches: fix and listen.
        for (i, name) in [(FIX, "FIX"), (LISTEN, "LISTEN")] {
            let c = cell(r, i);
            label(s, c, name, "", INK);
            let w = well(c);
            let sw = self.switches(i);
            for (k, (bind, text, col)) in sw.iter().enumerate() {
                let seg = segment(w, k, sw.len());
                let b = Rect { x: seg.x + 1.0, y: seg.y, w: seg.w - 2.0, h: seg.h };
                let on = plain(f, *bind) >= 0.5;
                let p = rrect_path(b, 3.0);
                s.solid(p.clone(), if on { *col } else { WELL });
                s.stroke(p, Stroke::new(if on { *col } else { LINE }, 1.0));
                s.text_in(pt(b.x + b.w / 2.0, b.y + b.h / 2.0 + 4.0), *text, 10.0, if on { WELL } else { DIM }, mono(600));
            }
        }

        // The gain matrix: what each input reaches each output with.
        let c = cell(r, MATRIX);
        label(s, c, "IN > OUT", "", INK);
        let settings = Settings {
            pan: plain(f, self.pan),
            width: plain(f, self.width),
            law: law as u32,
            balance: mode == 1,
            time_pan: 0.0,
            mono_bass: false,
            swap: plain(f, self.swap) >= 0.5,
            flip_l: plain(f, self.flip_l) >= 0.5,
            flip_r: plain(f, self.flip_r) >= 0.5,
            out: db_to_amp(out as f32) as f64,
            mono_check: plain(f, self.mono_check) >= 0.5,
        };
        let m = gain_matrix(&target(&settings, 48_000.0));
        let gain = |v: f64| -> (String, Color) {
            if v.abs() < 1e-4 {
                ("-inf".into(), alpha(DIM, 0.6))
            } else {
                let db = 20.0 * v.abs().log10();
                let t = if db.abs() < 0.05 { "0.0".into() } else { format!("{db:+.1}") };
                if v < 0.0 {
                    (format!("~{t}"), PINK)
                } else {
                    (t, INK)
                }
            }
        };
        let (cx0, cx1, cx2) = (c.x + 34.0, c.x + 82.0, c.x + 128.0);
        let caption = sans(700).tracking(0.08);
        s.text_in(pt(cx1, c.y + 36.0), "L OUT", 9.0, DIM, caption);
        s.text_in(pt(cx2, c.y + 36.0), "R OUT", 9.0, DIM, caption);
        for (row, name) in [(0usize, "L IN"), (1, "R IN")] {
            let y = c.y + 50.0 + 12.0 * row as f64;
            s.text_in(pt(cx0, y), name, 9.0, DIM, caption);
            for (col, x) in [(0usize, cx1), (1, cx2)] {
                let (t, colr) = gain(m[col][row]);
                s.text_in(pt(x, y), t, 10.0, colr, mono(600));
            }
        }

        // The vectorscope: mid up, left and right on the diagonals.
        let sc = scope_rect(r);
        s.solid(rrect_path(sc, 4.0), Color::rgba(0.02, 0.027, 0.047, 1.0));
        s.stroke(rrect_path(sc, 4.0), Stroke::new(LINE, 1.0));
        let (cx, cy, half) = (sc.x + sc.w / 2.0, sc.y + sc.h / 2.0, sc.w / 2.0);
        let grid = Color::rgba(0.094, 0.125, 0.188, 1.0);
        s.stroke(Path::new().move_to(pt(cx, sc.y + 6.0)).line_to(pt(cx, sc.y + sc.h - 6.0)), Stroke::new(grid, 1.0));
        s.stroke(Path::new().move_to(pt(sc.x + 6.0, cy)).line_to(pt(sc.x + sc.w - 6.0, cy)), Stroke::new(grid, 1.0));
        s.text_in(pt(cx, sc.y + 14.0), "M", 9.0, DIM, sans(700));
        s.text_in(pt(sc.x + half * 0.32, sc.y + half * 0.36), "L", 9.0, alpha(TEAL, 0.8), sans(700));
        s.text_in(pt(sc.x + half * 1.68, sc.y + half * 0.36), "R", 9.0, alpha(super::VIOLET, 0.9), sans(700));
        let (mut l, mut rr) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
        let n = f.controller.capture(0, &mut l).min(f.controller.capture(1, &mut rr));
        let k = core::f64::consts::FRAC_1_SQRT_2 * half * 0.85;
        for i in (0..n).step_by(2) {
            let (a, b) = (f64::from(l[i]), f64::from(rr[i]));
            if a.abs() + b.abs() < 1e-5 {
                continue;
            }
            let x = (cx + (b - a) * k).clamp(sc.x + 2.0, sc.x + sc.w - 3.0);
            let y = (cy - (a + b) * k).clamp(sc.y + 2.0, sc.y + sc.h - 3.0);
            let col = if a * b < -0.0004 { alpha(PINK, 0.6) } else { alpha(TEAL, 0.5) };
            s.solid(Path::rect(pt(x, y), 1.5, 1.5), col);
        }

        // The correlation.
        let (x0, x1) = side_x(r);
        let corr = Some(f.tap(MeridianTaps::CORRELATION)).filter(|v| v.is_finite()).unwrap_or(0.0).clamp(-1.0, 1.0);
        let live = f.tap(MeridianTaps::LEVEL_L).max(f.tap(MeridianTaps::LEVEL_R)) > 1e-4;
        let y = r.y + TOP;
        s.text_in(pt(x0, y + 10.0), "CORRELATION", 10.0, DIM, sans(700).tracking(0.12).align(TextAlign::Left));
        let text = if live { format!("{corr:+.2}") } else { "-".into() };
        let colr = if live && corr < 0.0 { PINK } else { INK };
        s.text_in(pt(x1, y + 30.0), text, 16.0, colr, mono(600).align(TextAlign::Right));
        let bar = Rect { x: x0, y: y + 40.0, w: x1 - x0, h: 14.0 };
        well_ground(s, bar);
        s.solid(Path::rect(pt(bar.x + bar.w / 2.0 - 0.5, bar.y), 1.0, bar.h), LINE);
        if live {
            let x = bar.x + bar.w * (0.5 + 0.5 * corr);
            s.solid(Path::rect(pt(x - 1.5, bar.y + 2.0), 3.0, bar.h - 4.0), if corr < 0.0 { PINK } else { TEAL });
        }
        let small = mono(400);
        s.text_in(pt(bar.x, bar.y + 28.0), "-1", 9.0, DIM, small.align(TextAlign::Left));
        s.text_in(pt(bar.x + bar.w / 2.0, bar.y + 28.0), "0", 9.0, DIM, small);
        s.text_in(pt(bar.x + bar.w, bar.y + 28.0), "+1", 9.0, DIM, small.align(TextAlign::Right));
        let say = if !live {
            "nothing playing"
        } else if corr < -0.2 {
            "phase trouble in mono"
        } else if corr > 0.9 {
            "nearly mono"
        } else {
            "safe in mono"
        };
        s.text_in(pt(x0, bar.y + 54.0), say, 11.0, if live && corr < -0.2 { PINK } else { DIM }, sans(500).align(TextAlign::Left));
    }

    fn grabs(&self, r: Rect, _f: &Frame<'_>, out: &mut Vec<Grab>) {
        for (i, bind, n) in [(LAW, self.law, 4u32), (MODE, self.mode, 2)] {
            let w = well(cell(r, i));
            for k in 0..n {
                out.push(Grab { area: Area::Rect(segment(w, k as usize, n as usize)), gesture: Gesture::Choose { bind, step: k } });
            }
        }
        for (i, bind) in [(TIME, self.time_pan), (BASS, self.mono_below), (OUT, self.output)] {
            let w = well(cell(r, i));
            // Rotary counts half a sideways move: a well's width sweeps it.
            out.push(Grab { area: Area::Rect(w), gesture: Gesture::Rotary { bind, travel: w.w / 2.0 } });
        }
        for i in [FIX, LISTEN] {
            let w = well(cell(r, i));
            let sw = self.switches(i);
            for (k, (bind, _, _)) in sw.iter().enumerate() {
                let seg = segment(w, k, sw.len());
                out.push(Grab { area: Area::Rect(Rect { x: seg.x + 1.0, y: seg.y, w: seg.w - 2.0, h: seg.h }), gesture: Gesture::Latch { bind: *bind } });
            }
        }
    }

    fn reads(&self) -> Reads {
        Reads::params(&[
            self.law,
            self.mode,
            self.time_pan,
            self.mono_below,
            self.swap,
            self.flip_l,
            self.flip_r,
            self.output,
            self.mono_check,
            self.bypass,
            self.pan,
            self.width,
        ])
        .and_taps(MeridianTaps::ALL)
    }

    /// The vectorscope moves with the sound.
    fn animating(&self, f: &Frame<'_>) -> bool {
        f.tap(MeridianTaps::LEVEL_L).max(f.tap(MeridianTaps::LEVEL_R)) > 1e-4
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: Rect = Rect { x: 0.0, y: 0.0, w: W, h: H };

    #[test]
    fn the_strip_fits() {
        let last = cell(R, 7);
        assert!(last.y + last.h <= H);
        let sc = scope_rect(R);
        assert!(sc.x > last.x + last.w && sc.y + sc.h <= H);
        let (x0, x1) = side_x(R);
        assert!(x1 - x0 > 100.0);
    }
}
