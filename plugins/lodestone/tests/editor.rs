//! The face, as a person uses it.

use stave_lodestone_vst3::Lodestone;
use stave_test::face::{dy, FaceDriver};

#[test]
fn dragging_magnet_up_makes_the_wells_stronger() {
    let mut ui = FaceDriver::of::<Lodestone>();
    let before = ui.value("magnet");
    ui.press("magnet").move_to(dy(-40.0)).release();
    assert!(ui.value("magnet") > before);
    ui.assert_bracketed();
}

#[test]
fn every_control_is_on_the_face() {
    let ui = FaceDriver::of::<Lodestone>();
    for name in ["magnet", "grid", "follow", "pull", "wobble", "drift", "mix"] {
        assert!(!ui.grabs(name).is_empty(), "{name} has no control");
    }
}
