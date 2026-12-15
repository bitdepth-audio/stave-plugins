//! The worldline face — flat, dark and dense, the neon kept for
//! meaning. The window is the instrument: the line the steps make on
//! top (NOW along the bottom, the past above it, a cursor running along
//! it), and under it the two lanes it is drawn with, SPEED and JUMP,
//! sixteen columns each to drag. A colour is a speed, everywhere:
//! teal as recorded, amber slower, pink backwards, violet catching up.
//! Under the window: TIME (CYCLE, GLIDE, SNAP, TEMPO), GRAIN (SIZE,
//! PITCH, DOPPLER, SPRAY) and OUT (FOLD, MIX).

use stave::face::part::Bake;
use stave::face::photo::hex;
use stave::face::{leaf, Area, CapStyle, Coat, Finish, Gesture, Grab, Hardware, Palette, Part};
use stave::prelude::*;

use crate::params::WorldlineParams;
use crate::shape::{Shape, Trace, STEPS};
use crate::WorldlineTaps;

/// Blue-black anodized, pale print, teal light.
fn theme() -> Theme {
    let base = Theme::graphite();
    Theme {
        name: "nocturne",
        finish: Finish { coat: Coat::Anodized, surface: hex(0x0A1322), plate: hex(0x070C16), desk: hex(0x050608), radius: 8.0 },
        palette: Palette {
            ink: Color::rgba(0.84, 0.88, 0.94, 1.0),
            ink_soft: Color::rgba(0.84, 0.88, 0.94, 0.5),
            accent: TEAL,
            screen: Color::rgba(0.012, 0.02, 0.035, 1.0),
            phosphor: TEAL,
        },
        hardware: Hardware { caps: CapStyle::Soft, cap: hex(0x141A24), pointer: TEAL, lamp: [0.3, 1.7, 1.4] },
        ..base
    }
}

const TEAL: Color = Color::rgba(0.21, 0.95, 0.82, 1.0);
const AMBER: Color = Color::rgba(1.0, 0.71, 0.22, 1.0);
const PINK: Color = Color::rgba(1.0, 0.31, 0.62, 1.0);
const VIOLET: Color = Color::rgba(0.62, 0.48, 1.0, 1.0);

/// A speed's colour, and its name.
fn meaning(speed: f64) -> (Color, &'static str) {
    if speed < -0.02 {
        (PINK, "REVERSE")
    } else if speed < 0.02 {
        (AMBER, "FROZEN")
    } else if speed < 0.98 {
        (AMBER, "SLOW")
    } else if speed <= 1.02 {
        (TEAL, "PLAY")
    } else {
        (VIOLET, "CATCH-UP")
    }
}

fn alpha(c: Color, a: f64) -> Color {
    Color::rgba(c.r, c.g, c.b, a)
}

pub fn face(p: &WorldlineParams) -> Face {
    let theme = theme();
    let gap = theme.space(3);
    let header = row(vec![
        Title::new("WORLDLINE").tagline("time warp · draw the playhead's path through the last bar").node(),
        spacer(),
        Presets { width: 184.0 }.node(),
        Footswitch::bypass(p.bypass.bind()).compact().node(),
    ])
    .gap(theme.space(3))
    .align(Align::Start);
    let window = leaf(
        Window {
            speeds: core::array::from_fn(|k| p.steps[k].speed.bind()),
            jumps: core::array::from_fn(|k| p.steps[k].jump.bind()),
            glide: p.glide.bind(),
            snap: p.snap.bind(),
        },
        SCREEN_W + 2.0 * LIP,
        SCREEN_H + 2.0 * LIP,
    )
    .id("worldline");
    let time = Plate::titled("TIME").around(
        row(vec![
            column(vec![Tabs::of(&p.cycle).node(), Toggle::new(p.snap.bind()).node()]).gap(gap).align(Align::Center),
            Knob::new(p.glide.bind()).node(),
            Knob::new(p.tempo.bind()).small().node(),
        ])
        .gap(gap)
        .align(Align::Center),
    );
    let grain = Plate::titled("GRAIN").around(
        row(vec![
            Knob::new(p.size.bind()).node(),
            Knob::new(p.pitch.bind()).node(),
            Knob::new(p.doppler.bind()).large().node(),
            Knob::new(p.spray.bind()).node(),
        ])
        .gap(gap)
        .align(Align::Center),
    );
    let out = Plate::titled("OUT").around(
        row(vec![Knob::new(p.fold.bind()).node(), Knob::new(p.mix.bind()).node()]).gap(gap).align(Align::Center),
    );
    let body = column(vec![header, window, row(vec![time, grain, out]).gap(gap).align(Align::Stretch)])
        .gap(theme.space(3))
        .align(Align::Stretch);
    Face::new(theme, Panel::default().around(body))
}

