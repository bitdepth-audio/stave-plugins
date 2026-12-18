//! Timber's face laws: every piece strip is reachable across the two pages,
//! every piece appears on exactly one page, and dragging controls updates
//! the declared parameters cleanly.

use drumcore::PieceId;
use stave_test::face::{dy, FaceDriver};
use stave_timber_vst3::{Timber, STRIP_NAMES, STRIP_PAGES};

fn show_strip(ui: &mut FaceDriver, title: &str) {
    for state in ui.states() {
        ui.show(&state);
        if ui.shows(title) {
            return;
        }
    }
    panic!("no page shows {title}");
}

#[test]
fn every_piece_is_on_exactly_one_page_and_reachable() {
    let mut seen = [0u32; PieceId::COUNT];
    for (_, ks) in &STRIP_PAGES {
        for &k in *ks {
            seen[k] += 1;
        }
    }
    assert!(seen.iter().all(|&n| n == 1), "pages cover every piece once: {seen:?}");

    let mut ui = FaceDriver::of::<Timber>();
    for p in PieceId::ALL {
        show_strip(&mut ui, p.title());
    }
}

#[test]
fn dragging_model_and_strip_knobs_moves_values() {
    let mut ui = FaceDriver::of::<Timber>();
    let before = ui.value("circuit");
    ui.press("circuit").move_to(dy(-55.0)).release();
    assert!(ui.value("circuit") > before);
    ui.assert_bracketed();

    show_strip(&mut ui, "HI-HAT");
    let hat_level = STRIP_NAMES[PieceId::HiHat.index()][0];
    ui.press(hat_level).move_to(dy(50.0)).release();
    assert!(ui.value(hat_level) < 0.0);
    ui.assert_bracketed();
}
