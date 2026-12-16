//! The face, as a player uses it: Alnico's own controls do what their
//! legends say (the generic face laws run in `checks.rs`).

use stave_alnico_vst3::Alnico;
use stave_test::face::{dy, FaceDriver, Key};

#[test]
fn dragging_the_mute_up_palms_the_strings() {
    let mut ui = FaceDriver::of::<Alnico>();
    ui.press("mute").move_to(dy(-55.0));
    assert!(ui.value("mute") > 0.2, "a quarter of the travel: {}", ui.value("mute"));
    ui.release().exit();
    ui.assert_bracketed();
}

#[test]
fn the_instrument_steps_to_bass_from_the_keyboard() {
    let mut ui = FaceDriver::of::<Alnico>();
    ui.click("instrument");
    ui.key(Key::End);
    assert_eq!(ui.value_text("instrument"), "BASS 5");
    ui.assert_bracketed();
}

#[test]
fn the_bypass_footswitch_latches() {
    let mut ui = FaceDriver::of::<Alnico>();
    ui.click("bypass");
    assert_eq!(ui.value("bypass"), 1.0);
    ui.click("bypass");
    assert_eq!(ui.value("bypass"), 0.0);
}

/// The face fits the window budget.
#[test]
fn the_face_fits() {
    let (w, h) = FaceDriver::of::<Alnico>().size();
    assert!(w <= 1000.0 && h <= 720.0, "alnico face is {w}×{h}");
}

/// Writes build/listen/alnico-face.png: the face with an open E chord
/// shape lit on the fretboard (BoxText stands in for the font).
#[test]
#[ignore = "writes a picture of the face; asserts nothing"]
fn picture_of_the_face() {
    use stave_alnico_vst3::AlnicoTaps;
    let mut ui = FaceDriver::of::<Alnico>();
    for (s, (fret, level)) in [(0.0, 0.8), (2.0, 0.7), (2.0, 0.6), (1.0, 0.5), (0.0, 0.4), (0.0, 0.3)].iter().enumerate() {
        ui.tap(AlnicoTaps::FRETS[s], fret / 24.0);
        ui.tap(AlnicoTaps::LEVELS[s], *level);
    }
    let canvas = ui.render(1.0);
    let pic = stave_test::image::Picture::of(&canvas);
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/listen");
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(format!("{dir}/alnico-face.png"), stave_test::image::encode(&pic)).unwrap();
}
