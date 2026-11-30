//! The stage — the main view, usable by anyone. On top, what it is
//! doing in plain words ("Slow, deep throb · harmonic"). Under it the
//! wave itself, big and live: the gain over the last few cycles
//! scrolling right to left, now at the right edge, one coloured trace a
//! channel (or a band, in HARMONIC and SPIRAL); drag up or down on it
//! for more or less. Then:
//! * seven big mode buttons, each with what it does in two words;
//! * two big sliders, RATE and DEPTH: press anywhere on one to set it
//!   (with SYNC on, RATE picks a note value);
//! * quick buttons: Slow / Medium / Fast, Sync, Gentle / Deep / Full,
//!   Start over.
//!
//! The face runtime has no "set this value" button for a continuous
//! parameter, so the sliders and quick buttons are pads whose other axis
//! holds the other parameter where it is ([`super::fixed`]). "Start
//! over" is a preset step that always lands on preset 0 (INIT).

use stave::face::{leaf, Area, Gesture, Grab, Part};
use stave::prelude::*;

use super::{alpha, mono, pad_area, plain, sans, AMBER, DIM, INK, LINE, PINK, RAISE, TEAL, VIOLET, WELL};
use crate::engine::wave::periodic;
use crate::engine::{ShiverTaps, POINTS, TRACES};
use crate::params::{ShiverParams, AMPLITUDE, BIAS, CHOP, DIVISIONS, HARMONIC, MODES, MODE_COUNT, PAN, SPIRAL, WARBLE};

pub(super) const W: f64 = 960.0;
pub(super) const H: f64 = 482.0;
const SAY_H: f64 = 78.0;
const SCOPE_H: f64 = 190.0;
const MODES_TOP: f64 = SAY_H + SCOPE_H + 12.0;
const MODES_H: f64 = 62.0;
const SLIDERS_TOP: f64 = MODES_TOP + MODES_H + 12.0;
const SLIDER_TRACK: f64 = 22.0;
const QUICK_TOP: f64 = SLIDERS_TOP + 66.0;
const QUICK_H: f64 = 48.0;
/// A drag this far up the display sweeps the depth.
const SCOPE_TRAVEL: f64 = 240.0;

/// What each mode does, in two words.
const HINTS: [&str; MODE_COUNT] = ["clean throb", "tubes breathing", "tone takes turns", "side to side", "rises forever", "rhythm steps", "tape wobble"];
/// Slow / Medium / Fast: free (Hz) and synced (DIVISIONS index).
const QUICK_HZ: [f64; 3] = [1.0, 4.0, 9.0];
const QUICK_DIV: [u32; 3] = [5, 8, 11];
/// Gentle / Deep / Full.
const QUICK_DEPTH: [f64; 3] = [0.3, 0.65, 1.0];
/// SPIRAL's band colours, bottom to top.
const BANDS: [Color; 5] = [VIOLET, PINK, AMBER, TEAL, Color::rgba(0.42, 0.72, 1.0, 1.0)];

struct Stage {
    mode: Bind,
    rate: Bind,
    sync: Bind,
    division: Bind,
    depth: Bind,
    shape: Bind,
    lean: Bind,
    stereo: Bind,
    optical: Bind,
    direction: Bind,
    bypass: Bind,
    /// Slow / Medium / Fast as normalized rates.
    quick_rate: [f64; 3],
}

pub(super) fn node(p: &ShiverParams) -> FaceNode {
    let stage = Stage {
        mode: p.mode.bind(),
        rate: p.rate.bind(),
        sync: p.sync.bind(),
        division: p.division.bind(),
        depth: p.depth.bind(),
        shape: p.shape.bind(),
        lean: p.lean.bind(),
        stereo: p.stereo.bind(),
        optical: p.optical.bind(),
        direction: p.direction.bind(),
        bypass: p.bypass.bind(),
        quick_rate: QUICK_HZ.map(|hz| p.rate.range().normalize(hz)),
    };
    leaf(stage, W, H).id("stage")
}

/// A division's normalized value.
fn division_n(k: u32) -> f64 {
    f64::from(k) / (DIVISIONS.len() - 1) as f64
}

/// Where everything sits for the part's rect `r`.
#[derive(Copy, Clone)]
struct Geo {
    r: Rect,
}

impl Geo {
    fn scope(&self) -> Rect {
        Rect { x: self.r.x + 16.0, y: self.r.y + SAY_H, w: self.r.w - 32.0, h: SCOPE_H }
    }

