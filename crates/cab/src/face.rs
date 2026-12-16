//! The CAB page's own parts: the cabinet window (what sounds, and the
//! LOAD button that opens a file), and the response screen (the
//! cabinet's level-matched frequency response through the cuts).

use std::sync::Arc;

use stave::face::part::Bake;
use stave::face::{leaf, Area, Gesture, Grab, OpenFile, Part};
use stave::prelude::*;

use crate::impulse::{curve_frequency, CURVE_HIGH_HZ, CURVE_LOW_HZ, CURVE_POINTS};
use crate::{CabLibrary, USER};

/// The file types LOAD offers.
pub const IR_FILES: &[&str] = &["wav", "aif", "aiff"];

const LIP: f64 = 5.0;
const RADIUS: f64 = 6.0;
/// A load that failed.
const WARN: Color = Color::rgba(1.0, 0.45, 0.32, 1.0);
/// LOAD's legend: light print on the dark key.
const KEY_INK: Color = Color::rgba(0.92, 0.90, 0.86, 1.0);

fn alpha(c: Color, a: f64) -> Color {
    Color::rgba(c.r, c.g, c.b, c.a * a)
}

fn inset(r: Rect, by: f64) -> Rect {
    Rect { x: r.x + by, y: r.y + by, w: r.w - 2.0 * by, h: r.h - 2.0 * by }
}

/// `text` cut to `chars` characters.
fn fit(text: &str, chars: usize) -> String {
    if text.chars().count() <= chars {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(chars.saturating_sub(1)).collect::<String>())
    }
}

// ------------------------------------------------------------- window

/// The cabinet window: a glass readout naming the response that sounds
/// (or why a file did not load), with LOAD at its right end.
pub struct CabWindow {
    library: Arc<CabLibrary>,
    open: OpenFile,
    /// The tap the loader counts its changes on.
    changes: TapId,
}

pub const WINDOW_W: f64 = 296.0;
pub const WINDOW_H: f64 = 40.0;
const LOAD_W: f64 = 64.0;

impl CabWindow {
    /// The window over `library`; LOAD opens a file and moves `ir` to
    /// USER; repainted when the loader's `changes` tap moves.
    pub fn node(library: &Arc<CabLibrary>, ir: Bind, changes: TapId) -> FaceNode {
        let target = library.clone();
        let open = OpenFile::new("Load impulse response", IR_FILES, move |path| target.choose(path)).selecting(ir, USER);
        leaf(CabWindow { library: library.clone(), open, changes }, WINDOW_W, WINDOW_H)
    }

    fn glass(r: Rect) -> Rect {
        Rect { x: r.x + LIP, y: r.y + LIP, w: r.w - 2.0 * LIP - LOAD_W - 8.0, h: r.h - 2.0 * LIP }
    }

    fn button(r: Rect) -> Rect {
        Rect { x: r.x + r.w - LOAD_W, y: r.y + LIP, w: LOAD_W, h: r.h - 2.0 * LIP }
    }
}

impl Part for CabWindow {
    fn bake(&self, r: Rect, cx: &mut Bake<'_>) {
        bake_window(cx, Self::glass(r), RADIUS, LIP);
    }

    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        let th = f.theme;
        let ty = &th.typography;
        let ph = th.palette.phosphor;
        let g = Self::glass(r);
        let status = self.library.status();
        let left = Font::new(Family::Sans, 650).tracking(0.08).align(TextAlign::Left);
        let chars = ((g.w - 24.0) / 7.6) as usize;
        let (text, color) = match &status.error {
            Some(e) => (format!("CAN'T LOAD · {e}"), WARN),
            None if status.cut => (format!("{} · CUT TO 2 S", status.name), ph),
            None => (status.name.clone(), ph),
        };
        s.text_in(pt(g.x + 12.0, g.y + g.h / 2.0 + 4.5), fit(&text.to_uppercase(), chars), 12.0, color, left);
        glass_over(f, s, g, RADIUS);

