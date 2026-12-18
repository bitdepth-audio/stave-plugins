//! The spectrum: the instrument. Log frequency across (20 Hz – 20 kHz),
//! gain up at the scale the band bar picks (±6/12/24/30 dB). Back to
//! front: the grid; the input spectrum (a pale line) and the output
//! (teal); resonance control's focus (the dimmed outside, two pink
//! handles) and its reduction, pink, hanging from the top; each dynamic
//! band's range, violet; the selected band's own curve, filled; the
//! summed curve, white, and violet while dynamics move it; the nodes.
//!
//! Hands: click a node to select it. The selected node drags frequency
//! and gain (a cut's or notch's height is its Q); its Q handle (left)
//! drags or scrolls Q; its range handle (right, violet, bells and
//! shelves) drags the dynamic range. The pink handles drag the focus.
//! Under the plot, the band panel, as dials in three groups the way a
//! dynamic EQ lays them out: the selected band's FREQ GAIN Q, its
//! DYNAMICS (RANGE THRESH ATTACK RELEASE), and resonance control's FOCUS.
//! They live in this part because they move its nodes and handles (a face
//! keeps every grab of one part still while another part is dragged).

use stave::face::part::Bake;
use stave::face::{leaf, Area, Gesture, Grab, Part};
use stave::prelude::*;
use stave::telemetry::CAPTURE_LEN;

use super::flat::{alpha, dial_hit, draw_dial, Look, fill_rect, frame_rect, DIAL_H, DIAL_W, DIM, INK, LINE, PINK, TEAL, TRAVEL, VIOLET};
use super::{BAND_KEY, COLORS, SCALES, SCALE_KEY};
use crate::feed::{point_hz, DYNAMICS, HIGH_HZ, LEN, LOW_HZ, POINTS, POST, PRE, RATE, REDUCTION};
use crate::params::{ContourParams, BANDS};
use crate::response::{Kind, Shape, Stage, MAX_STAGES};

const PAD_L: f64 = 36.0;
const PAD_R: f64 = 36.0;
const PAD_T: f64 = 12.0;
const PAD_B: f64 = 22.0;
/// The band panel under the plot: a group-title row over a row of dials.
const GROUP_H: f64 = 14.0;
const STRIP_H: f64 = GROUP_H + DIAL_H + 6.0;
/// The space (with a rule in it) between dial groups.
const GROUP_GAP: f64 = 22.0;
const DIALS: usize = 9;
const DIAL_LABELS: [&str; DIALS] = ["FREQ", "GAIN", "Q", "RANGE", "THRESH", "ATTACK", "RELEASE", "LOW", "HIGH"];
const NODE_R: f64 = 9.0;
const HANDLE_R: f64 = 6.5;
/// The Q and range handles sit this far left and right of the node.
const HANDLE_DX: f64 = 22.0;
/// The Q a cut or notch sits at on the 0 dB line.
const Q_HOME: f64 = core::f64::consts::FRAC_1_SQRT_2;
const Q_RANGE: (f64, f64) = (0.1, 30.0);
/// The reduction's depth at full height (dB), and that height (share of the plot).
const REDUCTION_FULL_DB: f64 = 24.0;
const REDUCTION_H: f64 = 0.4;
const TYPE_NAMES: [&str; 6] = ["BELL", "LO SHELF", "HI SHELF", "NOTCH", "LO CUT", "HI CUT"];
const BAND_NAMES: [&str; BANDS] = ["BAND 1", "BAND 2", "BAND 3", "BAND 4", "BAND 5", "BAND 6", "BAND 7", "BAND 8"];
const NUMBERS: [&str; BANDS] = ["1", "2", "3", "4", "5", "6", "7", "8"];

/// One slot's parameters.
#[derive(Copy, Clone)]
struct Slot {
    used: Bind,
    on: Bind,
    kind: Bind,
    freq: Bind,
    gain: Bind,
    q: Bind,
    slope: Bind,
    solo: Bind,
    range: Bind,
    threshold: Bind,
    attack: Bind,
    release: Bind,
}

pub struct Spectrum {
    slots: [Slot; BANDS],
    resonance: Bind,
    low: Bind,
    high: Bind,
    delta: Bind,
    bypass: Bind,
}

/// A slot as it stands.
struct Snap {
    used: bool,
    on: bool,
    shape: Shape,
    range: f64,
    solo: bool,
}

