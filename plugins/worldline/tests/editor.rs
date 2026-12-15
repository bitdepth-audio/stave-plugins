//! The face, as a player uses it: the lanes draw the line (the generic
//! face laws run in `checks.rs`).

use stave_test::face::{dy, FaceDriver};
use stave_worldline_vst3::Worldline;

/// The middle of a lane's column: the window's grabs are the sixteen
/// SPEED columns, then the sixteen JUMP columns.
fn speed_column(ui: &FaceDriver, step: usize) -> (f64, f64) {
    let c = ui.grabs("worldline")[step - 1].area.centre();
    (c.x, c.y)
}

fn jump_column(ui: &FaceDriver, step: usize) -> (f64, f64) {
    let c = ui.grabs("worldline")[16 + step - 1].area.centre();
    (c.x, c.y)
}

#[test]
fn dragging_a_speed_column_down_slows_that_step() {
    let mut ui = FaceDriver::of::<Worldline>();
    let before = ui.value("v5");
    let at = speed_column(&ui, 5);
    ui.press(at).move_to(dy(17.0)).release();
    // The lane is 68 points for −2..2: 17 points is one whole speed.
    assert!((ui.value("v5") - (before - 1.0)).abs() < 1e-6, "v5 {} from {before}", ui.value("v5"));
    assert_eq!(ui.value("v4"), before, "the neighbouring step moved");
    ui.assert_bracketed();
}

#[test]
fn dragging_a_jump_column_up_sends_that_step_back() {
    let mut ui = FaceDriver::of::<Worldline>();
    let at = jump_column(&ui, 14);
    ui.press(at).move_to(dy(-10.0)).release();
    // The lane is 40 points for −8..8: 10 points is four steps.
    assert!((ui.value("j14") - 4.0).abs() < 1e-6, "j14 {}", ui.value("j14"));
    ui.assert_bracketed();
}

#[test]
fn snap_latches() {
    let mut ui = FaceDriver::of::<Worldline>();
    assert_eq!(ui.value("snap"), 1.0);
    ui.click("snap");
    assert_eq!(ui.value("snap"), 0.0);
}
