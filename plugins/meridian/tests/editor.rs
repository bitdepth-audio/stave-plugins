//! The face, as a person uses it: the bar on the stage, the big buttons
//! and the studio strip (the generic face laws run in `checks.rs`).

use stave::face::{Area, Gesture, Grab};
use stave::prelude::ParamId;
use stave_meridian_vst3::Meridian;
use stave_test::face::{dx, dy, FaceDriver};

const PAN: ParamId = ParamId(3);
const WIDTH: ParamId = ParamId(4);

fn stage(ui: &FaceDriver) -> Vec<Grab> {
    ui.grabs("stage")
}

fn centre(g: &Grab) -> (f64, f64) {
    let c = g.area.centre();
    (c.x, c.y)
}

/// The bar's middle: the Rotary on pan.
fn middle(ui: &FaceDriver) -> (f64, f64) {
    let g = stage(ui).into_iter().find(|g| matches!(g.gesture, Gesture::Rotary { bind, .. } if bind.id == PAN)).expect("the middle");
    centre(&g)
}

/// The left (`-1`) or right (`1`) stretch handle.
fn handle(ui: &FaceDriver, side: f64) -> (f64, f64) {
    let g = stage(ui)
        .into_iter()
        .find(|g| matches!(g.area, Area::Circle { .. }) && matches!(g.gesture, Gesture::Rotary { travel, .. } if travel * side > 0.0))
        .expect("a handle");
    centre(&g)
}

/// Big button `i` (Left, Middle, Right, Tiny, Normal, Huge, Start over).
fn button(ui: &FaceDriver, i: usize) -> (f64, f64) {
    let grabs = stage(ui);
    centre(&grabs[grabs.len() - 7 + i])
}

#[test]
fn dragging_the_middle_right_moves_the_sound_right() {
    let mut ui = FaceDriver::of::<Meridian>();
    ui.press(middle(&ui)).move_to(dx(80.0)).release();
    assert!(ui.value("pan") > 0.2, "pan {}", ui.value("pan"));
    assert_eq!(ui.value("width"), 1.0, "the size moved");
    ui.assert_bracketed();
}

#[test]
fn the_bar_follows_the_hand() {
    let mut ui = FaceDriver::of::<Meridian>();
    ui.set("width", 0.4);
    let (x0, _) = middle(&ui);
    ui.press(middle(&ui)).move_to(dx(-60.0)).release();
    let (x1, _) = middle(&ui);
    assert!((x1 - (x0 - 60.0)).abs() < 1e-6, "the middle is at {x1}, the hand at {}", x0 - 60.0);
}

#[test]
fn pulling_either_end_outward_makes_it_wider() {
    for side in [-1.0, 1.0] {
        let mut ui = FaceDriver::of::<Meridian>();
        ui.set("width", 0.5);
        ui.press(handle(&ui, side)).move_to(dx(40.0 * side)).release();
        assert!(ui.value("width") > 0.6, "side {side}: width {}", ui.value("width"));
        assert_eq!(ui.value("pan"), 0.0, "side {side}: the sound moved");
        ui.assert_bracketed();
    }
}

#[test]
fn pulling_past_the_speaker_goes_over_100() {
    let mut ui = FaceDriver::of::<Meridian>();
    ui.press(handle(&ui, 1.0)).move_to(dx(120.0)).release();
    assert!(ui.value("width") > 1.2, "width {}", ui.value("width"));
}

#[test]
fn pressing_the_empty_track_jumps_the_sound_there() {
    let mut ui = FaceDriver::of::<Meridian>();
    ui.set("width", 0.2);
    let pad = stage(&ui).into_iter().find(|g| matches!(g.gesture, Gesture::Pad { x, .. } if x.id == PAN)).expect("the empty track");
    let (x, y) = centre(&pad);
    ui.click((x, y));
    assert!(ui.value("pan") < -0.3, "pan {}", ui.value("pan"));
    assert!((ui.value("width") - 0.2).abs() < 1e-9, "the size moved: {}", ui.value("width"));
    ui.assert_bracketed();
}

#[test]
fn double_clicking_the_middle_centres_it() {
    let mut ui = FaceDriver::of::<Meridian>();
    ui.set("pan", 0.6);
    ui.double_click(middle(&ui));
    assert_eq!(ui.value("pan"), 0.0);
}

