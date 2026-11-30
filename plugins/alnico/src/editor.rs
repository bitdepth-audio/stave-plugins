//! The alnico face — the whole window, a pure function of params, in a
//! guitar's materials: a black pickguard finish with nickel hardware
//! and a phosphor fretboard that lights where the hand is playing.
//!
//! ```text
//! header     ALNICO · presets · bypass
//! FRETBOARD  the neck to the bridge: strings, frets, the pickup's coils
//!            and the pluck point, each sounding string lit at its fret
//! INSTRUMENT instrument · tuning
//! PICKUP     position · coil · tone · cable
//! HAND       attack · pluck · bite · mute · release
//! PLAY       legato · glide · strum · vary · age
//! OUTPUT     bend · output
//! ```

use stave::face::photo::hex;
use stave::face::{Finish, Hardware, Palette};
use stave::prelude::*;

use crate::engine::{build_of, AlnicoTaps};
use crate::params::{AlnicoParams, Instrument, INSTRUMENTS, POSITIONS};

/// Black pickguard, nickel knobs, amber phosphor.
fn theme() -> Theme {
    let base = Theme::graphite();
    Theme {
        name: "alnico",
        finish: Finish {
            surface: hex(0x1C1C1E),
            plate: hex(0x252528),
            desk: hex(0x0E0E10),
            ..base.finish
        },
        palette: Palette {
            ink: Color::rgba(0.90, 0.89, 0.86, 1.0),
            ink_soft: Color::rgba(0.90, 0.89, 0.86, 0.55),
            accent: Color::rgba(0.86, 0.74, 0.46, 1.0),
            screen: Color::rgba(0.03, 0.03, 0.035, 1.0),
            phosphor: Color::rgba(1.0, 0.76, 0.38, 1.0),
        },
        hardware: Hardware {
            cap: hex(0xB9BBBE),
            pointer: Color::rgba(0.08, 0.08, 0.09, 1.0),
            ..base.hardware
        },
        ..base
    }
}

/// The taps the fretboard reads: each string's fret, then its level.
const TAPS: [TapId; 12] = [
    AlnicoTaps::FRET_1,
    AlnicoTaps::FRET_2,
    AlnicoTaps::FRET_3,
    AlnicoTaps::FRET_4,
    AlnicoTaps::FRET_5,
    AlnicoTaps::FRET_6,
    AlnicoTaps::LEVEL_1,
    AlnicoTaps::LEVEL_2,
    AlnicoTaps::LEVEL_3,
    AlnicoTaps::LEVEL_4,
    AlnicoTaps::LEVEL_5,
    AlnicoTaps::LEVEL_6,
];

fn dim(c: Color, a: f64) -> Color {
    Color::rgba(c.r, c.g, c.b, a)
}

/// A normalized enum bind back to its index.
fn index(normalized: f64, count: usize) -> usize {
    ((normalized * (count - 1) as f64).round() as usize).min(count - 1)
}

/// The fretboard picture: reads instrument, position, coil and pluck
/// (in that order) and the twelve string taps.
fn fretboard(f: &Frame<'_>, r: Rect, s: &mut Scene) {
    let ph = f.theme.palette.phosphor;
    let build = build_of(Instrument(index(f.bound(0), INSTRUMENTS.len()) as u32));
    let position = index(f.bound(1), POSITIONS.len());
    let humbucker = f.bound(2) > 0.5;
    let pluck_mm = f.param(3).map_or(90.0, |p| p.denormalize(f.bound(3)));
    let n = build.strings.len();
    let (x0, w) = (r.x + 14.0, r.w - 28.0);
    let (y0, h) = (r.y + 12.0, r.h - 30.0);
    // Distance from the nut as a fraction of the scale → x.
    let at = |d: f64| x0 + w * d;
    let fret_d = |k: f64| 1.0 - (-k / 12.0).exp2();
    let string_y = |i: usize| y0 + h * (1.0 - (i as f64 + 0.5) / n as f64);
    let line = dim(ph, 0.22);
    // Frets and the nut.
    for k in 0..=build.frets {
        let x = at(fret_d(f64::from(k)));
        let width = if k == 0 { 2.5 } else { 1.0 };
        s.stroke(Path::polyline(&[pt(x, y0), pt(x, y0 + h)]), Stroke::new(line, width));
    }
    // Inlays.
    for k in [3.0, 5.0, 7.0, 9.0, 12.0, 15.0, 17.0, 19.0, 21.0] {
        let x = at(0.5 * (fret_d(k - 1.0) + fret_d(k)));
        s.solid(Path::circle(pt(x, y0 + h + 9.0), 2.0), dim(ph, 0.35));
    }
    // The bridge.
    let xb = at(1.0);
    s.stroke(Path::polyline(&[pt(xb, y0 - 2.0), pt(xb, y0 + h + 2.0)]), Stroke::new(dim(ph, 0.5), 3.0));
    // The pickup's coils.
    let centre = build.pickups_mm[position];
    let coils: &[f64] = if humbucker {
        &[centre - 0.5 * build.coil_spacing_mm, centre + 0.5 * build.coil_spacing_mm]
    } else {
        &[centre]
    };
    for mm in coils {
        let x = at(1.0 - mm / build.scale_mm);
        s.solid(Path::rect(pt(x - 4.0, y0 - 4.0), 8.0, h + 8.0), dim(ph, 0.16));
        s.stroke(Path::rect(pt(x - 4.0, y0 - 4.0), 8.0, h + 8.0), Stroke::new(dim(ph, 0.45), 1.0));
    }
    // The pluck point.
    let xp = at(1.0 - pluck_mm / build.scale_mm);
    s.stroke(
        Path::polyline(&[pt(xp, y0 - 6.0), pt(xp, y0 + h + 6.0)]),
        Stroke::round(dim(f.theme.palette.accent, 0.55), 1.0),
    );
    // The strings, lit where they sound.
    for i in 0..n {
        let y = string_y(i);
        let level = f.tap(TAPS[6 + i]);
        let thick = 0.8 + 1.4 * (n - 1 - i) as f64 / (n - 1) as f64 + if n < 6 { 0.8 } else { 0.0 };
        s.stroke(Path::polyline(&[pt(at(0.0), y), pt(xb, y)]), Stroke::new(dim(ph, 0.3 + 0.6 * level), thick));
        if level > 0.01 {
            let fret = (f.tap(TAPS[i]) * 24.0).round();
            let x = if fret < 0.5 { at(0.0) - 6.0 } else { at(0.5 * (fret_d(fret - 1.0) + fret_d(fret))) };
            s.solid(Path::circle(pt(x, y), 3.0 + 4.0 * level), dim(ph, 0.25 + 0.75 * level));
        }
    }
    let ty = &f.theme.typography;
    s.text_in(pt(at(0.0) + 30.0, r.y + r.h - 4.0), "NECK", ty.caption_size, dim(ph, 0.6), ty.caption);
    s.text_in(pt(xb - 20.0, r.y + r.h - 4.0), "BRIDGE", ty.caption_size, dim(ph, 0.6), ty.caption);
}

