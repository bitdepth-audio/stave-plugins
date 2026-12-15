//! The face, as a person uses it.

use stave_strata_vst3::Strata;
use stave_test::face::{dy, FaceDriver};

#[test]
fn dragging_gain_up_raises_it() {
    let mut ui = FaceDriver::of::<Strata>();
    let before = ui.value("gain");
    ui.press("gain").move_to(dy(-55.0)).release();
    assert!(ui.value("gain") > before);
    ui.assert_bracketed();
}

#[test]
fn dragging_voltage_down_starves_it() {
    let mut ui = FaceDriver::of::<Strata>();
    ui.press("voltage").move_to(dy(60.0)).release();
    assert!(ui.value("voltage") < 9.0);
    ui.assert_bracketed();
}