fn val(f: &Frame<'_>, b: Bind) -> f64 {
    f.controller.param(b.id).map_or(0.0, |p| p.value())
}

/// The plot and its axes.
#[derive(Copy, Clone)]
struct Geo {
    plot: Rect,
    scale: f64,
}

impl Geo {
    fn of(r: Rect, f: &Frame<'_>) -> Geo {
        Geo { plot: plot_rect(r), scale: SCALES[(f.page(SCALE_KEY) as usize).min(SCALES.len() - 1)] }
    }
    fn x(&self, hz: f64) -> f64 {
        self.plot.x + (hz / LOW_HZ).ln() / (HIGH_HZ / LOW_HZ).ln() * self.plot.w
    }
    fn hz(&self, x: f64) -> f64 {
        LOW_HZ * (HIGH_HZ / LOW_HZ).powf(((x - self.plot.x) / self.plot.w).clamp(0.0, 1.0))
    }
    fn y(&self, db: f64) -> f64 {
        self.plot.y + self.plot.h / 2.0 - db / self.scale * self.plot.h / 2.0
    }
    fn mid(&self) -> f64 {
        self.plot.y + self.plot.h / 2.0
    }
    /// The analyzer's −90…0 dB, tilted 4.5 dB/oct about 1 kHz.
    fn y_spectrum(&self, db: f64, hz: f64) -> f64 {
        let v = (db + 4.5 * (hz / 1_000.0).log2() + 6.0).clamp(-90.0, 0.0);
        self.plot.y + (-v / 90.0) * self.plot.h
    }
    fn clamp_y(&self, y: f64) -> f64 {
        y.clamp(self.plot.y, self.plot.y + self.plot.h)
    }
    /// Where the pad maps a band's vertical parameter: gain over ±30 dB
    /// at this scale, or (cuts, notches) Q with `Q_HOME` on the 0 dB line.
    fn pad(&self, kind: Kind) -> Rect {
        if kind.has_gain() {
            let h = 30.0 * self.plot.h / self.scale;
            Rect { x: self.plot.x, y: self.mid() - h / 2.0, w: self.plot.w, h }
        } else {
            let home = q_norm(Q_HOME);
            Rect { x: self.plot.x, y: self.mid() - (1.0 - home) * self.plot.h, w: self.plot.w, h: self.plot.h }
        }
    }
    /// A band's node, held inside the plot.
    fn node(&self, s: &Shape) -> Pt {
        let y = if s.kind.has_gain() {
            self.y(s.gain)
        } else {
            let a = self.pad(s.kind);
            a.y + (1.0 - q_norm(s.q)) * a.h
        };
        pt(self.x(s.freq), self.clamp_y(y))
    }
}

/// The plot inside the part `r`.
fn plot_rect(r: Rect) -> Rect {
    Rect { x: r.x + PAD_L, y: r.y + PAD_T, w: r.w - PAD_L - PAD_R, h: r.h - PAD_T - PAD_B - STRIP_H }
}

/// Dial `i`'s cell in the band panel: band FREQ GAIN Q from the left, its
/// dynamics after a rule, resonance FOCUS LOW HIGH from the right.
fn dial_cell(r: Rect, i: usize) -> Rect {
    let y = r.y + r.h - STRIP_H + GROUP_H;
    let left = r.x + PAD_L - 8.0;
    let x = match i {
        0..=2 => left + DIAL_W * i as f64,
        3..=6 => left + 3.0 * DIAL_W + GROUP_GAP + DIAL_W * (i - 3) as f64,
        _ => r.x + r.w - PAD_R + 8.0 - DIAL_W * (DIALS - i) as f64,
    };
    Rect { x, y, w: DIAL_W, h: DIAL_H }
}

/// The title over a run of dial cells, left-aligned on the first.
fn group_title(s: &mut Scene, th: &Theme, first: Rect, text: &str, color: Color) {
    let ty = &th.typography;
    s.text_in(pt(first.x + 6.0, first.y - 4.0), text, ty.caption_size, color, ty.caption.align(TextAlign::Left));
}

/// Q's position across its (log) range.
fn q_norm(q: f64) -> f64 {
    ((q / Q_RANGE.0).ln() / (Q_RANGE.1 / Q_RANGE.0).ln()).clamp(0.0, 1.0)
}