#[test]
fn the_wheel_over_the_stage_changes_the_size() {
    let mut ui = FaceDriver::of::<Meridian>();
    let air = stage(&ui).into_iter().next().expect("the air");
    ui.wheel(centre(&air), 3.0);
    assert!(ui.value("width") > 1.0);
    ui.press(centre(&air)).move_to(dy(60.0)).release();
    assert!(ui.value("width") < 1.0);
}

#[test]
fn the_big_buttons_say_where_and_how_big() {
    let mut ui = FaceDriver::of::<Meridian>();
    ui.set("width", 0.7);
    ui.click(button(&ui, 0));
    assert_eq!((ui.value("pan"), ui.value("width")), (-1.0, 0.7), "Left");
    ui.click(button(&ui, 2));
    assert_eq!(ui.value("pan"), 1.0, "Right");
    ui.click(button(&ui, 1));
    assert_eq!(ui.value("pan"), 0.0, "Middle");
    ui.set("pan", 0.3);
    ui.click(button(&ui, 3));
    // The held pan goes through the host's normalized value: an ulp.
    assert!((ui.value("pan") - 0.3).abs() < 1e-12 && ui.value("width") == 0.0, "Tiny");
    ui.click(button(&ui, 4));
    assert_eq!(ui.value("width"), 1.0, "Normal");
    ui.click(button(&ui, 5));
    assert!((ui.value("width") - 1.6).abs() < 1e-12, "Huge");
    ui.assert_bracketed();
}

#[test]
fn start_over_puts_everything_back() {
    let mut ui = FaceDriver::of::<Meridian>();
    for _ in 0..2 {
        for (name, v) in [("pan", -0.5), ("width", 1.8), ("law", 3.0), ("time pan", 1.0), ("swap", 1.0), ("mono check", 1.0)] {
            ui.set(name, v);
        }
        ui.click(button(&ui, 6));
        for (name, v) in [("pan", 0.0), ("width", 1.0), ("law", 1.0), ("time pan", 0.0), ("swap", 0.0), ("mono check", 0.0)] {
            assert_eq!(ui.value(name), v, "{name}");
        }
    }
}

#[test]
fn the_readout_says_it_in_plain_words() {
    let mut ui = FaceDriver::of::<Meridian>();
    assert!(ui.shows("In the middle") && ui.shows("Normal size"));
    ui.set("pan", -0.2).set("width", 1.8);
    assert!(ui.shows("A little to the left") && ui.shows("Huge, past the speakers"));
}

#[test]
fn every_control_is_on_the_face() {
    let ui = FaceDriver::of::<Meridian>();
    for name in ["pan", "width", "law", "mode", "time pan", "mono below", "swap", "flip L", "flip R", "output", "mono check", "bypass"] {
        let id = ui.table_params().into_iter().find(|(n, _)| *n == name).map(|(_, id)| id).expect(name);
        let moved = ["stage", "studio"].iter().flat_map(|p| ui.grabs(*p)).any(|g| g.gesture.binds().iter().any(|b| b.id == id));
        assert!(moved, "{name} has no control");
    }
}

#[test]
fn the_studio_law_segments_choose() {
    let mut ui = FaceDriver::of::<Meridian>();
    let seg = ui
        .grabs("studio")
        .into_iter()
        .find(|g| matches!(g.gesture, Gesture::Choose { bind, step: 3 } if bind.name == "law"))
        .expect("the -6 segment");
    ui.click(centre(&seg));
    assert_eq!(ui.value("law"), 3.0);
}

#[test]
fn dragging_output_up_raises_it() {
    let mut ui = FaceDriver::of::<Meridian>();
    let g = ui
        .grabs("studio")
        .into_iter()
        .find(|g| matches!(g.gesture, Gesture::Rotary { bind, .. } if bind.name == "output"))
        .expect("output");
    ui.press(centre(&g)).move_to(dy(-20.0)).release();
    assert!(ui.value("output") > 0.0);
    ui.assert_bracketed();
}

#[test]
fn width_id_is_stable() {
    let ui = FaceDriver::of::<Meridian>();
    assert!(ui.table_params().contains(&("width", WIDTH)));
}
