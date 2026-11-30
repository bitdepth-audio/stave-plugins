//! The strip — smaller, under the stage, for the finer points: thirteen
//! flat cells in two rows. A slider drags sideways (or up), one cell's
//! width a sweep; a segment chooses; a switch flips; ◀ ▶ step the note
//! value. A cell the mode (or SYNC) does not use is dimmed, so the
//! controls that matter now stand out.

use stave::face::{leaf, Area, Gesture, Grab, Part};
use stave::prelude::*;

use super::{alpha, mono, plain, sans, AMBER, DIM, INK, LINE, WELL};
use crate::params::{ShiverParams, AMPLITUDE, BIAS, DIVISIONS, HARMONIC, PAN, SPIRAL};

pub(super) const W: f64 = super::stage::W;
pub(super) const H: f64 = 182.0;
const COLS: usize = 7;
const CELL_W: f64 = 126.0;
const CELL_H: f64 = 66.0;
const GAP: f64 = 8.0;
const TOP: f64 = 30.0;
/// The ◀ ▶ buttons' width.
const ARROW: f64 = 28.0;

/// The cells, in order.
const SHAPE: usize = 0;
const LEAN: usize = 1;
const STEREO: usize = 2;
const SWING: usize = 3;
const DIVISION: usize = 4;
const MIX: usize = 5;
const OUTPUT: usize = 6;
const DRIVE: usize = 7;
const THUMP: usize = 8;
const CROSSOVER: usize = 9;
const DIRECTION: usize = 10;
const OPTICAL: usize = 11;
const BYPASS: usize = 12;
const CELLS: usize = 13;

struct Strip {
    mode: Bind,
    sync: Bind,
    sliders: [(usize, Bind); 9],
    division: Bind,
    direction: Bind,
    optical: Bind,
    bypass: Bind,
}

pub(super) fn node(p: &ShiverParams) -> FaceNode {
    let strip = Strip {
        mode: p.mode.bind(),
        sync: p.sync.bind(),
        sliders: [
            (SHAPE, p.shape.bind()),
            (LEAN, p.lean.bind()),
            (STEREO, p.stereo.bind()),
            (SWING, p.swing.bind()),
            (MIX, p.mix.bind()),
            (OUTPUT, p.output.bind()),
            (DRIVE, p.bias.bind()),
            (THUMP, p.thump.bind()),
            (CROSSOVER, p.crossover.bind()),
        ],
        division: p.division.bind(),
        direction: p.direction.bind(),
        optical: p.optical.bind(),
        bypass: p.bypass.bind(),
    };
    leaf(strip, W, H).id("strip")
}