// ----------------------------------------------------------- the window

const SCREEN_W: f64 = 1054.0;
const SCREEN_H: f64 = 312.0;
const LIP: f64 = 5.0;
const RADIUS: f64 = 5.0;
/// The legend column left of the lanes, and the room on the right.
const LEGEND_W: f64 = 52.0;
const RIGHT: f64 = 12.0;
/// The three bands, top to bottom (y offset in the screen, height).
const PLOT: (f64, f64) = (26.0, 140.0);
const SPEED: (f64, f64) = (182.0, 68.0);
const JUMP: (f64, f64) = (262.0, 40.0);
/// Where a speed of 0 and of 1, and a jump of 0, sit in their lanes
/// (normalized; the lanes' ranges are −2..2 and −8..8).
const SPEED_ZERO: f64 = 0.5;
const SPEED_ONE: f64 = 0.75;
const JUMP_ZERO: f64 = 0.5;
/// The plot's depth scales, in steps: the smallest that holds the line.
const SCALES: [f64; 4] = [2.0, 4.0, 8.0, 16.0];

/// The worldline window, bound to every step, GLIDE and SNAP.
struct Window {
    speeds: [Bind; STEPS],
    jumps: [Bind; STEPS],
    glide: Bind,
    snap: Bind,
}

fn screen(r: Rect) -> Rect {
    Rect { x: r.x + LIP, y: r.y + LIP, w: r.w - 2.0 * LIP, h: r.h - 2.0 * LIP }
}

/// One of the window's bands inside screen `sc`.
fn band(sc: Rect, (top, h): (f64, f64)) -> Rect {
    Rect { x: sc.x + LEGEND_W, y: sc.y + top, w: sc.w - LEGEND_W - RIGHT, h }
}

/// Column `k` of band `b`.
fn column_of(b: Rect, k: usize) -> Rect {
    let w = b.w / STEPS as f64;
    Rect { x: b.x + w * k as f64, y: b.y, w, h: b.h }
}

fn hline(s: &mut Scene, b: Rect, y: f64, c: Color, w: f64) {
    s.stroke(Path::new().move_to(pt(b.x, y)).line_to(pt(b.x + b.w, y)), Stroke::new(c, w));
}

impl Window {
    /// The shape on the face right now.
    fn shape(&self, f: &Frame<'_>) -> Shape {
        let value = |i: usize| f.param(i).map_or(0.0, |p| p.denormalize(f.bound(i)));
        let shape = Shape {
            speeds: core::array::from_fn(value),
            jumps: core::array::from_fn(|k| value(STEPS + k)),
            glide: value(2 * STEPS),
        };
        if f.bound(2 * STEPS + 1) >= 0.5 {
            shape.snapped()
        } else {
            shape
        }
    }
}