    /// The seven mode buttons.
    fn modes(&self) -> [Rect; MODE_COUNT] {
        const GAP: f64 = 8.0;
        let bw = (self.r.w - 32.0 - 6.0 * GAP) / 7.0;
        core::array::from_fn(|i| Rect { x: self.r.x + 16.0 + i as f64 * (bw + GAP), y: self.r.y + MODES_TOP, w: bw, h: MODES_H })
    }

    /// The two sliders' tracks: RATE, DEPTH.
    fn sliders(&self) -> [Rect; 2] {
        const GAP: f64 = 40.0;
        let w = (self.r.w - 32.0 - GAP) / 2.0;
        let y = self.r.y + SLIDERS_TOP + 26.0;
        core::array::from_fn(|i| Rect { x: self.r.x + 16.0 + i as f64 * (w + GAP), y, w, h: SLIDER_TRACK })
    }

    /// A slider's reach: its label row and a margin round its track.
    fn reach(t: Rect) -> Rect {
        Rect { x: t.x - 12.0, y: t.y - 26.0, w: t.w + 24.0, h: t.h + 34.0 }
    }

    /// The quick buttons: (label, rect), in two groups of four.
    fn quick(&self) -> [(&'static str, Rect); 8] {
        const GAP: f64 = 8.0;
        const GROUP: f64 = 40.0;
        let bw = (self.r.w - 32.0 - 6.0 * GAP - GROUP) / 8.0;
        let labels = ["Slow", "Medium", "Fast", "Sync", "Gentle", "Deep", "Full", "Start over"];
        core::array::from_fn(|i| {
            let x = self.r.x + 16.0 + i as f64 * bw + (i - i / 4) as f64 * GAP + (i / 4) as f64 * GROUP;
            (labels[i], Rect { x, y: self.r.y + QUICK_TOP, w: bw, h: QUICK_H })
        })
    }
}

/// How fast, in words.
fn speed_word(hz: f64) -> &'static str {
    match hz {
        h if h < 0.8 => "Very slow",
        h if h < 2.0 => "Slow",
        h if h < 4.5 => "Steady",
        h if h < 8.0 => "Fast",
        _ => "Very fast",
    }
}

/// What it is doing, in plain words: "Slow, deep throb · harmonic".
pub fn say(mode: usize, hz: f64, depth: f64, shape: f64) -> String {
    let what = ["volume", "tube bias", "harmonic", "pan", "spiral", "chop", "tape"][mode.min(MODE_COUNT - 1)];
    if depth < 0.02 {
        return format!("Still · {what}");
    }
    let how = match depth {
        d if d < 0.3 => "gentle",
        d if d < 0.7 => "deep",
        _ => "full",
    };
    let noun = match mode {
        AMPLITUDE | BIAS | HARMONIC if shape > 0.75 => "pulse",
        PAN => "sway",
        SPIRAL => "swirl",
        CHOP => "steps",
        WARBLE => "warble",
        _ => "throb",
    };
    format!("{}, {how} {noun} · {what}", speed_word(hz))
}

/// The shape, in a word.
fn shape_word(shape: f64) -> &'static str {
    match shape {
        s if s < 0.12 => "sine",
        s if s < 0.38 => "rounded",
        s if s < 0.62 => "triangle",
        s if s < 0.88 => "squared",
        _ => "square",
    }
}

fn rrect(x: f64, y: f64, w: f64, h: f64, rad: f64) -> Path {
    rrect_path(Rect { x, y, w, h }, rad)
}

/// A glowing polyline through `pts`.
fn trace(s: &mut Scene, pts: &[Pt], col: Color, bright: f64) {
    if pts.len() < 2 {
        return;
    }
    let mut path = Path::new().move_to(pts[0]);
    for p in &pts[1..] {
        path = path.line_to(*p);
    }
    s.stroke(path.clone(), Stroke::round(alpha(col, 0.10 * bright), 9.0));
    s.stroke(path.clone(), Stroke::round(alpha(col, 0.25 * bright), 4.5));
    s.stroke(path, Stroke::round(alpha(col, bright), 2.0));
}

