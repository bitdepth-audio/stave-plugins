//! The face, as a person uses it: the readout, the big mode buttons,
//! the RATE and DEPTH sliders and quick buttons, and the strip (the
//! generic face laws run in `checks.rs`).

use stave::face::{Gesture, Grab};
use stave_shiver_vst3::Shiver;
use stave_test::face::{dy, FaceDriver};

fn centre(g: &Grab) -> (f64, f64) {
    let c = g.area.centre();
    (c.x, c.y)
}

/// Mode button `k`.
fn mode_button(ui: &FaceDriver, k: u32) -> (f64, f64) {
    let g = ui.grabs("stage").into_iter().find(|g| matches!(g.gesture, Gesture::Choose { bind, step } if bind.name == "mode" && step == k)).expect("a mode button");
    centre(&g)
}

/// The quick buttons (Slow, Medium, Fast, Sync, Gentle, Deep, Full, Start over): the stage's last eight grabs.
fn quick(ui: &FaceDriver, i: usize) -> (f64, f64) {
    let grabs = ui.grabs("stage");
    centre(&grabs[grabs.len() - 8 + i])
}

/// The RATE (0) or DEPTH (1) slider's grab.
fn slider(ui: &FaceDriver, i: usize) -> Grab {
    ui.grabs("stage").into_iter().filter(|g| matches!(g.gesture, Gesture::Pad { .. })).nth(i).expect("a slider")
}

#[test]
fn the_mode_buttons_choose_the_mode() {
    let mut ui = FaceDriver::of::<Shiver>();
    for k in [2, 6, 0, 4] {
        ui.click(mode_button(&ui, k));
        assert_eq!(ui.value("mode"), f64::from(k));
    }
}

#[test]
fn the_readout_says_it_in_plain_words() {
    let mut ui = FaceDriver::of::<Shiver>();
    assert!(ui.shows("Steady, deep throb · volume"), "the default readout");
    ui.set("mode", 2.0).set("rate", 1.5);
    assert!(ui.shows("Slow, deep throb · harmonic"));
    ui.set("depth", 0.0);
    assert!(ui.shows("Still · harmonic"));
}

#[test]
fn pressing_the_rate_slider_sets_the_rate_there() {
    let mut ui = FaceDriver::of::<Shiver>();
    let g = slider(&ui, 0);
    let Gesture::Pad { area, .. } = g.gesture else { unreachable!() };
    // The far right of the track: the fastest; the depth is held.
    ui.click((area.x + area.w - 1.0, centre(&g).1));
    assert!(ui.value("rate") > 19.0, "rate {}", ui.value("rate"));
    assert!((ui.value("depth") - 0.6).abs() < 1e-9, "the depth moved: {}", ui.value("depth"));
    ui.assert_bracketed();
}

#[test]
fn pressing_the_depth_slider_sets_the_depth_there() {
    let mut ui = FaceDriver::of::<Shiver>();
    let g = slider(&ui, 1);
    let Gesture::Pad { area, .. } = g.gesture else { unreachable!() };
    ui.click((area.x + area.w * 0.25, centre(&g).1));
    assert!((ui.value("depth") - 0.25).abs() < 0.01, "depth {}", ui.value("depth"));
    assert!((ui.value("rate") - 4.0).abs() < 1e-9, "the rate moved: {}", ui.value("rate"));
}

#[test]
fn the_quick_buttons_set_speed_and_depth() {
    let mut ui = FaceDriver::of::<Shiver>();
    ui.click(quick(&ui, 0));
    assert!((ui.value("rate") - 1.0).abs() < 1e-9, "Slow: {}", ui.value("rate"));
    ui.click(quick(&ui, 2));
    assert!((ui.value("rate") - 9.0).abs() < 1e-9, "Fast: {}", ui.value("rate"));
    ui.click(quick(&ui, 6));
    assert_eq!(ui.value("depth"), 1.0, "Full");
    ui.click(quick(&ui, 4));
    assert!((ui.value("depth") - 0.3).abs() < 1e-9, "Gentle");
    assert!((ui.value("rate") - 9.0).abs() < 1e-9, "Gentle moved the rate");
    ui.assert_bracketed();
}

#[test]
fn with_sync_on_the_speed_controls_pick_note_values() {
    let mut ui = FaceDriver::of::<Shiver>();
    ui.click(quick(&ui, 3));
    assert_eq!(ui.value("sync"), 1.0, "Sync");
    ui.click(quick(&ui, 2));
    assert_eq!(ui.value("division"), 11.0, "Fast is sixteenths");
    ui.click(quick(&ui, 0));
    assert_eq!(ui.value("division"), 5.0, "Slow is quarters");
    assert!(ui.shows("1/4"), "the slider names the note");
    // The slider's far left is the longest note.
    let g = slider(&ui, 0);
    let Gesture::Pad { area, .. } = g.gesture else { unreachable!() };
    ui.click((area.x + 1.0, centre(&g).1));
    assert_eq!(ui.value("division"), 0.0);
}

#[test]
fn start_over_puts_everything_back() {
    let mut ui = FaceDriver::of::<Shiver>();
    for (name, v) in [("mode", 4.0), ("rate", 12.0), ("depth", 0.1), ("shape", 1.0), ("sync", 1.0), ("optical", 1.0)] {
        ui.set(name, v);
    }
    ui.click(quick(&ui, 7));
    for (name, v) in [("mode", 0.0), ("rate", 4.0), ("depth", 0.6), ("shape", 0.0), ("sync", 0.0), ("optical", 0.0)] {
        assert_eq!(ui.value(name), v, "{name}");
    }
}

#[test]
fn dragging_up_on_the_display_deepens_it() {
    let mut ui = FaceDriver::of::<Shiver>();
    let scope = ui.grabs("stage").into_iter().next().expect("the display");
    ui.press(centre(&scope)).move_to(dy(-40.0)).release();
    assert!(ui.value("depth") > 0.6, "depth {}", ui.value("depth"));
    ui.assert_bracketed();
}

#[test]
fn dragging_the_output_up_raises_it() {
    let mut ui = FaceDriver::of::<Shiver>();
    let g = ui.grabs("strip").into_iter().find(|g| matches!(g.gesture, Gesture::Rotary { bind, .. } if bind.name == "output")).expect("output");
    ui.press(centre(&g)).move_to(dy(-20.0)).release();
    assert!(ui.value("output") > 0.0);
    ui.assert_bracketed();
}

#[test]
fn the_note_arrows_step_the_division() {
    let mut ui = FaceDriver::of::<Shiver>();
    let up = ui.grabs("strip").into_iter().find(|g| matches!(g.gesture, Gesture::Nudge { delta: 1, .. })).expect("the > arrow");
    ui.click(centre(&up));
    assert_eq!(ui.value("division"), 9.0);
}

#[test]
fn every_control_is_on_the_face() {
    let ui = FaceDriver::of::<Shiver>();
    for (name, id) in ui.table_params() {
        let moved = ["stage", "strip"].iter().flat_map(|p| ui.grabs(*p)).any(|g| g.gesture.binds().iter().any(|b| b.id == id));
        assert!(moved, "{name} has no control");
    }
}
