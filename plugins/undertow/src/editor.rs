//! The undertow face — dark, flat, the neon kept for meaning. The sonar
//! window is the instrument: on the left a depth gauge (A0 at the
//! bottom, A5 at the top) with the note in teal and the sub in violet;
//! the note's name, cents and Hz over it; and the scope, the input as a
//! pale line and the sub glowing under it, triggered on the sub so it
//! stands still. Below: SUB (LEVEL, INTERVAL, FOCUS, DRIVE), ROOT
//! (BOOST, WIDTH), GROWL, TRACK (GLIDE) and OUT (FLOOR, MIX).

use stave::face::photo::hex;
use stave::face::{CapStyle, Coat, Finish, Hardware, Palette};
use stave::prelude::*;

use crate::params::{UndertowParams, INTERVAL_RATIOS};
use crate::{UndertowTaps, SCOPE_RATE};

const TEAL: Color = Color::rgba(0.21, 0.95, 0.82, 1.0);
const VIOLET: Color = Color::rgba(0.66, 0.5, 1.0, 1.0);

fn alpha(c: Color, a: f64) -> Color {
    Color::rgba(c.r, c.g, c.b, a)
}

/// Blue-black anodized, pale print, violet light.
fn theme() -> Theme {
    let base = Theme::graphite();
    Theme {
        name: "abyss",
        finish: Finish { coat: Coat::Anodized, surface: hex(0x0B1020), plate: hex(0x070A16), desk: hex(0x040508), radius: 8.0 },
        palette: Palette {
            ink: Color::rgba(0.84, 0.86, 0.95, 1.0),
            ink_soft: Color::rgba(0.84, 0.86, 0.95, 0.5),
            accent: VIOLET,
            screen: Color::rgba(0.012, 0.016, 0.04, 1.0),
            phosphor: VIOLET,
        },
        hardware: Hardware { caps: CapStyle::Soft, cap: hex(0x151A2A), pointer: VIOLET, lamp: [1.1, 0.8, 1.9] },
        ..base
    }
}

pub fn face(p: &UndertowParams) -> Face {
    let theme = theme();
    let gap = theme.space(3);
    let header = row(vec![
        Title::new("UNDERTOW").tagline("pitch-tracking sub · the note's own phase, divided").node(),
        spacer(),
        Presets { width: 184.0 }.node(),
        Footswitch::bypass(p.bypass.bind()).compact().node(),
    ])
    .gap(theme.space(3))
    .align(Align::Start);
    let sonar = Display::new(SCREEN_W, SCREEN_H, draw_sonar)
        .taps(UndertowTaps::ALL)
        .reads(&[p.interval.bind()])
        .animated()
        .node();
    let plate = |name, nodes: Vec<FaceNode>| Plate::titled(name).around(row(nodes).gap(gap).align(Align::Center));
    let controls = row(vec![
        plate("SUB", vec![
            Knob::new(p.sub.bind()).large().node(),
            Selector::new(p.interval.bind()).node(),
            Knob::new(p.focus.bind()).node(),
            Knob::new(p.drive.bind()).node(),
        ]),
        plate("ROOT", vec![Knob::new(p.root.bind()).node(), Knob::new(p.width.bind()).small().node()]),
        plate("GROWL", vec![Knob::new(p.growl.bind()).node()]),
        plate("TRACK", vec![Knob::new(p.glide.bind()).small().node()]),
        plate("OUT", vec![Knob::new(p.floor.bind()).small().node(), Knob::new(p.mix.bind()).node()]),
    ])
    .gap(gap)
    .align(Align::Stretch);
    let body = column(vec![header, sonar, controls]).gap(theme.space(3)).align(Align::Stretch);
    Face::new(theme, Panel::default().around(body))
}

// ------------------------------------------------------------- the sonar

const SCREEN_W: f64 = 1037.0;
const SCREEN_H: f64 = 220.0;
/// The gauge column and the readout column, left of the scope.
const GAUGE_W: f64 = 64.0;
const READOUT_W: f64 = 150.0;
/// The gauge's span (Hz), log.
const GAUGE_HZ: [f64; 2] = [25.0, 1_000.0];
const NAMES: [&str; 12] = ["C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B"];

/// `hz` as a note name and cents off it.
fn note_name(hz: f64) -> (String, f64) {
    let midi = 69.0 + 12.0 * (hz / 440.0).log2();
    let near = midi.round();
    let k = near as i64;
    (format!("{}{}", NAMES[k.rem_euclid(12) as usize], k.div_euclid(12) - 1), 100.0 * (midi - near))
}

/// Where `hz` sits on the gauge `g` (y, top = high).
fn gauge_y(g: Rect, hz: f64) -> f64 {
    let t = (hz / GAUGE_HZ[0]).log2() / (GAUGE_HZ[1] / GAUGE_HZ[0]).log2();
    g.y + g.h * (1.0 - t.clamp(0.0, 1.0))
}