impl Stage {
    /// The traces the mode shows, their colours and names.
    fn traces(mode: usize, stereo: f64) -> (usize, [Color; TRACES], [&'static str; TRACES]) {
        match mode {
            HARMONIC => (2, [AMBER, TEAL, INK, INK, INK], ["LOW", "HIGH", "", "", ""]),
            SPIRAL => (5, BANDS, ["LOW", "", "", "", "HIGH"]),
            PAN => (2, [TEAL, VIOLET, INK, INK, INK], ["LEFT", "RIGHT", "", "", ""]),
            _ if stereo > 0.5 => (2, [TEAL, VIOLET, INK, INK, INK], ["LEFT", "RIGHT", "", "", ""]),
            _ => (1, [TEAL, INK, INK, INK, INK], ["", "", "", "", ""]),
        }
    }

    fn paint_scope(&self, g: &Geo, f: &Frame<'_>, s: &mut Scene, mode: usize, depth: f64) {
        let sc = g.scope();
        s.solid(rrect_path(sc, 12.0), Color::rgba(0.02, 0.027, 0.047, 1.0));
        s.stroke(rrect_path(sc, 12.0), Stroke::new(LINE, 1.0));
        let plot = Rect { x: sc.x + 56.0, y: sc.y + 34.0, w: sc.w - 72.0, h: sc.h - 50.0 };
        let y_of = |v: f64| plot.y + plot.h * (1.0 - v.clamp(0.0, 1.05) / 1.05);
        for (v, name) in [(1.0, "FULL"), (0.5, "HALF"), (0.0, "OFF")] {
            let y = y_of(v);
            s.solid(Path::rect(pt(plot.x, y), plot.w, 1.0), if v == 0.5 { alpha(LINE, 0.6) } else { LINE });
            s.text_in(pt(sc.x + 14.0, y + 4.0), name, 10.0, DIM, sans(700).tracking(0.1).align(TextAlign::Left));
        }

        // The output's level, faint, under the traces.
        let mut level = [0.0f32; stave::telemetry::CAPTURE_LEN];
        let n_level = f.controller.capture(1, &mut level);
        let dx = plot.w / (POINTS - 1) as f64;
        if n_level >= POINTS {
            for (i, v) in level[..POINTS].iter().enumerate() {
                let h = (f64::from(*v).clamp(0.0, 1.0)).sqrt() * plot.h * 0.45;
                if h > 0.5 {
                    s.solid(Path::rect(pt(plot.x + i as f64 * dx - dx * 0.4, plot.y + plot.h - h), dx * 0.8, h), alpha(INK, 0.06));
                }
            }
        }

        let stereo = plain(f, self.stereo);
        let (count, colours, names) = Self::traces(mode, stereo);
        let mut buf = [0.0f32; stave::telemetry::CAPTURE_LEN];
        let n = f.controller.capture(0, &mut buf);
        let live = n >= count * POINTS;
        if !live {
            // Nothing captured yet: the wave the knobs describe, three cycles.
            let (shape, lean) = (plain(f, self.shape), plain(f, self.lean));
            for (i, v) in buf[..POINTS].iter_mut().enumerate() {
                let phase = (3.0 * i as f64 / (POINTS - 1) as f64).fract();
                *v = (1.0 - depth * (1.0 - periodic(phase, shape, lean, 0.004))) as f32;
            }
        }
        let shown = if live { count } else { 1 };
        for t in (0..shown).rev() {
            let pts: Vec<Pt> = buf[t * POINTS..(t + 1) * POINTS].iter().enumerate().map(|(i, v)| pt(plot.x + i as f64 * dx, y_of(f64::from(*v)))).collect();
            trace(s, &pts, colours[t], if mode == SPIRAL { 0.85 } else { 1.0 });
        }
        // Now: the right edge.
        if live {
            for t in 0..shown {
                let v = f64::from(buf[(t + 1) * POINTS - 1]);
                s.solid(Path::circle(pt(plot.x + plot.w, y_of(v)), 5.0), colours[t]);
            }
        }
        s.text_in(pt(plot.x + plot.w, sc.y + 20.0), "NOW", 10.0, DIM, sans(700).tracking(0.1).align(TextAlign::Right));
        s.text_in(pt(plot.x, sc.y + 20.0), "LEVEL OVER TIME", 10.0, DIM, sans(700).tracking(0.1).align(TextAlign::Left));
        // The legend.
        let mut x = plot.x + plot.w - 60.0;
        for t in (0..count).rev() {
            if names[t].is_empty() {
                continue;
            }
            let w = 8.0 * names[t].len() as f64 + 18.0;
            x -= w;
            s.solid(Path::circle(pt(x, sc.y + 16.5), 4.0), colours[t]);
            s.text_in(pt(x + 8.0, sc.y + 20.0), names[t], 10.0, colours[t], sans(700).tracking(0.1).align(TextAlign::Left));
        }
        if mode == SPIRAL {
            let up = plain(f, self.direction) < 0.5;
            s.text_in(pt(x - 16.0, sc.y + 20.0), if up { "CLIMBING" } else { "FALLING" }, 10.0, DIM, sans(700).tracking(0.1).align(TextAlign::Right));
        }
    }
}

impl Part for Stage {
    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        let g = Geo { r };
        let mode = (plain(f, self.mode).round() as usize).min(MODE_COUNT - 1);
        let (depth, shape, rate) = (plain(f, self.depth), plain(f, self.shape), plain(f, self.rate));
        let sync = plain(f, self.sync) >= 0.5;
        let division = (plain(f, self.division).round() as usize).min(DIVISIONS.len() - 1);
        let tapped = f.tap(ShiverTaps::HZ);
        let hz = if sync && tapped.is_finite() && tapped > 0.0 { tapped } else { rate };
        let bypass = plain(f, self.bypass) >= 0.5;

