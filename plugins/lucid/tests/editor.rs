//! The face, as a person uses it (the generic face laws run in
//! `checks.rs`).

use stave::face::{Gesture, Grab};
use stave_lucid_vst3::Lucid;
use stave_test::face::{dx, dy, FaceDriver};

fn find(ui: &FaceDriver, part: &str, want: impl Fn(&Gesture) -> bool) -> (f64, f64) {
    let grabs: Vec<Grab> = ui.grabs(part);
    let g = grabs.iter().find(|g| want(&g.gesture)).unwrap_or_else(|| panic!("no such grab on {part}: {grabs:?}"));
    let c = g.area.centre();
    (c.x, c.y)
}

#[test]
fn dragging_the_output_bar_up_raises_it() {
    let mut ui = FaceDriver::of::<Lucid>();
    ui.press("output").move_to(dy(-55.0)).release();
    assert!(ui.value("output") > 0.0);
    ui.assert_bracketed();
}

#[test]
fn the_big_dials_turn_up_with_a_drag() {
    let mut ui = FaceDriver::of::<Lucid>();
    for name in ["recover", "tame", "bias", "brighten", "boost"] {
        let before = ui.value(name);
        ui.press(name).move_to(dy(-60.0)).release();
        assert!(ui.value(name) > before, "{name} stayed at {}", ui.value(name));
    }
    ui.assert_bracketed();
}

#[test]
fn the_low_handle_drags_the_focus_up_the_spectrum() {
    let mut ui = FaceDriver::of::<Lucid>();
    let handle = find(&ui, "display", |g| matches!(g, Gesture::Rotary { bind, travel } if bind.name == "low" && *travel > 400.0));
    ui.press(handle).move_to(dx(300.0)).release();
    assert!(ui.value("low") > 100.0, "dragging the LOW handle right left it at {} Hz", ui.value("low"));
    let handle = find(&ui, "display", |g| matches!(g, Gesture::Rotary { bind, travel } if bind.name == "high" && *travel > 400.0));
    ui.press(handle).move_to(dx(-300.0)).release();
    assert!(ui.value("high") < 5_000.0, "dragging the HIGH handle left left it at {} Hz", ui.value("high"));
    ui.assert_bracketed();
}

#[test]
fn delta_and_level_match_are_one_click_each() {
    let mut ui = FaceDriver::of::<Lucid>();
    assert_eq!((ui.value("delta"), ui.value("level match")), (0.0, 1.0));
    ui.click(find(&ui, "delta", |g| matches!(g, Gesture::Latch { .. })));
    ui.click(find(&ui, "level match", |g| matches!(g, Gesture::Latch { .. })));
    assert_eq!((ui.value("delta"), ui.value("level match")), (1.0, 0.0));
    ui.assert_bracketed();
}

#[test]
fn the_readout_speaks_plainly() {
    use stave_lucid_vst3::bands::{centre, BANDS};
    let curve: Vec<f32> = (0..BANDS).map(|k| if centre(k) > 6_000.0 { -3.0 } else if centre(k) < 200.0 { 2.0 } else { 0.0 }).collect();
    assert_eq!(stave_lucid_vst3::describe(&curve), "Bringing up the lows, calming the highs");
}
