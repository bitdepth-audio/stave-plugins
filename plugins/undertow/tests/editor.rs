//! The face, as a player uses it (the generic face laws run in
//! `checks.rs`).

use stave_test::face::{dy, FaceDriver};
use stave_undertow_vst3::Undertow;

#[test]
fn dragging_the_sub_up_raises_it() {
    let mut ui = FaceDriver::of::<Undertow>();
    let before = ui.value("sub");
    ui.press("sub").move_to(dy(-30.0)).release();
    assert!(ui.value("sub") > before);
    ui.assert_bracketed();
}

#[test]
fn the_interval_selector_steps() {
    let mut ui = FaceDriver::of::<Undertow>();
    assert_eq!(ui.value_text("interval"), "−1 OCT");
    ui.click("interval");
    assert_ne!(ui.value_text("interval"), "−1 OCT");
}
