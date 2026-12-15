//! The mouth: the vowel filter's magnitude response across 150 Hz–4 kHz
//! (a glowing line over a soft fill), its two formants' frequencies and
//! the bands' Q, and
//! the five vowels printed under it with VOWEL's place between them —
//! the nearest vowel lit. Drawn from the two binds the display declares
//! (vowel, focus — `reads` in `face`), so it moves with the knobs; the
//! response glows with the chopper's gate (the `chop` tap), so the
//! screen pulses as STUTTER chops.

use stave::prelude::*;

use super::{CYAN, MAGENTA};
use crate::engine::{damping, formants, response, FractureTaps, LETTERS};

const LO_HZ: f64 = 150.0;
const HI_HZ: f64 = 4_000.0;
/// The response's span on the screen (dB).
const FLOOR_DB: f64 = -18.0;
const TOP_DB: f64 = 16.0;
/// Room for the caption above and the vowels below (points).
const CAPTION: f64 = 20.0;
const VOWELS: f64 = 22.0;
const INSET: f64 = 12.0;

fn alpha(c: Color, a: f64) -> Color {
    Color::rgba(c.r, c.g, c.b, a)
}

pub fn draw(f: &Frame<'_>, r: Rect, s: &mut Scene) {
    let (vowel, focus) = (f.bound(0) as f32, f.bound(1) as f32);
    let gate = 1.0 - f.tap(FractureTaps::CHOP).clamp(0.0, 1.0);
    let ty = &f.theme.typography;
    let plot = Rect { x: r.x + INSET, y: r.y + CAPTION, w: r.w - 2.0 * INSET, h: r.h - CAPTION - VOWELS };

    // A faint graticule: octaves across, 10 dB up.
    let faint = Stroke::new(alpha(CYAN, 0.07), 1.0);
    let mut hz = 250.0;
    while hz < HI_HZ {
        let x = plot.x + plot.w * (hz / LO_HZ).ln() / (HI_HZ / LO_HZ).ln();
        s.stroke(Path::new().move_to(pt(x, plot.y)).line_to(pt(x, plot.y + plot.h)), faint);
        hz *= 2.0;
    }
    for db in [-10.0, 0.0, 10.0] {
        let y = plot.y + plot.h * (TOP_DB - db) / (TOP_DB - FLOOR_DB);
        s.stroke(Path::new().move_to(pt(plot.x, y)).line_to(pt(plot.x + plot.w, y)), faint);
    }

    // The response.
    let n = 120;
    let pts: Vec<Pt> = (0..=n)
        .map(|i| {
            let t = f64::from(i) / f64::from(n);
            let hz = LO_HZ * (HI_HZ / LO_HZ).powf(t);
            let db = 20.0 * f64::from(response(hz as f32, vowel, focus)).max(1e-6).log10();
            let y = plot.y + plot.h * ((TOP_DB - db) / (TOP_DB - FLOOR_DB)).clamp(0.0, 1.0);
            pt(plot.x + plot.w * t, y)
        })
        .collect();
    let base = plot.y + plot.h;
    let mut fill = Path::new().move_to(pt(plot.x, base));
    for q in &pts {
        fill = fill.line_to(*q);
    }
    s.fill(
        fill.line_to(pt(plot.x + plot.w, base)).close(),
        Brush::Linear { from: pt(plot.x, plot.y), to: pt(plot.x, base), stops: vec![(0.0, alpha(CYAN, 0.10 + 0.25 * gate)), (1.0, alpha(CYAN, 0.02))] },
    );
    screens::glow_line(f, s, &pts);

    // The formants, top left; the vowel's name, top right.
    let (f1, f2) = formants(vowel);
    let left = ty.caption.align(TextAlign::Left);
    let right = ty.caption.align(TextAlign::Right);
    let label = format!("F1 {:.0} Hz   F2 {:.0} Hz", f1, f2);
    s.text_in(pt(plot.x, r.y + 14.0), label, ty.caption_size, alpha(CYAN, 0.75), left);
    let q = 1.0 / damping(focus);
    s.text_in(pt(plot.x + plot.w, r.y + 14.0), format!("Q {q:.1}"), ty.caption_size, alpha(CYAN, 0.75), right);
    let scaled = f64::from(vowel.clamp(0.0, 1.0)) * 4.0;
    let near = scaled.round() as usize;

    // The vowels, and where VOWEL sits between them.
    let y = r.y + r.h - 8.0;
    let span = plot.w - 16.0;
    let x_of = |t: f64| plot.x + 8.0 + span * t;
    s.stroke(Path::new().move_to(pt(x_of(0.0), y - 14.0)).line_to(pt(x_of(1.0), y - 14.0)), Stroke::new(alpha(CYAN, 0.15), 1.0));
    let centred = ty.legend.align(TextAlign::Center);
    for (i, letter) in LETTERS.iter().enumerate() {
        let lit = i == near;
        let colour = if lit { CYAN } else { alpha(CYAN, 0.35) };
        s.text_in(pt(x_of(i as f64 / 4.0), y), *letter, ty.legend_size, colour, centred);
    }
    let at = pt(x_of(scaled / 4.0), y - 14.0);
    s.solid(Path::circle(at, 5.0), alpha(MAGENTA, 0.25));
    s.solid(Path::circle(at, 2.5), MAGENTA);
}
