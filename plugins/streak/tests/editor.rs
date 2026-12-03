//! The face, as a person uses it: Streak's own controls do what their
//! legends say (the generic face laws run in `checks.rs`).

use stave_streak_vst3::Streak;
use stave_test::face::{dy, FaceDriver};

#[test]
fn dragging_low_up_raises_the_mask_floor() {
    let mut ui = FaceDriver::of::<Streak>();
    let before = ui.value("low");
    ui.press("low").move_to(dy(-55.0)).release();
    assert!(ui.value("low") > before, "low {} → {}", before, ui.value("low"));
    ui.assert_bracketed();
}

#[test]
fn freeze_latches_and_releases() {
    let mut ui = FaceDriver::of::<Streak>();
    ui.click("freeze");
    assert_eq!(ui.value("freeze"), 1.0);
    ui.click("freeze");
    assert_eq!(ui.value("freeze"), 0.0);
}

#[test]
fn the_mode_toggle_throws_to_live() {
    let mut ui = FaceDriver::of::<Streak>();
    assert_eq!(ui.value("mode"), 0.0);
    ui.click("mode");
    assert_eq!(ui.value("mode"), 1.0);
    ui.assert_bracketed();
}

#[test]
#[ignore = "writes the face to build/streak-face.png for a look; asserts nothing"]
fn picture() {
    let mut ui = FaceDriver::of::<Streak>();
    let canvas = ui.render(1.0);
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../build");
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(format!("{dir}/streak-face.png"), stave_test::image::encode(&stave_test::image::Picture::of(&canvas))).unwrap();
}
