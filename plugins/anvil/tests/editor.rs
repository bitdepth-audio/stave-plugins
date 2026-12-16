//! The face, as a player uses it: Anvil's own controls do what their
//! legends say (bindings, grabs and the generic face laws run in
//! `checks.rs`).

use stave::face::Visibility;
use stave_anvil_vst3::Anvil;
use stave_test::face::{dy, FaceDriver, Key};

#[test]
fn dragging_the_gain_knob_up_adds_gain() {
    let mut ui = FaceDriver::of::<Anvil>();
    // GAIN lives on the AMP page, the second view behind PEDALS.
    ui.show(&[Visibility::Page { key: 1, page: 1 }]);
    let before = ui.value("gain");
    ui.press("gain").move_to(dy(-40.0));
    assert!(ui.value("gain") > before, "dragging up must add gain");
    ui.release().exit();
    ui.assert_bracketed();
}

#[test]
fn the_keyboard_sends_the_master_to_its_ends() {
    let mut ui = FaceDriver::of::<Anvil>();
    ui.click("output");
    ui.key(Key::End);
    assert_eq!(ui.value("output"), 24.0);
    ui.key(Key::Home);
    assert_eq!(ui.value("output"), -24.0);
    ui.assert_bracketed();
}

#[test]
fn the_bypass_footswitch_latches() {
    let mut ui = FaceDriver::of::<Anvil>();
    ui.click("bypass");
    assert_eq!(ui.value("bypass"), 1.0);
    ui.click("bypass");
    assert_eq!(ui.value("bypass"), 0.0);
}

#[test]
fn load_asks_for_an_audio_file_and_moves_the_selector_to_user() {
    let mut ui = FaceDriver::of::<Anvil>();
    // The CAB page, the third view.
    ui.show(&[Visibility::Page { key: 1, page: 2 }]);
    let load = ui.grabs("cab window")[0].area.centre();
    ui.click(load);
    let request = ui.take_open().expect("LOAD opens the file dialog");
    for ok in ["cab.wav", "Cab.WAV", "cab.aif", "cab.aiff"] {
        assert!(request.accepts(std::path::Path::new(ok)), "{ok}");
    }
    assert!(!ui.deliver(&request, "cab.mp3"), "a type it does not read is refused");
    assert_eq!(ui.value("ir"), 0.0);
    assert!(ui.deliver(&request, "/irs/My Cab.wav"));
    assert_eq!(ui.value("ir"), 3.0, "the USER slot, as an edit the host sees");
    ui.assert_bracketed();
}
