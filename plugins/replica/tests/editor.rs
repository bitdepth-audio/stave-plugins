//! The face, as a person uses it: every control is there, the file
//! choosers drop down the captures folder, choosing a row moves the
//! chooser (the generic face laws run in `checks.rs`).

mod common;

use common::{fixture, scratch};
use stave_replica_vst3::Replica;
use stave_test::face::{dy, FaceDriver};

#[test]
fn every_control_is_on_the_face() {
    let ui = FaceDriver::of::<Replica>();
    for name in ["input", "output", "mix", "bypass", "model", "ir", "ir mix", "model file", "ir file"] {
        assert!(!ui.grabs(name).is_empty(), "{name} has no control");
    }
}

#[test]
fn dragging_input_up_drives_harder() {
    let mut ui = FaceDriver::of::<Replica>();
    ui.press("input").move_to(dy(-50.0)).release();
    assert!(ui.value("input") > 0.0);
    ui.assert_bracketed();
}

#[test]
fn the_model_chooser_drops_down_the_captures_folder() {
    let dir = scratch("face");
    for name in ["Bravo Pre", "Alpha Amp"] {
        std::fs::copy(fixture("nano.replica.json"), dir.join(format!("{name}.replica.json"))).unwrap();
    }
    std::env::set_var("REPLICA_CAPTURES", &dir);
    let mut ui = FaceDriver::of::<Replica>();
    ui.click("model file");
    let rows = ui.runtime().menu_rows(ui.controller());
    assert_eq!(rows.len(), 3, "none and two files");
    // The last row is the second file alphabetically: step 2.
    let last = rows[2];
    ui.click(stave::face::prelude::pt(last.x + last.w / 2.0, last.y + last.h / 2.0));
    assert_eq!(ui.value("model file"), 2.0);
    assert!(ui.runtime().menu_rows(ui.controller()).is_empty());
}
