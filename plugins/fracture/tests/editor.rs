//! The face, as a person uses it.

use stave_test::face::{dy, FaceDriver};
use stave_fracture_vst3::Fracture;

#[test]
fn dragging_the_output_knob_up_raises_it() {
    let mut ui = FaceDriver::of::<Fracture>();
    ui.press("output").move_to(dy(-55.0)).release();
    assert!(ui.value("output") > 0.0);
    ui.assert_bracketed();
}