/// The fretboard moves while any string sounds.
fn sounding(f: &Frame<'_>) -> bool {
    TAPS[6..].iter().any(|t| f.tap(*t) > 0.0)
}

pub fn face(p: &AlnicoParams) -> Face {
    let theme = theme();
    let gap = theme.space(2);

    let header = row(vec![
        Title::new("ALNICO").tagline("di guitar · bass, physically modelled").node(),
        spacer(),
        Footswitch::bypass(p.bypass.bind()).compact().node(),
    ])
    .gap(theme.space(4))
    .align(Align::Center);

    let board = Plate::titled("FRETBOARD").around(
        Display::new(800.0, 110.0, fretboard)
            .reads(&[p.instrument.bind(), p.position.bind(), p.coil.bind(), p.pluck.bind()])
            .taps(&TAPS)
            .animated_while(sounding)
            .node(),
    );

    let stepper = |b: Bind, label: &'static str| Stepper::new(b).label(label).width(92.0).node();
    let instrument = Plate::titled("INSTRUMENT").around(
        row(vec![stepper(p.instrument.bind(), "TYPE"), stepper(p.tuning.bind(), "TUNING")])
            .gap(gap)
            .align(Align::Center),
    );
    let pickup = Plate::titled("PICKUP").around(
        row(vec![
            stepper(p.position.bind(), "POSITION"),
            Toggle::new(p.coil.bind()).label("COIL").node(),
            Knob::new(p.tone.bind()).small().node(),
            Knob::new(p.cable.bind()).small().node(),
        ])
        .gap(gap)
        .align(Align::Center),
    );
    let hand = Plate::titled("HAND").around(
        row(vec![
            Toggle::new(p.attack.bind()).label("ATTACK").node(),
            Knob::new(p.pluck.bind()).node(),
            Knob::new(p.bite.bind()).node(),
            Knob::new(p.mute.bind()).node(),
            Knob::new(p.release.bind()).small().node(),
        ])
        .gap(gap)
        .align(Align::Center),
    );
    let play = Plate::titled("PLAY").around(
        row(vec![
            stepper(p.legato.bind(), "LEGATO"),
            Knob::new(p.glide.bind()).small().node(),
            Knob::new(p.strum.bind()).small().node(),
            Knob::new(p.vary.bind()).small().node(),
            Knob::new(p.age.bind()).small().node(),
        ])
        .gap(gap)
        .align(Align::Center),
    );
    let out = Plate::titled("OUTPUT").around(
        row(vec![Knob::new(p.bend.bind()).small().node(), Knob::new(p.output.bind()).centered().node()]).gap(gap),
    );
    let controls = column(vec![
        row(vec![instrument, pickup, out]).gap(gap).align(Align::Stretch),
        row(vec![hand, play]).gap(gap).align(Align::Stretch),
    ])
    .gap(gap)
    .align(Align::Stretch);
    let body = column(vec![header, board, controls]).gap(theme.space(4)).align(Align::Stretch);
    Face::new(theme, Panel::default().around(body))
}