        // LOAD: a flat key with a folder glyph.
        let b = Self::button(r);
        let hot = f.focus.hover || f.focus.active;
        // A dark key like the window beside it, on any faceplate.
        s.solid(rrect_path(b, RADIUS), th.palette.screen);
        s.stroke(rrect_path(inset(b, 0.5), RADIUS), Stroke::round(if hot { th.palette.phosphor } else { Color::rgba(1.0, 1.0, 1.0, 0.16) }, 1.0));
        let ink = if hot { th.palette.phosphor } else { KEY_INK };
        let (fx, fy) = (b.x + 14.0, b.y + b.h / 2.0);
        let folder = Path::new()
            .move_to(pt(fx - 6.0, fy - 4.0))
            .line_to(pt(fx - 2.0, fy - 4.0))
            .line_to(pt(fx - 0.5, fy - 2.5))
            .line_to(pt(fx + 6.0, fy - 2.5))
            .line_to(pt(fx + 6.0, fy + 4.5))
            .line_to(pt(fx - 6.0, fy + 4.5))
            .close();
        s.stroke(folder, Stroke::round(ink, 1.3));
        s.text_in(pt(b.x + 24.0, fy + 3.5), "LOAD", ty.legend_size, ink, ty.legend.align(TextAlign::Left));
    }

    fn grabs(&self, r: Rect, _f: &Frame<'_>, out: &mut Vec<Grab>) {
        out.push(Grab { area: Area::Rect(Self::button(r)), gesture: Gesture::Open(self.open.clone()) });
    }

    fn reads(&self) -> Reads {
        Reads::taps(&[self.changes])
    }

    fn id(&self) -> Option<PartId> {
        Some(PartId::Name("cab window"))
    }
}

// ------------------------------------------------------------- screen

/// The response screen: the cabinet's level-matched response through the
/// LOW and HIGH cuts, on a log axis from 30 Hz to 18 kHz.
pub struct ResponseScreen {
    library: Arc<CabLibrary>,
    /// CAB on, LOW CUT, HIGH CUT, in that order (`Frame::param`).
    binds: [Bind; 3],
    changes: TapId,
}

pub const SCREEN_W: f64 = 296.0;
pub const SCREEN_H: f64 = 112.0;
/// The plot's span, dB.
const TOP_DB: f64 = 12.0;
const FLOOR_DB: f64 = -30.0;

impl ResponseScreen {
    pub fn node(library: &Arc<CabLibrary>, on: Bind, low: Bind, high: Bind, changes: TapId) -> FaceNode {
        leaf(ResponseScreen { library: library.clone(), binds: [on, low, high], changes }, SCREEN_W + 2.0 * LIP, SCREEN_H + 2.0 * LIP)
    }

    fn glass(r: Rect) -> Rect {
        inset(r, LIP)
    }

    /// The plot area inside the glass: room for the axis labels below.
    fn plot(g: Rect) -> Rect {
        Rect { x: g.x + 10.0, y: g.y + 10.0, w: g.w - 20.0, h: g.h - 30.0 }
    }

    fn x_of(p: Rect, hz: f64) -> f64 {
        let t = (hz / f64::from(CURVE_LOW_HZ)).ln() / (f64::from(CURVE_HIGH_HZ) / f64::from(CURVE_LOW_HZ)).ln();
        p.x + t.clamp(0.0, 1.0) * p.w
    }

    fn y_of(p: Rect, db: f64) -> f64 {
        p.y + ((TOP_DB - db) / (TOP_DB - FLOOR_DB)).clamp(0.0, 1.0) * p.h
    }
}

/// A 2nd-order Butterworth's magnitude, dB: high-pass at `corner` when
/// `high`, else low-pass.
fn butterworth_db(hz: f64, corner: f64, high: bool) -> f64 {
    let r = if high { corner / hz } else { hz / corner };
    -10.0 * (1.0 + r.powi(4)).log10()
}