        // The readout.
        let cx = r.x + r.w / 2.0;
        let words = if bypass { "Effect off".to_string() } else { say(mode, hz, depth, shape) };
        s.text_in(pt(cx, r.y + 38.0), &words, 30.0, if bypass { AMBER } else { INK }, sans(700));
        let rate_text = if sync { format!("{} note · {hz:.2} Hz", DIVISIONS[division]) } else { format!("{hz:.2} Hz") };
        let optical = mode == AMPLITUDE && plain(f, self.optical) >= 0.5;
        let detail = format!("{rate_text} · {}{}", shape_word(shape), if optical { " · optical" } else { "" });
        s.text_in(pt(cx, r.y + 64.0), &detail, 15.0, DIM, sans(500));

        self.paint_scope(&g, f, s, mode, depth);

        // The mode buttons, the chosen one lit.
        for (i, b) in g.modes().into_iter().enumerate() {
            let on = i == mode;
            let path = rrect_path(b, 12.0);
            s.solid(path.clone(), if on { alpha(AMBER, 0.12) } else { RAISE });
            s.stroke(path, Stroke::new(if on { AMBER } else { LINE }, 2.0));
            s.text_in(pt(b.x + b.w / 2.0, b.y + 28.0), MODES[i], 14.0, if on { AMBER } else { INK }, sans(800).tracking(0.06));
            s.text_in(pt(b.x + b.w / 2.0, b.y + 47.0), HINTS[i], 11.0, if on { alpha(AMBER, 0.8) } else { DIM }, sans(500));
        }

        // The sliders: click anywhere to set.
        let sliders = g.sliders();
        let rate_value = if sync { DIVISIONS[division].to_string() } else { format!("{rate:.2} Hz") };
        let rate_n = if sync { division_n(division as u32) } else { f.value(self.rate) };
        for (i, (name, value, n, col)) in
            [(if sync { "RATE · NOTE" } else { "RATE" }, rate_value, rate_n, TEAL), ("DEPTH", format!("{:.0}%", depth * 100.0), f.value(self.depth), PINK)].into_iter().enumerate()
        {
            let t = sliders[i];
            s.text_in(pt(t.x, t.y - 10.0), name, 12.0, DIM, sans(700).tracking(0.12).align(TextAlign::Left));
            s.text_in(pt(t.x + t.w, t.y - 10.0), &value, 15.0, INK, mono(600).align(TextAlign::Right));
            s.solid(rrect(t.x, t.y, t.w, t.h, t.h / 2.0), WELL);
            s.stroke(rrect(t.x, t.y, t.w, t.h, t.h / 2.0), Stroke::new(LINE, 1.0));
            let x = t.x + t.w * n.clamp(0.0, 1.0);
            if x - t.x > 0.5 {
                s.solid(rrect(t.x, t.y + 3.0, x - t.x, t.h - 6.0, (t.h - 6.0) / 2.0), alpha(col, 0.45));
            }
            let ticks = if i == 0 && sync { DIVISIONS.len() - 1 } else { 4 };
            for k in 0..=ticks {
                let tx = t.x + t.w * k as f64 / ticks as f64;
                s.solid(Path::rect(pt(tx - 0.5, t.y + t.h + 4.0), 1.0, 4.0), LINE);
            }
            s.solid(Path::circle(pt(x, t.y + t.h / 2.0), t.h / 2.0 + 4.0), INK);
            s.solid(Path::circle(pt(x, t.y + t.h / 2.0), 4.0), col);
        }

        // The quick buttons, the chosen one lit.
        let near = |a: f64, b: f64| (a - b).abs() < 0.02 * b.max(0.05);
        let speed_on = |k: usize| if sync { division == QUICK_DIV[k] as usize } else { near(rate, QUICK_HZ[k]) };
        let on = [speed_on(0), speed_on(1), speed_on(2), sync, near(depth, QUICK_DEPTH[0]), near(depth, QUICK_DEPTH[1]), near(depth, QUICK_DEPTH[2]), false];
        for (i, (label, b)) in g.quick().into_iter().enumerate() {
            let path = rrect_path(b, 12.0);
            s.solid(path.clone(), RAISE);
            let (edge, ink) = if on[i] { (AMBER, AMBER) } else if i == 7 { (LINE, DIM) } else { (LINE, INK) };
            s.stroke(path, Stroke::new(edge, 2.0));
            s.text_in(pt(b.x + b.w / 2.0, b.y + b.h / 2.0 + 5.5), label, 16.0, ink, sans(700));
        }
    }