impl Spectrum {
    pub fn node(p: &ContourParams, w: f64, h: f64) -> FaceNode {
        let slots = core::array::from_fn(|k| {
            let b = &p.bands[k];
            Slot {
                used: b.used.bind(),
                on: b.on.bind(),
                kind: b.kind.bind(),
                freq: b.freq.bind(),
                gain: b.gain.bind(),
                q: b.q.bind(),
                slope: b.slope.bind(),
                solo: b.solo.bind(),
                range: b.range.bind(),
                threshold: b.threshold.bind(),
                attack: b.attack.bind(),
                release: b.release.bind(),
            }
        });
        let part = Spectrum {
            slots,
            resonance: p.resonance.bind(),
            low: p.focus_low.bind(),
            high: p.focus_high.bind(),
            delta: p.delta.bind(),
            bypass: p.bypass.bind(),
        };
        leaf(part, w, h).id("spectrum")
    }

    fn snap(&self, f: &Frame<'_>, k: usize) -> Snap {
        let s = &self.slots[k];
        Snap {
            used: val(f, s.used) >= 0.5,
            on: val(f, s.on) >= 0.5,
            shape: Shape {
                kind: Kind::from_index(val(f, s.kind).round() as u32),
                freq: val(f, s.freq),
                gain: val(f, s.gain),
                q: val(f, s.q),
                slope: val(f, s.slope).round() as usize,
            },
            range: val(f, s.range),
            solo: val(f, s.solo) >= 0.5,
        }
    }

    fn selected(&self, f: &Frame<'_>) -> usize {
        (f.page(BAND_KEY) as usize).min(BANDS - 1)
    }

    /// The band panel's dials: what each moves, and its colour.
    fn dials(&self, f: &Frame<'_>) -> [(Bind, Color); DIALS] {
        let k = self.selected(f);
        let s = &self.slots[k];
        let c = COLORS[k];
        [
            (s.freq, c),
            (s.gain, c),
            (s.q, c),
            (s.range, VIOLET),
            (s.threshold, VIOLET),
            (s.attack, VIOLET),
            (s.release, VIOLET),
            (self.low, PINK),
            (self.high, PINK),
        ]
    }

    fn focus_handle(&self, g: &Geo, hz: f64) -> Rect {
        Rect { x: g.x(hz) - 5.0, y: g.plot.y, w: 10.0, h: 18.0 }
    }
}

fn sn_has_gain(s: &Snap) -> bool {
    s.shape.kind.has_gain()
}

/// The stages of a shape at `sr`, ready to evaluate.
fn stages(s: &Shape, sr: f64) -> ([Stage; MAX_STAGES], usize) {
    (s.stages(sr), s.sections())
}

fn gain_at(st: &([Stage; MAX_STAGES], usize), hz: f64, sr: f64) -> f64 {
    st.0[..st.1].iter().map(|s| s.db(hz, sr)).sum()
}

impl Part for Spectrum {
    fn bake(&self, r: Rect, cx: &mut Bake<'_>) {
        fill_rect(cx.scene, r, Color::rgba(0.027, 0.039, 0.067, 1.0));
        frame_rect(cx.scene, r, LINE);
        let plot = plot_rect(r);
        let g = Geo { plot, scale: 12.0 };
        let ty = &cx.theme.typography;
        let s = &mut *cx.scene;
        for hz in [20.0, 30.0, 40.0, 50.0, 60.0, 80.0, 100.0, 200.0, 300.0, 400.0, 500.0, 600.0, 800.0, 1e3, 2e3, 3e3, 4e3, 5e3, 6e3, 8e3, 1e4, 2e4] {
            let x = g.x(hz);
            let major = hz == 100.0 || hz == 1e3 || hz == 1e4;
            let c = if major { Color::rgba(0.114, 0.145, 0.212, 1.0) } else { Color::rgba(0.071, 0.094, 0.149, 1.0) };
            s.stroke(Path::new().move_to(pt(x, plot.y)).line_to(pt(x, plot.y + plot.h)), Stroke::new(c, 1.0));
        }
        for (hz, name) in [(20.0, "20"), (50.0, "50"), (100.0, "100"), (200.0, "200"), (500.0, "500"), (1e3, "1k"), (2e3, "2k"), (5e3, "5k"), (1e4, "10k"), (2e4, "20k")] {
            s.text_in(pt(g.x(hz), plot.y + plot.h + 14.0), name, ty.caption_size, DIM, ty.caption);
        }
        let right = ty.caption.align(TextAlign::Left);
        for (db, name) in [(-20.0, "−20"), (-40.0, "−40"), (-60.0, "−60"), (-80.0, "−80")] {
            let y = plot.y + (-db / 90.0) * plot.h;
            s.text_in(pt(plot.x + plot.w + 7.0, y + 3.0), name, ty.caption_size, alpha(DIM, 0.6), right);
        }
    }

    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        let g = Geo::of(r, f);
        let plot = g.plot;
        let ty = &f.theme.typography;
        let mut feed = vec![0.0f32; CAPTURE_LEN];
        let have = f.controller.capture(0, &mut feed) >= LEN;
        let sr = if have && feed[RATE] > 1_000.0 { f64::from(feed[RATE]) } else { 48_000.0 };
        let bypassed = val(f, self.bypass) >= 0.5;