fn draw_sonar(f: &Frame<'_>, r: Rect, s: &mut Scene) {
    let ty = f.theme.typography;
    let ink = f.theme.palette.ink;
    let note = Some(f.tap(UndertowTaps::NOTE_HZ)).filter(|v| v.is_finite() && *v > 0.0).unwrap_or(55.0);
    let heard = f.tap(UndertowTaps::VOICED) > 0.5;
    let last = (INTERVAL_RATIOS.len() - 1) as f64;
    let step = (f.bound(0) * last).round().clamp(0.0, last) as usize;
    let sub = note * f64::from(INTERVAL_RATIOS[step]);

    // The gauge: octaves of A, the note and the sub on it.
    let g = Rect { x: r.x + 14.0, y: r.y + 16.0, w: GAUGE_W - 28.0, h: r.h - 32.0 };
    s.stroke(Path::new().move_to(pt(g.x + g.w, g.y)).line_to(pt(g.x + g.w, g.y + g.h)), Stroke::new(alpha(ink, 0.25), 0.7));
    let left = ty.caption.align(TextAlign::Left);
    for oct in 0..=5 {
        let hz = 27.5 * f64::from(1 << oct);
        let y = gauge_y(g, hz);
        s.stroke(Path::new().move_to(pt(g.x + g.w - 6.0, y)).line_to(pt(g.x + g.w, y)), Stroke::new(alpha(ink, 0.4), 0.7));
        s.text_in(pt(g.x - 2.0, y + 2.5), format!("A{oct}"), 6.5, alpha(ink, 0.45), left);
    }
    let lit = if heard { 1.0 } else { 0.35 };
    for (hz, c) in [(note, TEAL), (sub, VIOLET)] {
        let y = gauge_y(g, hz);
        let x = g.x + g.w + 6.0;
        s.solid(Path::new().move_to(pt(x - 5.0, y)).line_to(pt(x + 4.0, y - 4.5)).line_to(pt(x + 4.0, y + 4.5)).close(), alpha(c, lit));
        if heard {
            s.solid(Path::circle(pt(x, y), 8.0), alpha(c, 0.12));
        }
    }

    // The readout: the note, how far off it, and the sub under it.
    let rx = r.x + GAUGE_W + 8.0;
    let (name, cents) = note_name(note);
    let big = Font::new(Family::Mono, 600);
    s.text_in(pt(rx, r.y + 52.0), name, 30.0, alpha(TEAL, lit), big.align(TextAlign::Left));
    let mono = ty.value.align(TextAlign::Left);
    s.text_in(pt(rx, r.y + 72.0), format!("{cents:+.0}¢   {note:.1} Hz"), ty.value_size, alpha(TEAL, 0.8 * lit), mono);
    let (sub_name, _) = note_name(sub);
    s.text_in(pt(rx, r.y + 112.0), "SUB", ty.caption_size, alpha(ink, 0.5), ty.caption.align(TextAlign::Left));
    s.text_in(pt(rx, r.y + 136.0), sub_name, 20.0, alpha(VIOLET, lit), big.align(TextAlign::Left));
    s.text_in(pt(rx, r.y + 154.0), format!("{sub:.1} Hz"), ty.value_size, alpha(VIOLET, 0.8 * lit), mono);
    let state = if heard { "TRACKING" } else { "HOLD" };
    let sure = f.tap(UndertowTaps::CONFIDENCE).clamp(0.0, 1.0);
    s.text_in(pt(rx, r.y + r.h - 16.0), format!("{state}  {:.0}%", 100.0 * sure), ty.caption_size, alpha(ink, 0.5), left);

    // The scope: the input, and the sub under it, triggered on the sub.
    let sc = Rect { x: r.x + GAUGE_W + READOUT_W, y: r.y + 12.0, w: r.w - GAUGE_W - READOUT_W - 14.0, h: r.h - 24.0 };
    let mid_y = sc.y + sc.h / 2.0;
    s.stroke(Path::new().move_to(pt(sc.x, mid_y)).line_to(pt(sc.x + sc.w, mid_y)), Stroke::new(alpha(ink, 0.12), 0.6));
    s.stroke(Path::new().move_to(pt(sc.x, sc.y)).line_to(pt(sc.x, sc.y + sc.h)), Stroke::new(alpha(ink, 0.12), 0.6));
    let (mut input, mut low) = (vec![0.0f32; 1024], vec![0.0f32; 1024]);
    let n = f.controller.capture(0, &mut input).min(f.controller.capture(1, &mut low));
    if n < 64 {
        return;
    }
    // Two of the sub's cycles, or as much as the capture holds.
    let period = f64::from(SCOPE_RATE) / sub.max(1.0);
    let span = ((2.0 * period).round() as usize).clamp(32, n - 1);
    let mut start = n - span;
    let search = (period.ceil() as usize).min(start);
    for i in (start - search + 1..=start).rev() {
        if low[i - 1] < 0.0 && low[i] >= 0.0 {
            start = i;
            break;
        }
    }
    let window = start..start + span;
    let peak = window.clone().map(|i| input[i].abs().max(low[i].abs())).fold(1e-4f32, f32::max);
    let at = |i: usize, v: f32| pt(sc.x + sc.w * (i - start) as f64 / span as f64, mid_y - 0.45 * sc.h * f64::from(v / peak));
    let line = |v: &[f32]| Path::polyline(&window.clone().map(|i| at(i, v[i])).collect::<Vec<_>>());
    s.stroke(line(&input), Stroke::round(alpha(ink, 0.45), 1.0));
    s.stroke(line(&low), Stroke::round(alpha(VIOLET, 0.14), 7.0));
    s.stroke(line(&low), Stroke::round(VIOLET, 1.8));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_named_and_tuned() {
        assert_eq!(note_name(55.0).0, "A1");
        assert_eq!(note_name(41.2).0, "E1");
        let (name, cents) = note_name(440.0 * 2f64.powf(0.3 / 12.0));
        assert_eq!(name, "A4");
        assert!((cents - 30.0).abs() < 1e-6);
    }

    #[test]
    fn the_gauge_runs_low_to_high() {
        let g = Rect { x: 0.0, y: 0.0, w: 10.0, h: 100.0 };
        assert!(gauge_y(g, 55.0) > gauge_y(g, 110.0));
        assert_eq!(gauge_y(g, 1.0), 100.0);
    }
}
