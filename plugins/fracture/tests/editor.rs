//! The face, as a person uses it: Fracture's controls do what their
//! legends say (the generic face laws run in `checks.rs`), and the
//! layout keeps its own rules — rows on one line, plates edge to edge.

use stave_fracture_vst3::Fracture;
use stave_test::face::{dy, FaceDriver};

#[test]
fn dragging_vowel_up_moves_toward_u() {
    let mut ui = FaceDriver::of::<Fracture>();
    let before = ui.value("vowel");
    ui.press("vowel").move_to(dy(-55.0)).release();
    assert!(ui.value("vowel") > before);
    ui.assert_bracketed();
}

#[test]
fn dragging_stutter_down_softens_the_chop() {
    let mut ui = FaceDriver::of::<Fracture>();
    let before = ui.value("stutter");
    ui.press("stutter").move_to(dy(40.0)).release();
    assert!(ui.value("stutter") < before);
    ui.assert_bracketed();
}

#[test]
fn dragging_the_output_knob_up_raises_it() {
    let mut ui = FaceDriver::of::<Fracture>();
    ui.press("output").move_to(dy(-55.0)).release();
    assert!(ui.value("output") > 0.0);
    ui.assert_bracketed();
}

/// Every legend in a row reads on one line (controls sit bottoms
/// aligned), and both rows' first plates hold their controls the same
/// distance in from the edge.
#[test]
fn the_rows_line_up() {
    let ui = FaceDriver::of::<Fracture>();
    let bottom = |name: &str| {
        let r = ui.rect(name);
        r.y + r.h
    };
    for row in [&["mouth", "vowel", "focus", "stutter", "rate", "edge"][..], &["attack", "release", "detune", "sub", "shimmer", "drive", "scatter", "output"][..]] {
        let b: Vec<f64> = row.iter().map(|n| bottom(n)).collect();
        assert!(b.iter().all(|y| (y - b[0]).abs() < 0.5), "{row:?} bottoms {b:?}");
    }
    let (top, low) = (ui.rect("mouth").x, ui.rect("attack").x);
    assert!((top - low).abs() < 1.0, "the plates' margins match: {top} vs {low}");
}
