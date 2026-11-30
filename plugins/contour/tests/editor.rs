//! The face, as a person uses it: select, add, delete and drag bands
//! (the generic face laws run in `checks.rs`).

use stave::face::{Gesture, Grab};
use stave_contour_vst3::Contour;
use stave_test::face::{dx, dy, FaceDriver};

/// The page set of the selected band.
const BAND_KEY: u32 = 1;

fn find(ui: &FaceDriver, part: &str, want: impl Fn(&Gesture) -> bool) -> (f64, f64) {
    let grabs: Vec<Grab> = ui.grabs(part);
    let g = grabs.iter().find(|g| want(&g.gesture)).unwrap_or_else(|| panic!("no such grab on {part}: {grabs:?}"));
    let c = g.area.centre();
    (c.x, c.y)
}

#[test]
fn dragging_the_output_bar_up_raises_it() {
    let mut ui = FaceDriver::of::<Contour>();
    ui.press("output").move_to(dy(-55.0)).release();
    assert!(ui.value("output") > 0.0);
    ui.assert_bracketed();
}

#[test]
fn plus_adds_a_band_and_its_cross_deletes_it() {
    let mut ui = FaceDriver::of::<Contour>();
    assert_eq!(ui.value("b5 used"), 0.0);
    let plus = find(&ui, "bands", |g| matches!(g, Gesture::Latch { bind } if bind.name == "b5 used"));
    ui.click(plus);
    assert_eq!(ui.value("b5 used"), 1.0, "+ did not add band 5");
    // Its chip now selects it, and its × deletes it.
    let chip = find(&ui, "bands", |g| matches!(g, Gesture::Page { key: BAND_KEY, page: 4 }));
    ui.click(chip);
    assert_eq!(ui.page(BAND_KEY), 4);
    let cross = find(&ui, "bands", |g| matches!(g, Gesture::Latch { bind } if bind.name == "b5 used"));
    ui.click(cross);
    assert_eq!(ui.value("b5 used"), 0.0, "× did not delete band 5");
    ui.assert_bracketed();
}

#[test]
fn clicking_a_node_selects_it_and_dragging_it_moves_the_band() {
    let mut ui = FaceDriver::of::<Contour>();
    assert_eq!(ui.page(BAND_KEY), 0);
    let node = find(&ui, "spectrum", |g| matches!(g, Gesture::Page { key: BAND_KEY, page: 1 }));
    ui.click(node);
    assert_eq!(ui.page(BAND_KEY), 1, "clicking band 2's node did not select it");
    let (f0, g0) = (ui.value("b2 freq"), ui.value("b2 gain"));
    let pad = find(&ui, "spectrum", |g| matches!(g, Gesture::Pad { x, .. } if x.name == "b2 freq"));
    ui.press(pad).move_to(dx(60.0)).move_to(dy(-30.0)).release();
    assert!(ui.value("b2 freq") > f0 * 1.3, "dragging right left the frequency at {}", ui.value("b2 freq"));
    assert!(ui.value("b2 gain") > g0 + 1.0, "dragging up left the gain at {}", ui.value("b2 gain"));
    ui.assert_bracketed();
}

#[test]
fn the_range_handle_drags_the_dynamic_range() {
    let mut ui = FaceDriver::of::<Contour>();
    ui.click(find(&ui, "spectrum", |g| matches!(g, Gesture::Page { key: BAND_KEY, page: 2 })));
    assert_eq!(ui.value("b3 range"), 0.0);
    let handle = find(&ui, "spectrum", |g| matches!(g, Gesture::Rotary { bind, .. } if bind.name == "b3 range"));
    ui.press(handle).move_to(dy(40.0)).release();
    assert!(ui.value("b3 range") < -3.0, "dragging the range handle down left it at {}", ui.value("b3 range"));
    ui.assert_bracketed();
}
