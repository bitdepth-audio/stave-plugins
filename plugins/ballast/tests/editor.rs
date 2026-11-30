//! The face, as a person uses it: Ballast's own controls do what their
//! legends say (the generic face laws run in `checks.rs`).

use stave_ballast_vst3::Ballast;
use stave_test::face::{dy, FaceDriver, Key};

#[test]
fn dragging_intensity_up_raises_it() {
    let mut ui = FaceDriver::of::<Ballast>();
    let before = ui.value("intensity");
    ui.press("intensity").move_to(dy(-40.0)).release();
    assert!(ui.value("intensity") > before);
    ui.assert_bracketed();
}

#[test]
fn the_keyboard_sends_freq_to_its_ends() {
    let mut ui = FaceDriver::of::<Ballast>();
    ui.click("freq");
    ui.key(Key::End);
    assert_eq!(ui.value("freq"), 250.0);
    ui.key(Key::Home);
    assert_eq!(ui.value("freq"), 40.0);
    ui.assert_bracketed();
}

#[test]
fn solo_and_bypass_latch() {
    let mut ui = FaceDriver::of::<Ballast>();
    for name in ["solo", "bypass"] {
        ui.click(name);
        assert_eq!(ui.value(name), 1.0, "{name}");
        ui.click(name);
        assert_eq!(ui.value(name), 0.0, "{name}");
    }
}

#[test]
fn every_control_is_on_the_face() {
    let ui = FaceDriver::of::<Ballast>();
    for name in ["freq", "intensity", "character", "original", "output", "solo", "bypass"] {
        assert!(!ui.grabs(name).is_empty(), "{name} has no control");
    }
}
