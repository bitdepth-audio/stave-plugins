//! The face, as a player uses it: the strips' knobs do what their legends
//! say, the face fits, and it reports the sample status.

use stave_splinter_vst3::kit::{ARTICULATIONS, COUNT};
use stave_splinter_vst3::{Splinter, STRIP_NAMES, STRIP_PAGES};
use stave_test::face::{dy, FaceDriver, Key};

/// Flip to the page that holds the strip named `name`.
fn show_strip(ui: &mut FaceDriver, name: &str) {
    for state in ui.states() {
        ui.show(&state);
        if ui.shows(name) {
            return;
        }
    }
    panic!("no page shows {name}");
}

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
    show_strip(&mut ui, "HAT STAND");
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
    let mut ui = FaceDriver::of::<Splinter>();
    for a in &ARTICULATIONS {
        show_strip(&mut ui, a.name);
    }
    assert!(ui.shows("SAMPLES"));
    assert!(!ui.shows("LOAD ERROR"), "the bundled samples load");
}

#[test]
fn every_articulation_is_on_exactly_one_page() {
    let mut seen = [0u32; COUNT];
    for (_, ks) in &STRIP_PAGES {
        for &k in ks.iter() {
            seen[k] += 1;
        }
    }
    assert!(seen.iter().all(|&n| n == 1), "pages cover each strip once: {seen:?}");
}

#[test]
fn a_strip_on_a_hidden_page_still_plays_its_knobs() {
    // Pages are editor-local: a strip's knob works once its page shows,
    // and its value is the param's (not the page's).
    let mut ui = FaceDriver::of::<Splinter>();
    let k = ARTICULATIONS.iter().position(|a| a.id == "stickshot").expect("STICK SHOT");
    show_strip(&mut ui, "STICK SHOT");
    let level = STRIP_NAMES[k][0];
    ui.press(level).move_to(dy(55.0));
    assert!(ui.value(level) < 0.0, "stick shot level {}", ui.value(level));
    ui.release().exit();
    ui.assert_bracketed();
}

/// The face fits a 1280×800 laptop screen with a host's window chrome.
#[test]
fn the_face_fits() {
    let (w, h) = FaceDriver::of::<Splinter>().size();
    assert!(w <= 1100.0 && h <= 680.0, "splinter face is {w}×{h}");
}