        // The gain grid, at this scale.
        let step = if g.scale <= 6.0 { 2.0 } else if g.scale <= 12.0 { 3.0 } else { 6.0 };
        let mut db = -g.scale;
        let left = ty.caption.align(TextAlign::Right);
        while db <= g.scale + 1e-9 {
            let y = g.y(db);
            let c = if db == 0.0 { Color::rgba(0.149, 0.188, 0.29, 1.0) } else { Color::rgba(0.071, 0.094, 0.149, 1.0) };
            s.stroke(Path::new().move_to(pt(plot.x, y)).line_to(pt(plot.x + plot.w, y)), Stroke::new(c, 1.0));
            let text = if db > 0.0 { format!("+{db:.0}") } else if db < 0.0 { format!("−{:.0}", -db) } else { "0".into() };
            s.text_in(pt(plot.x - 7.0, y + 3.0), text, ty.caption_size, DIM, left);
            db += step;
        }

        // The analyzer: input pale, output teal.
        if have {
            let line = |base: usize| -> Vec<Pt> {
                (0..POINTS).map(|p| {
                    let hz = point_hz(p);
                    pt(g.x(hz), g.y_spectrum(f64::from(feed[base + p]), hz))
                }).collect()
            };
            let pre = line(PRE);
            s.stroke(Path::polyline(&pre), Stroke::new(Color::rgba(0.63, 0.67, 0.76, 0.3), 1.0));
            let post = line(POST);
            let mut area = Path::new().move_to(pt(plot.x, plot.y + plot.h));
            for p in &post {
                area = area.line_to(*p);
            }
            let area = area.line_to(pt(plot.x + plot.w, plot.y + plot.h)).close();
            s.fill(area, Brush::Linear {
                from: pt(0.0, plot.y),
                to: pt(0.0, plot.y + plot.h),
                stops: vec![(0.0, alpha(TEAL, 0.3)), (1.0, alpha(TEAL, 0.02))],
            });
            s.stroke(Path::polyline(&post), Stroke::new(alpha(TEAL, 0.6), 1.0));
        }

        // Resonance control: the focus, and what it is taking.
        let res_on = val(f, self.resonance) >= 0.5;
        if res_on {
            let (lo, hi) = (val(f, self.low), val(f, self.high).max(val(f, self.low)));
            let (xl, xh) = (g.x(lo), g.x(hi));
            let shade = Color::rgba(0.016, 0.024, 0.04, 0.5);
            fill_rect(s, Rect { x: plot.x, y: plot.y, w: xl - plot.x, h: plot.h }, shade);
            fill_rect(s, Rect { x: xh, y: plot.y, w: plot.x + plot.w - xh, h: plot.h }, shade);
            for x in [xl, xh] {
                s.stroke(Path::new().move_to(pt(x, plot.y)).line_to(pt(x, plot.y + plot.h)), Stroke::new(alpha(PINK, 0.4), 1.0));
            }
            for hz in [lo, hi] {
                fill_rect(s, self.focus_handle(&g, hz), alpha(PINK, if f.focus.active || f.focus.hover { 0.95 } else { 0.75 }));
            }
            if have {
                let full = plot.h * REDUCTION_H;
                let mut deepest = 0.0f64;
                let mut edge = Path::new().move_to(pt(plot.x, plot.y));
                for p in 0..POINTS {
                    let d = f64::from(feed[REDUCTION + p]).max(0.0);
                    deepest = deepest.max(d);
                    edge = edge.line_to(pt(g.x(point_hz(p)), plot.y + (d / REDUCTION_FULL_DB).min(1.0) * full));
                }
                if deepest > 0.05 {
                    let edge = edge.line_to(pt(plot.x + plot.w, plot.y)).close();
                    s.fill(edge, Brush::Linear {
                        from: pt(0.0, plot.y),
                        to: pt(0.0, plot.y + full),
                        stops: vec![(0.0, alpha(PINK, 0.8)), (1.0, alpha(PINK, 0.3))],
                    });
                }
                let right = ty.value.align(TextAlign::Right);
                s.text_in(pt(plot.x + plot.w - 8.0, plot.y + 32.0), format!("RESONANCE −{deepest:.1} dB"), ty.value_size, PINK, right);
            }
        }