/// Cell `i`.
fn cell(r: Rect, i: usize) -> Rect {
    let (col, row) = ((i % COLS) as f64, (i / COLS) as f64);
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

/// The ◀ and ▶ of a well.
fn arrows(w: Rect) -> [Rect; 2] {
    [Rect { w: ARROW, ..w }, Rect { x: w.x + w.w - ARROW, w: ARROW, ..w }]
}

fn label(s: &mut Scene, c: Rect, name: &str, value: &str, ink: Color) {
    s.text_in(pt(c.x + 10.0, c.y + 20.0), name, 10.0, DIM, sans(700).tracking(0.12).align(TextAlign::Left));
    if !value.is_empty() {
        s.text_in(pt(c.x + c.w - 10.0, c.y + 20.0), value, 11.0, ink, mono(600).align(TextAlign::Right));
    }
}

fn well_ground(s: &mut Scene, w: Rect) {
    let p = rrect_path(w, 3.0);
    s.solid(p.clone(), WELL);
    s.stroke(p, Stroke::new(LINE, 1.0));
}

fn pct(v: f64) -> String {
    format!("{:.0}%", v * 100.0)
}

/// Is cell `i` in use in `mode` (with SYNC `sync`)?
fn in_use(i: usize, mode: usize, sync: bool) -> bool {
    match i {
        STEREO => mode != PAN,
        DIVISION => sync,
        DRIVE | THUMP => mode == BIAS,
        CROSSOVER => mode == HARMONIC || mode == SPIRAL,
        DIRECTION => mode == SPIRAL,
        OPTICAL => mode == AMPLITUDE,
        _ => true,
    }
}

impl Strip {
    fn value_text(&self, i: usize, v: f64) -> String {
        match i {
            SHAPE => ["sine", "rounded", "triangle", "squared", "square"][((v * 4.0).round() as usize).min(4)].into(),
            LEAN if v.abs() < 0.02 => "even".into(),
            LEAN => format!("{v:+.2}"),
            STEREO if v < 0.5 => "in step".into(),
            STEREO => format!("{v:.0}°"),
            SWING if v < 0.005 => "straight".into(),
            THUMP if v < 0.005 => "off".into(),
            OUTPUT if v.abs() < 0.05 => "0.0 dB".into(),
            OUTPUT => format!("{v:+.1} dB"),
            CROSSOVER if v >= 1_000.0 => format!("{:.2} kHz", v / 1_000.0),
            CROSSOVER => format!("{v:.0} Hz"),
            _ => pct(v),
        }
    }
}

impl Part for Strip {
    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        s.solid(Path::rect(pt(r.x, r.y), r.w, 1.0), LINE);
        s.text_in(pt(r.x + 16.0, r.y + 19.0), "FINE TUNING", 11.0, DIM, sans(700).tracking(0.16).align(TextAlign::Left));
        let mode = plain(f, self.mode).round() as usize;
        let sync = plain(f, self.sync) >= 0.5;
        let names = ["SHAPE", "LEAN", "STEREO", "SWING", "NOTE", "MIX", "OUTPUT", "BIAS", "THUMP", "SPLIT", "SPIRAL", "OPTICAL", "BYPASS"];
        for i in 0..CELLS {
            let c = cell(r, i);
            let used = in_use(i, mode, sync);
            s.solid(rrect_path(c, 6.0), Color::rgba(0.055, 0.075, 0.114, if used { 1.0 } else { 0.45 }));
            let ink = if used { INK } else { alpha(DIM, 0.6) };
            let light = if used { AMBER } else { alpha(DIM, 0.6) };
            let w = well(c);
            match i {
                DIVISION => {
                    let k = (plain(f, self.division).round() as usize).min(DIVISIONS.len() - 1);
                    label(s, c, names[i], "", ink);
                    well_ground(s, w);
                    for (a, glyph) in arrows(w).into_iter().zip(["<", ">"]) {
                        s.solid(rrect_path(a, 3.0), Color::rgba(0.086, 0.114, 0.169, 1.0));
                        s.text_in(pt(a.x + a.w / 2.0, a.y + a.h / 2.0 + 4.5), glyph, 13.0, ink, mono(700));
                    }
                    s.text_in(pt(w.x + w.w / 2.0, w.y + w.h / 2.0 + 4.5), DIVISIONS[k], 13.0, light, mono(700));
                }
                DIRECTION => {
                    let down = plain(f, self.direction) >= 0.5;
                    label(s, c, names[i], "", ink);
                    well_ground(s, w);
                    for (k, name) in ["UP", "DOWN"].iter().enumerate() {
                        let seg = segment(w, k, 2);
                        let on = (k == 1) == down;
                        if on {
                            s.solid(rrect_path(Rect { x: seg.x + 1.0, y: seg.y + 1.0, w: seg.w - 2.0, h: seg.h - 2.0 }, 2.5), light);
                        }
                        s.text_in(pt(seg.x + seg.w / 2.0, seg.y + seg.h / 2.0 + 4.0), *name, 10.5, if on { WELL } else { DIM }, mono(600));
                    }
                }
                OPTICAL | BYPASS => {
                    let bind = if i == OPTICAL { self.optical } else { self.bypass };
                    let on = plain(f, bind) >= 0.5;
                    label(s, c, names[i], if on { "on" } else { "off" }, ink);
                    let p = rrect_path(w, 3.0);
                    s.solid(p.clone(), if on { light } else { WELL });
                    s.stroke(p, Stroke::new(if on { light } else { LINE }, 1.0));
                    let text = if i == OPTICAL { "PHOTOCELL" } else { "EFFECT OFF" };
                    s.text_in(pt(w.x + w.w / 2.0, w.y + w.h / 2.0 + 4.0), text, 10.0, if on { WELL } else { DIM }, mono(600));
                }
                _ => {
                    let bind = self.sliders.iter().find(|(k, _)| *k == i).map(|(_, b)| *b).expect("a slider cell");
                    let v = plain(f, bind);
                    label(s, c, names[i], &self.value_text(i, v), ink);
                    well_ground(s, w);
                    let n = f.value(bind);
                    let bipolar = i == LEAN || i == OUTPUT;
                    let (x0, x1) = if bipolar { (w.x + w.w * n.min(0.5), w.x + w.w * n.max(0.5)) } else { (w.x, w.x + w.w * n) };
                    if x1 - x0 > 0.5 {
                        s.solid(Path::rect(pt(x0, w.y + 1.0), x1 - x0, w.h - 2.0), alpha(light, 0.24));
                    }
                    let x = w.x + w.w * n;
                    s.solid(Path::rect(pt(x - 1.0, w.y + 2.0), 2.0, w.h - 4.0), light);
                    if bipolar {
                        s.solid(Path::rect(pt(w.x + w.w / 2.0 - 0.5, w.y + 3.0), 1.0, w.h - 6.0), LINE);
                    }
                }
            }
        }
    }

    fn grabs(&self, r: Rect, _f: &Frame<'_>, out: &mut Vec<Grab>) {
        for (i, bind) in self.sliders {
            let w = well(cell(r, i));
            // Rotary counts half a sideways move: a well's width sweeps it.
            out.push(Grab { area: Area::Rect(w), gesture: Gesture::Rotary { bind, travel: w.w / 2.0 } });
        }
        let [back, on] = arrows(well(cell(r, DIVISION)));
        out.push(Grab { area: Area::Rect(back), gesture: Gesture::Nudge { bind: self.division, delta: -1 } });
        out.push(Grab { area: Area::Rect(on), gesture: Gesture::Nudge { bind: self.division, delta: 1 } });
        let w = well(cell(r, DIRECTION));
        for k in 0..2 {
            out.push(Grab { area: Area::Rect(segment(w, k, 2)), gesture: Gesture::Choose { bind: self.direction, step: k as u32 } });
        }
        out.push(Grab { area: Area::Rect(well(cell(r, OPTICAL))), gesture: Gesture::Latch { bind: self.optical } });
        out.push(Grab { area: Area::Rect(well(cell(r, BYPASS))), gesture: Gesture::Latch { bind: self.bypass } });
    }

    fn reads(&self) -> Reads {
        let mut binds = vec![self.mode, self.sync, self.division, self.direction, self.optical, self.bypass];
        binds.extend(self.sliders.iter().map(|(_, b)| *b));
        Reads::params(&binds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: Rect = Rect { x: 0.0, y: 0.0, w: W, h: H };

    #[test]
    fn the_strip_fits() {
        let last = cell(R, CELLS - 1);
        assert!(last.y + last.h <= H);
        let right = cell(R, COLS - 1);
        assert!(right.x + right.w <= W - 12.0);
    }
}
