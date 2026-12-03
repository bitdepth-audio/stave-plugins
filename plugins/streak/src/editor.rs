//! The streak face — flat black, neon print, dense like a DAW device:
//! the window's grains on glass (BEFORE: as they arrived; AFTER: as
//! they play, the spans lit in key colour, a playhead running through),
//! then the big controls a person reaches for — the mask's LOW / HIGH,
//! SORT BY and DIRECTION, STREAK and ANGLE, the TIME model, MIX — and
//! a small advanced row (MASK BY, SEED, FREE, GLUE) beside FREEZE.

use stave::face::photo::hex;
use stave::face::{CapStyle, Coat, Finish, Hardware, Palette};
use stave::prelude::*;

use crate::engine::{StreakTaps, IN_SPAN};
use crate::params::StreakParams;

/// Neon on black: a near-black powder coat, cool white print, magenta
/// selection, cyan phosphor.
pub fn theme() -> Theme {
    let base = Theme::graphite();
    Theme {
        name: "streak",
        finish: Finish { coat: Coat::Powder, surface: hex(0x14151B), plate: hex(0x0C0D11), desk: hex(0x060608), radius: 6.0 },
        palette: Palette {
            ink: Color::rgba(0.90, 0.94, 1.0, 1.0),
            ink_soft: Color::rgba(0.90, 0.94, 1.0, 0.55),
            accent: Color::rgba(1.0, 0.17, 0.84, 1.0),
            screen: Color::rgba(0.02, 0.02, 0.035, 1.0),
            phosphor: Color::rgba(0.24, 0.96, 1.0, 1.0),
        },
        hardware: Hardware {
            caps: CapStyle::Soft,
            cap: hex(0x1C1E27),
            pointer: Color::rgba(0.24, 0.96, 1.0, 1.0),
            lamp: [1.8, 0.25, 1.5],
        },
        ..base
    }
}

pub fn face(p: &StreakParams) -> Face {
    let theme = theme();
    let gap = theme.space(3);
    let header = row(vec![
        Title::new("STREAK").tagline("pixel sorting for sound").node(),
        spacer(),
        Presets { width: 176.0 }.node(),
        Footswitch::bypass(p.bypass.bind()).compact().node(),
    ])
    .gap(gap)
    .align(Align::Start);
    let view = Display::new(800.0, 176.0, draw_grains)
        .taps(&[StreakTaps::PLAYHEAD, StreakTaps::WINDOW_MS, StreakTaps::GRAINS, StreakTaps::FROZEN])
        .animated()
        .node();
    let knobs = |ks: Vec<FaceNode>| row(ks).gap(gap).align(Align::Center);
    let mask = Plate::titled("THRESHOLD").around(knobs(vec![
        Knob::new(p.low.bind()).huge().node(),
        Knob::new(p.high.bind()).huge().node(),
    ]));
    let sort = Plate::titled("SORT").around(knobs(vec![
        Selector::new(p.sort.bind()).label("SORT BY").node(),
        Selector::new(p.direction.bind()).node(),
    ]));
    let shape = Plate::titled("STREAK").around(knobs(vec![
        Knob::new(p.streak.bind()).large().node(),
        Knob::new(p.angle.bind()).large().node(),
    ]));
    let time = Plate::titled("TIME").around(knobs(vec![
        Toggle::new(p.mode.bind()).node(),
        Stepper::new(p.window.bind()).width(112.0).node(),
        Knob::new(p.live.bind()).node(),
        Knob::new(p.grain.bind()).large().node(),
    ]));
    let out = Plate::titled("OUT").around(knobs(vec![Knob::new(p.mix.bind()).large().node()]));
    let advanced = Plate::titled("ADVANCED").around(knobs(vec![
        Selector::new(p.mask.bind()).label("MASK BY").node(),
        Knob::new(p.seed.bind()).small().node(),
        Knob::new(p.free.bind()).small().node(),
        Toggle::new(p.glue.bind()).node(),
    ]));
    let body = column(vec![
        header,
        view,
        row(vec![mask, sort, shape]).gap(gap).align(Align::Stretch),
        row(vec![time, out]).gap(gap).align(Align::Stretch),
        row(vec![advanced, spacer(), Footswitch::new(p.freeze.bind()).label("FREEZE").node()]).gap(gap).align(Align::Center),
    ])
    .gap(gap)
    .align(Align::Stretch);
    Face::new(theme, Panel::default().around(body))
}