impl Part for Window {
    fn bake(&self, r: Rect, cx: &mut Bake<'_>) {
        let sc = screen(r);
        bake_window(cx, sc, RADIUS, LIP);
        let ty = cx.theme.typography;
        let ink = cx.theme.palette.ink;
        let (hair, soft) = (alpha(ink, 0.07), alpha(ink, 0.42));
        let s = &mut *cx.scene;
        let (plot, speed, jump) = (band(sc, PLOT), band(sc, SPEED), band(sc, JUMP));
        // The grid: a hairline a step, a brighter one a beat.
        for b in [plot, speed, jump] {
            for k in 0..=STEPS {
                let x = b.x + b.w * k as f64 / STEPS as f64;
                let c = if k % 4 == 0 { alpha(ink, 0.16) } else { hair };
                s.stroke(Path::new().move_to(pt(x, b.y)).line_to(pt(x, b.y + b.h)), Stroke::new(c, 0.6));
            }
        }
        // The legend column: each band's scale, printed against it.
        let print = ty.caption.align(TextAlign::Right);
        let mut legend = |y: f64, text: &str, c: Color| s.text_in(pt(plot.x - 6.0, y + 2.5), text, 6.5, c, print);
        legend(plot.y + plot.h, "NOW", alpha(TEAL, 0.85));
        let lane_y = |b: Rect, at: f64| b.y + b.h * (1.0 - at);
        legend(lane_y(speed, 1.0) + 3.0, "2×", soft);
        legend(lane_y(speed, SPEED_ONE), "1×", alpha(TEAL, 0.85));
        legend(lane_y(speed, SPEED_ZERO), "0", soft);
        legend(lane_y(speed, 0.22), "SPEED", soft);
        legend(lane_y(speed, 0.0) - 3.0, "−2×", soft);
        legend(lane_y(jump, 1.0) + 3.0, "BACK", soft);
        legend(lane_y(jump, JUMP_ZERO), "JUMP", soft);
        legend(lane_y(jump, 0.0) - 3.0, "TO NOW", soft);
        hline(s, plot, plot.y + plot.h, alpha(TEAL, 0.55), 0.8);
        hline(s, speed, lane_y(speed, SPEED_ONE), alpha(TEAL, 0.3), 0.6);
        hline(s, speed, lane_y(speed, SPEED_ZERO), alpha(ink, 0.22), 0.6);
        hline(s, jump, lane_y(jump, JUMP_ZERO), alpha(ink, 0.22), 0.6);
        // The beats, numbered under the lanes.
        for k in (0..STEPS).step_by(4) {
            let x = column_of(jump, k).x + 3.0;
            s.text_in(pt(x, sc.y + sc.h - 4.0), format!("{}", k / 4 + 1), 6.5, soft, ty.caption.align(TextAlign::Left));
        }
    }

    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        let sc = screen(r);
        let ty = f.theme.typography;
        let ink = f.theme.palette.ink;
        let trace = self.shape(f).trace();
        let (plot, speed, jump) = (band(sc, PLOT), band(sc, SPEED), band(sc, JUMP));

        // The lanes: a marker a step, a faint body back to its zero.
        for k in 0..STEPS {
            let (c, v) = (column_of(speed, k), f.bound(k));
            let (colour, _) = meaning(f.param(k).map_or(1.0, |p| p.denormalize(v)));
            let (y, zero) = (c.y + c.h * (1.0 - v), c.y + c.h * (1.0 - SPEED_ZERO));
            s.solid(Path::rect(pt(c.x + 2.0, y.min(zero)), c.w - 4.0, (y - zero).abs()), alpha(colour, 0.16));
            s.solid(Path::rect(pt(c.x + 2.0, y - 1.5), c.w - 4.0, 3.0), colour);

            let (c, v) = (column_of(jump, k), f.bound(STEPS + k));
            let (y, zero) = (c.y + c.h * (1.0 - v), c.y + c.h * (1.0 - JUMP_ZERO));
            if (v - JUMP_ZERO).abs() < 1e-3 {
                s.solid(Path::rect(pt(c.x + c.w / 2.0 - 1.5, zero - 1.5), 3.0, 3.0), alpha(ink, 0.3));
            } else {
                s.solid(Path::rect(pt(c.x + 2.0, y.min(zero)), c.w - 4.0, (y - zero).abs()), alpha(ink, 0.2));
                s.solid(Path::rect(pt(c.x + 2.0, y - 1.5), c.w - 4.0, 3.0), ink);
            }
        }

        // The line: each step in its speed's colour, leaps as hairlines.
        let top = trace_top(&trace);
        let at = |phase: f64, depth: f64| pt(plot.x + plot.w * phase, plot.y + plot.h * (1.0 - depth / top));
        const PIECES: usize = 8;
        for k in 0..STEPS {
            let (from, to) = (k as f64 / STEPS as f64, (k as f64 + 1.0 - 1e-9) / STEPS as f64);
            let before = if k == 0 { 0.0 } else { trace.depth(from - 1e-9) };
            if (trace.start(k) - before).abs() > 1e-6 {
                s.stroke(Path::new().move_to(at(from, before)).line_to(at(from, trace.start(k))), Stroke::new(alpha(ink, 0.4), 0.7));
            }
            let pts: Vec<_> = (0..=PIECES)
                .map(|i| {
                    let phase = from + (to - from) * i as f64 / PIECES as f64;
                    at(phase, trace.depth(phase))
                })
                .collect();
            let (colour, _) = meaning(trace.speed(0.5 * (from + to)));
            s.stroke(Path::polyline(&pts), Stroke::round(alpha(colour, 0.16), 6.0));
            s.stroke(Path::polyline(&pts), Stroke::round(colour, 1.6));
        }
        if trace.end() > 1e-6 {
            s.stroke(Path::new().move_to(at(1.0, trace.end())).line_to(at(1.0, 0.0)), Stroke::new(alpha(ink, 0.4), 0.7));
        }
        let scale = format!("−{top:.0} STEPS");
        s.text_in(pt(plot.x - 6.0, plot.y + 5.5), scale, 6.5, alpha(ink, 0.42), ty.caption.align(TextAlign::Right));