impl Part for ResponseScreen {
    fn bake(&self, r: Rect, cx: &mut Bake<'_>) {
        let g = Self::glass(r);
        bake_window(cx, g, RADIUS, LIP);
        let p = Self::plot(g);
        let ph = cx.theme.palette.phosphor;
        let ty = &cx.theme.typography;
        let grid = alpha(ph, 0.10);
        for hz in [50.0, 100.0, 200.0, 500.0, 1_000.0, 2_000.0, 5_000.0, 10_000.0] {
            let x = Self::x_of(p, hz).round() + 0.5;
            cx.scene.solid(Path::rect(pt(x - 0.5, p.y), 1.0, p.h), grid);
        }
        for db in [0.0, -12.0, -24.0] {
            let y = Self::y_of(p, db).round() + 0.5;
            cx.scene.solid(Path::rect(pt(p.x, y - 0.5), p.w, 1.0), if db == 0.0 { alpha(ph, 0.2) } else { grid });
        }
        let label = alpha(ph, 0.45);
        for (hz, text) in [(100.0, "100"), (1_000.0, "1K"), (10_000.0, "10K")] {
            cx.scene.text_in(pt(Self::x_of(p, hz), g.y + g.h - 7.0), text, ty.caption_size, label, ty.caption);
        }
    }

    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        let g = Self::glass(r);
        let p = Self::plot(g);
        let ph = f.theme.palette.phosphor;
        let value = |i: usize| f.param(i).map_or(0.0, |q| q.denormalize(f.bound(i)));
        let (on, low, high) = (value(0) >= 0.5, value(1), value(2));
        let status = self.library.status();
        if status.curve.len() == CURVE_POINTS {
            let points: Vec<Pt> = (0..CURVE_POINTS)
                .map(|i| {
                    let hz = f64::from(curve_frequency(i));
                    let db = f64::from(status.curve[i]) + butterworth_db(hz, low, true) + butterworth_db(hz, high, false);
                    pt(Self::x_of(p, hz), Self::y_of(p, db))
                })
                .collect();
            let ink = if on { ph } else { alpha(ph, 0.35) };
            let mut fill = Path::new().move_to(pt(p.x, p.y + p.h));
            for q in &points {
                fill = fill.line_to(*q);
            }
            s.solid(fill.line_to(pt(p.x + p.w, p.y + p.h)).close(), alpha(ink, 0.10));
            s.stroke(Path::polyline(&points), Stroke::round(ink, 1.6));
        }
        glass_over(f, s, g, RADIUS);
    }

    fn reads(&self) -> Reads {
        Reads::params(&self.binds).and_taps(&[self.changes])
    }

    fn id(&self) -> Option<PartId> {
        Some(PartId::Name("cab response"))
    }
}

/// The CAB page's controls, each head's own section frames around them:
/// CABINET (the selector's tabs over the window and LOAD), RESPONSE, FILTER
/// (LOW CUT, HIGH CUT) and OUTPUT (CAB's footswitch, CAB MIX).
pub struct CabControls {
    pub cabinet: FaceNode,
    pub response: FaceNode,
    pub filter: Vec<FaceNode>,
    pub output: Vec<FaceNode>,
}

/// The binds of a head's CAB parameters.
#[derive(Copy, Clone)]
pub struct CabBinds {
    pub on: Bind,
    pub ir: Bind,
    pub low_cut: Bind,
    pub high_cut: Bind,
    pub mix: Bind,
}

/// The CAB page's controls over `library`: `tabs` are the selector's own
/// (its names), `changes` the loader's tap, `gap` the tabs' space above the window.
pub fn controls(library: &Arc<CabLibrary>, binds: CabBinds, tabs: FaceNode, changes: TapId, gap: f64) -> CabControls {
    CabControls {
        cabinet: column(vec![tabs, CabWindow::node(library, binds.ir, changes)]).gap(gap).align(Align::Stretch),
        response: ResponseScreen::node(library, binds.on, binds.low_cut, binds.high_cut, changes),
        filter: vec![Knob::new(binds.low_cut).numbered().node(), Knob::new(binds.high_cut).numbered().node()],
        output: vec![Footswitch::new(binds.on).label("CAB").compact().node(), Knob::new(binds.mix).numbered().node()],
    }
}