/// Key → neon: deep blue, through magenta, to acid yellow.
fn heat(k: f64, a: f64) -> Color {
    let k = k.clamp(0.0, 1.0);
    let stops = [(0.16, 0.28, 1.0), (1.0, 0.17, 0.84), (0.92, 1.0, 0.32)];
    let (lo, hi, t) = if k < 0.5 { (stops[0], stops[1], k * 2.0) } else { (stops[1], stops[2], k * 2.0 - 1.0) };
    Color::rgba(lo.0 + (hi.0 - lo.0) * t, lo.1 + (hi.1 - lo.1) * t, lo.2 + (hi.2 - lo.2) * t, a)
}

/// One row of bars: `ys` keys (+IN_SPAN in a span), bottom-aligned.
fn bars(s: &mut Scene, r: Rect, ys: &[f32], dim: f64) {
    let n = ys.len();
    let pitch = r.w / n as f64;
    let w = (pitch - 1.0).max(1.0);
    for (i, y) in ys.iter().enumerate() {
        let inside = *y >= IN_SPAN - 0.5;
        let k = f64::from(if inside { y - IN_SPAN } else { *y });
        let h = (0.08 + 0.92 * k) * r.h;
        let x = r.x + i as f64 * pitch;
        let c = if inside { heat(k, dim) } else { Color::rgba(0.55, 0.6, 0.7, 0.28 * dim) };
        s.solid(Path::rect(pt(x, r.y + r.h - h), w, h), c);
    }
}

/// The window's grains: BEFORE (source order) small on top, AFTER (the
/// order they play) large below, with the playhead.
fn draw_grains(f: &Frame<'_>, r: Rect, s: &mut Scene) {
    let th = f.theme;
    screens::grid(f, r, s, 16, 4);
    let ty = &th.typography;
    let caption = ty.caption.align(TextAlign::Left);
    let soft = Color::rgba(th.palette.phosphor.r, th.palette.phosphor.g, th.palette.phosphor.b, 0.7);
    let ys = f.controller.curve();
    let n = ys.first().map_or(0, |v| *v as usize);
    if n == 0 || ys.len() < 1 + 2 * n {
        s.text_in(pt(r.x + 12.0, r.y + 18.0), "WAITING FOR A WINDOW", ty.caption_size, soft, caption);
        return;
    }
    let pad = 10.0;
    let inner = Rect { x: r.x + pad, y: r.y + 20.0, w: r.w - 2.0 * pad, h: r.h - 28.0 };
    let before = Rect { h: inner.h * 0.28, ..inner };
    let after = Rect { y: inner.y + inner.h * 0.36, h: inner.h * 0.64, ..inner };
    bars(s, before, &ys[1..1 + n], 0.55);
    bars(s, after, &ys[1 + n..1 + 2 * n], 1.0);
    let x = after.x + after.w * f.tap(StreakTaps::PLAYHEAD).clamp(0.0, 1.0);
    s.stroke(Path::new().move_to(pt(x, after.y - 4.0)).line_to(pt(x, after.y + after.h)), Stroke::new(th.palette.ink, 1.2));
    let frozen = f.tap(StreakTaps::FROZEN) > 0.5;
    let label = if frozen { "BEFORE ▸ AFTER · FROZEN" } else { "BEFORE ▸ AFTER" };
    s.text_in(pt(r.x + 12.0, r.y + 14.0), label, ty.caption_size, if frozen { th.palette.accent } else { soft }, caption);
    let info = format!(
        "{:.0} MS · {} GRAINS",
        f.tap(StreakTaps::WINDOW_MS).max(0.0),
        f.tap(StreakTaps::GRAINS).max(0.0) as u64
    );
    s.text_in(pt(r.x + r.w - 12.0, r.y + 14.0), info, ty.caption_size, soft, ty.caption.align(TextAlign::Right));
}