        // The bands: curves.
        let snaps: [Snap; BANDS] = core::array::from_fn(|k| self.snap(f, k));
        let live = |k: usize| snaps[k].used && snaps[k].on;
        let offset = |k: usize| if have && !bypassed { f64::from(feed[DYNAMICS + k]) } else { 0.0 };
        let xs: Vec<f64> = (0..=((plot.w / 2.0) as usize)).map(|i| plot.x + 2.0 * i as f64).collect();
        let hzs: Vec<f64> = xs.iter().map(|x| g.hz(*x)).collect();
        let statics: Vec<_> = (0..BANDS).map(|k| stages(&snaps[k].shape, sr)).collect();
        let clip = |db: f64| db.clamp(-1.3 * g.scale, 1.3 * g.scale);
        for k in (0..BANDS).filter(|&k| live(k) && snaps[k].range != 0.0 && snaps[k].shape.kind.has_gain()) {
            let limit = stages(&Shape { gain: snaps[k].shape.gain + snaps[k].range, ..snaps[k].shape }, sr);
            let mut path = Path::new();
            for (i, (x, hz)) in xs.iter().zip(&hzs).enumerate() {
                let p = pt(*x, g.y(clip(gain_at(&statics[k], *hz, sr))));
                path = if i == 0 { path.move_to(p) } else { path.line_to(p) };
            }
            for (x, hz) in xs.iter().zip(&hzs).rev() {
                path = path.line_to(pt(*x, g.y(clip(gain_at(&limit, *hz, sr)))));
            }
            s.solid(path.close(), alpha(VIOLET, 0.14));
        }
        let selected = self.selected(f);
        if live(selected) {
            let mut path = Path::new().move_to(pt(plot.x, g.mid()));
            for (x, hz) in xs.iter().zip(&hzs) {
                path = path.line_to(pt(*x, g.y(clip(gain_at(&statics[selected], *hz, sr)))));
            }
            s.solid(path.line_to(pt(plot.x + plot.w, g.mid())).close(), alpha(COLORS[selected], 0.2));
        }
        let sum = |sts: &[([Stage; MAX_STAGES], usize)]| -> Vec<Pt> {
            xs.iter()
                .zip(&hzs)
                .map(|(x, hz)| {
                    let d: f64 = (0..BANDS).filter(|&k| live(k)).map(|k| gain_at(&sts[k], *hz, sr)).sum();
                    pt(*x, g.y(clip(d)))
                })
                .collect()
        };
        if bypassed {
            s.stroke(Path::new().move_to(pt(plot.x, g.mid())).line_to(pt(plot.x + plot.w, g.mid())), Stroke::new(DIM, 1.5));
        } else {
            let moving = (0..BANDS).any(|k| live(k) && offset(k).abs() > 0.05);
            let flat = sum(&statics);
            s.stroke(Path::polyline(&flat), Stroke::round(if moving { alpha(INK, 0.35) } else { Color::rgba(0.9, 0.93, 0.97, 1.0) }, 2.0));
            if moving {
                let dynamic: Vec<_> = (0..BANDS)
                    .map(|k| stages(&Shape { gain: snaps[k].shape.gain + offset(k), ..snaps[k].shape }, sr))
                    .collect();
                s.stroke(Path::polyline(&sum(&dynamic)), Stroke::round(Color::rgba(0.76, 0.70, 1.0, 1.0), 2.0));
            }
        }

