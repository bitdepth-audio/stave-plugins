//! The face, as a player uses it: the strips' knobs do what their legends
//! say, the face fits, and it reports the sample status.

use stave_splinter_vst3::{Splinter, STRIP_NAMES};
use stave_test::face::{dy, FaceDriver, Key};

#[test]
fn dragging_a_strip_level_down_lowers_it() {
    let mut ui = FaceDriver::of::<Splinter>();
    let level = STRIP_NAMES[0][0];
    ui.press(level).move_to(dy(55.0));
    assert!(ui.value(level) < 0.0, "rimshot level {}", ui.value(level));
    ui.release().exit();
    ui.assert_bracketed();
}

#[test]
fn double_click_recentres_a_pan() {
    let mut ui = FaceDriver::of::<Splinter>();
    let pan = STRIP_NAMES[9][3];
    ui.click(pan).key(Key::End);
    assert_eq!(ui.value(pan), 1.0);
    ui.double_click(pan);
    assert!((ui.value(pan) - -0.45).abs() < 1e-6, "back to the kit default: {}", ui.value(pan));
    ui.assert_bracketed();
}

#[test]
fn the_bypass_footswitch_latches() {
    let mut ui = FaceDriver::of::<Splinter>();
    ui.click("bypass");
    assert_eq!(ui.value("bypass"), 1.0);
}

#[test]
fn the_face_names_every_strip_and_no_load_error() {
    let ui = FaceDriver::of::<Splinter>();
    for a in &stave_splinter_vst3::kit::ARTICULATIONS {
        assert!(ui.shows(a.name), "no {} strip", a.name);
    }
    assert!(ui.shows("SAMPLES"));
    assert!(!ui.shows("LOAD ERROR"), "the bundled samples load");
}

/// The face fits a 1280×800 laptop screen with a host's window chrome.
#[test]
fn the_face_fits() {
    let (w, h) = FaceDriver::of::<Splinter>().size();
    assert!(w <= 1100.0 && h <= 680.0, "splinter face is {w}×{h}");
}