        // The cursor: where the cycle is, and the playhead on the line.
        let tap = |id| Some(f.tap(id)).filter(|v: &f64| v.is_finite()).unwrap_or(0.0);
        let phase = tap(WorldlineTaps::CYCLE_PHASE).clamp(0.0, 1.0);
        let depth = (tap(WorldlineTaps::PLAYHEAD_DEPTH) * crate::shape::MAX_DEPTH).clamp(0.0, top);
        let moving = tap(WorldlineTaps::PLAYHEAD_SPEED);
        let (colour, name) = meaning(moving);
        let x = plot.x + plot.w * phase;
        s.stroke(Path::new().move_to(pt(x, plot.y)).line_to(pt(x, jump.y + jump.h)), Stroke::new(alpha(ink, 0.3), 0.7));
        let head = at(phase, depth);
        s.solid(Path::circle(head, 9.0), alpha(colour, 0.14));
        s.solid(Path::circle(head, 4.5), alpha(colour, 0.35));
        s.solid(Path::circle(head, 2.2), Color::rgba(1.0, 1.0, 1.0, 1.0));

        // The readout: how far back, how fast, and what that is.
        let right = ty.value.align(TextAlign::Right);
        let line = format!("{:.2} STEPS BACK   {:+.2}×   {name}", depth, moving);
        s.text_in(pt(sc.x + sc.w - RIGHT, sc.y + 16.0), line, ty.value_size, colour, right);
        glass_over(f, s, sc, RADIUS);
    }

    fn grabs(&self, r: Rect, _f: &Frame<'_>, out: &mut Vec<Grab>) {
        let sc = screen(r);
        for (lane, binds) in [(band(sc, SPEED), &self.speeds), (band(sc, JUMP), &self.jumps)] {
            for (k, bind) in binds.iter().enumerate() {
                out.push(Grab { area: Area::Rect(column_of(lane, k)), gesture: Gesture::Rotary { bind: *bind, travel: lane.h } });
            }
        }
    }

    fn reads(&self) -> Reads {
        let params: Vec<Bind> = self.speeds.iter().chain(&self.jumps).chain([&self.glide, &self.snap]).copied().collect();
        Reads::params(&params).and_taps(WorldlineTaps::ALL)
    }
}

/// The plot's depth scale for `trace`: the smallest that holds it.
fn trace_top(trace: &Trace) -> f64 {
    let deepest = (0..=STEPS * 4).map(|i| trace.depth(i as f64 / (STEPS * 4) as f64)).fold(trace.end(), f64::max);
    SCALES.into_iter().find(|s| deepest <= *s).unwrap_or(crate::shape::MAX_DEPTH)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SC: Rect = Rect { x: 0.0, y: 0.0, w: SCREEN_W, h: SCREEN_H };

    #[test]
    fn the_bands_stack_inside_the_screen() {
        let (plot, speed, jump) = (band(SC, PLOT), band(SC, SPEED), band(SC, JUMP));
        assert!(plot.y > 20.0, "room for the readout");
        assert!(plot.y + plot.h + 10.0 < speed.y && speed.y + speed.h + 8.0 < jump.y);
        assert!(jump.y + jump.h + 8.0 < SC.h, "room for the beat numbers");
    }

    #[test]
    fn the_plot_takes_the_smallest_scale_that_holds_the_line() {
        let flat = |speed| Shape { speeds: [speed; STEPS], jumps: [0.0; STEPS], glide: 0.0 }.trace();
        assert_eq!(trace_top(&flat(1.0)), 2.0);
        assert_eq!(trace_top(&flat(0.5)), 8.0);
        assert_eq!(trace_top(&flat(-1.0)), 16.0);
    }
}