        // The nodes.
        for k in (0..BANDS).filter(|&k| snaps[k].used) {
            let sn = &snaps[k];
            let at = g.node(&sn.shape);
            let c = alpha(COLORS[k], if sn.on { 1.0 } else { 0.35 });
            if k == selected {
                if sn.shape.kind.has_gain() {
                    let y = g.clamp_y(g.y(sn.shape.gain + sn.range));
                    let hx = at.x + HANDLE_DX;
                    s.stroke(Path::new().move_to(pt(at.x + NODE_R, at.y)).line_to(pt(hx, at.y)).line_to(pt(hx, y)), Stroke::new(alpha(VIOLET, 0.7), 1.5));
                    s.solid(Path::circle(pt(hx, y), HANDLE_R - 1.5), VIOLET);
                    if sn.on && offset(k).abs() > 0.05 {
                        s.stroke(Path::circle(pt(at.x, g.clamp_y(g.y(sn.shape.gain + offset(k)))), 11.0), Stroke::new(Color::rgba(0.76, 0.70, 1.0, 1.0), 2.0));
                    }
                }
                let qx = at.x - HANDLE_DX;
                s.stroke(Path::circle(pt(qx, at.y), HANDLE_R - 1.5), Stroke::new(alpha(INK, 0.8), 1.5));
                s.text_in(pt(qx, at.y - 10.0), "Q", ty.caption_size, alpha(INK, 0.7), ty.caption);
                s.stroke(Path::circle(at, NODE_R + 3.5), Stroke::new(c, 2.0));
            } else if sn.on && sn.range != 0.0 && sn.shape.kind.has_gain() {
                let y = g.clamp_y(g.y(sn.shape.gain + sn.range));
                s.stroke(Path::new().move_to(at).line_to(pt(at.x, y)), Stroke::new(alpha(VIOLET, 0.6), 2.0));
                fill_rect(s, Rect { x: at.x - 4.0, y: y - 1.5, w: 8.0, h: 3.0 }, VIOLET);
            }
            s.solid(Path::circle(at, NODE_R - 1.5), c);
            s.text_in(pt(at.x, at.y + 3.2), NUMBERS[k], ty.caption_size + 0.5, Color::rgba(0.03, 0.04, 0.07, 1.0), ty.caption);
            if sn.solo {
                s.text_in(pt(at.x, at.y - NODE_R - 8.0), "SOLO", ty.caption_size, COLORS[k], ty.caption);
            }
        }

        // The band panel: the selected band, its dynamics, the focus, as dials.
        let has_gain = sn_has_gain(&snaps[selected]);
        let kind_name = TYPE_NAMES[(snaps[selected].shape.kind as usize).min(5)];
        group_title(s, f.theme, dial_cell(r, 0), &format!("{} · {kind_name}", BAND_NAMES[selected]), COLORS[selected]);
        group_title(s, f.theme, dial_cell(r, 3), if has_gain { "DYNAMICS" } else { "DYNAMICS · BELLS AND SHELVES" }, alpha(VIOLET, if has_gain { 1.0 } else { 0.5 }));
        group_title(s, f.theme, dial_cell(r, 7), "RESONANCE FOCUS", alpha(PINK, if res_on { 1.0 } else { 0.5 }));
        let rule_x = dial_cell(r, 3).x - GROUP_GAP / 2.0;
        let cell = dial_cell(r, 0);
        fill_rect(s, Rect { x: rule_x, y: cell.y - GROUP_H + 2.0, w: 1.0, h: cell.h + GROUP_H - 6.0 }, LINE);
        for (i, (bind, color)) in self.dials(f).into_iter().enumerate() {
            let dim = (i == 1 && !has_gain) || ((3..=6).contains(&i) && !has_gain) || (i >= 7 && !res_on);
            draw_dial(s, f, dial_cell(r, i), bind, DIAL_LABELS[i], color, if dim { Look::Dim } else { Look::Rest });
        }
        let hint = "CLICK A NODE · DRAG IT · LEFT HANDLE Q · RIGHT HANDLE DYNAMIC RANGE";
        let hint_font = ty.caption.align(TextAlign::Right);
        s.text_in(pt(plot.x + plot.w - 8.0, plot.y + plot.h - 8.0), hint, ty.caption_size, alpha(DIM, 0.8), hint_font);