    fn grabs(&self, r: Rect, f: &Frame<'_>, out: &mut Vec<Grab>) {
        let g = Geo { r };
        let sync = plain(f, self.sync) >= 0.5;
        let (nr, nd) = (f.value(self.rate), f.value(self.depth));
        let speed = if sync { self.division } else { self.rate };

        // The display: drag up for more.
        out.push(Grab { area: Area::Rect(g.scope()), gesture: Gesture::Rotary { bind: self.depth, travel: SCOPE_TRAVEL } });
        for (i, b) in g.modes().into_iter().enumerate() {
            out.push(Grab { area: Area::Rect(b), gesture: Gesture::Choose { bind: self.mode, step: i as u32 } });
        }
        // The sliders: the x of the press is the value; the other
        // parameter is held where it is.
        let [rt, dt] = g.sliders();
        out.push(Grab { area: Area::Rect(Geo::reach(rt)), gesture: Gesture::Pad { x: speed, y: self.depth, area: pad_area(None, nd, rt) } });
        out.push(Grab { area: Area::Rect(Geo::reach(dt)), gesture: Gesture::Pad { x: self.depth, y: self.rate, area: pad_area(None, nr, dt) } });

        // Slow / Medium / Fast: x holds the depth, y sets the speed.
        let quick = g.quick();
        let none = Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
        for k in 0..3 {
            let n = if sync { division_n(QUICK_DIV[k]) } else { self.quick_rate[k] };
            out.push(Grab { area: Area::Rect(quick[k].1), gesture: Gesture::Pad { x: self.depth, y: speed, area: pad_area(Some(nd), n, none) } });
        }
        out.push(Grab { area: Area::Rect(quick[3].1), gesture: Gesture::Latch { bind: self.sync } });
        // Gentle / Deep / Full: x holds the rate, y sets the depth.
        for k in 0..3 {
            out.push(Grab { area: Area::Rect(quick[4 + k].1), gesture: Gesture::Pad { x: self.rate, y: self.depth, area: pad_area(Some(nr), QUICK_DEPTH[k], none) } });
        }
        // Start over: a preset step that lands on preset 0 from anywhere.
        let delta = f.controller.preset().map_or(1, |k| -(k as i32));
        out.push(Grab { area: Area::Rect(quick[7].1), gesture: Gesture::Preset { delta } });
    }

    fn reads(&self) -> Reads {
        Reads::params(&[self.mode, self.rate, self.sync, self.division, self.depth, self.shape, self.lean, self.stereo, self.optical, self.direction, self.bypass])
            .and_taps(ShiverTaps::ALL)
    }

    /// The wave scrolls whenever it moves.
    fn animating(&self, f: &Frame<'_>) -> bool {
        plain(f, self.depth) > 0.0 && plain(f, self.bypass) < 0.5
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: Rect = Rect { x: 0.0, y: 0.0, w: W, h: H };

    #[test]
    fn the_layout_stacks() {
        let g = Geo { r: R };
        assert!(g.scope().y + g.scope().h < g.modes()[0].y);
        assert!(g.modes()[0].y + MODES_H < Geo::reach(g.sliders()[0]).y);
        let reach = Geo::reach(g.sliders()[0]);
        assert!(reach.y + reach.h <= g.quick()[0].1.y);
        assert!(reach.x + reach.w < Geo::reach(g.sliders()[1]).x);
        let last = g.quick()[7].1;
        assert!((last.x + last.w - (W - 16.0)).abs() < 1e-9 && last.y + last.h <= H);
        let m = g.modes()[6];
        assert!((m.x + m.w - (W - 16.0)).abs() < 1e-9);
    }

    #[test]
    fn plain_words() {
        assert_eq!(say(HARMONIC, 1.5, 0.6, 0.0), "Slow, deep throb · harmonic");
        assert_eq!(say(AMPLITUDE, 6.0, 1.0, 1.0), "Fast, full pulse · volume");
        assert_eq!(say(SPIRAL, 0.5, 0.2, 0.0), "Very slow, gentle swirl · spiral");
        assert_eq!(say(PAN, 3.0, 0.0, 0.0), "Still · pan");
    }
}