        // The readout: the selected band, and the state.
        let tl = ty.value.align(TextAlign::Left);
        let sn = &snaps[selected];
        if sn.used {
            let sl = &self.slots[selected];
            let text = |b: Bind| f.controller.value_text(b.id);
            let mut line = format!("{}  {}  {}", BAND_NAMES[selected], TYPE_NAMES[(sn.shape.kind as usize).min(5)], text(sl.freq));
            if sn.shape.kind.has_gain() {
                line += &format!("  {}", text(sl.gain));
            }
            line += &format!("  Q {}", text(sl.q));
            if sn.shape.kind.has_gain() && sn.range != 0.0 {
                line += &format!("  DYN {}", text(sl.range));
            }
            if !sn.on {
                line += "  (OFF)";
            }
            s.text_in(pt(plot.x + 8.0, plot.y + 14.0), line, ty.value_size, alpha(COLORS[selected], 0.95), tl);
        } else if !(0..BANDS).any(|k| snaps[k].used) {
            s.text_in(pt(plot.x + plot.w / 2.0, g.mid() - 24.0), "NO BANDS · CLICK + ADD BELOW, THEN DRAG ITS NODE", ty.value_size, DIM, ty.value);
        }
        let state = if bypassed {
            Some(("BYPASSED", DIM))
        } else if res_on && val(f, self.delta) >= 0.5 {
            Some(("Δ LISTEN · ONLY WHAT RESONANCE CONTROL REMOVES", PINK))
        } else {
            None
        };
        if let Some((text, c)) = state {
            s.text_in(pt(plot.x + 8.0, plot.y + plot.h - 8.0), text, ty.value_size, c, tl);
        }
    }

    fn grabs(&self, r: Rect, f: &Frame<'_>, out: &mut Vec<Grab>) {
        let g = Geo::of(r, f);
        for (i, (bind, _)) in self.dials(f).into_iter().enumerate() {
            out.push(Grab { area: Area::Rect(dial_hit(dial_cell(r, i))), gesture: Gesture::Rotary { bind, travel: TRAVEL } });
        }
        if val(f, self.resonance) >= 0.5 {
            let travel = 0.5 * g.plot.w;
            let lo = val(f, self.low);
            out.push(Grab { area: Area::Rect(self.focus_handle(&g, lo)), gesture: Gesture::Rotary { bind: self.low, travel } });
            let hi = val(f, self.high);
            out.push(Grab { area: Area::Rect(self.focus_handle(&g, hi)), gesture: Gesture::Rotary { bind: self.high, travel } });
        }
        let selected = self.selected(f);
        for k in (0..BANDS).filter(|&k| k != selected) {
            let sn = self.snap(f, k);
            if sn.used {
                out.push(Grab { area: Area::Circle { c: g.node(&sn.shape), r: NODE_R }, gesture: Gesture::Page { key: BAND_KEY, page: k as u32 } });
            }
        }
        let sn = self.snap(f, selected);
        if !sn.used {
            return;
        }
        let sl = self.slots[selected];
        let at = g.node(&sn.shape);
        out.push(Grab { area: Area::Circle { c: pt(at.x - HANDLE_DX, at.y), r: HANDLE_R }, gesture: Gesture::Rotary { bind: sl.q, travel: 140.0 } });
        if sn.shape.kind.has_gain() {
            let y = g.clamp_y(g.y(sn.shape.gain + sn.range));
            let travel = 48.0 * g.plot.h / (2.0 * g.scale);
            out.push(Grab { area: Area::Circle { c: pt(at.x + HANDLE_DX, y), r: HANDLE_R }, gesture: Gesture::Rotary { bind: sl.range, travel } });
        }
        let y = if sn.shape.kind.has_gain() { sl.gain } else { sl.q };
        out.push(Grab { area: Area::Circle { c: at, r: NODE_R }, gesture: Gesture::Pad { x: sl.freq, y, area: g.pad(sn.shape.kind) } });
    }

    fn reads(&self) -> Reads {
        let mut params = Vec::new();
        for s in &self.slots {
            params.extend([s.used, s.on, s.kind, s.freq, s.gain, s.q, s.slope, s.solo, s.range, s.threshold, s.attack, s.release]);
        }
        params.extend([self.resonance, self.low, self.high, self.delta, self.bypass]);
        Reads::params(&params)
    }

    fn animating(&self, _f: &Frame<'_>) -> bool {
        true
    }
}
