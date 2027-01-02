//! The face, as a person uses it: Tolex's own controls do what their
//! legends say (the generic face laws run in `checks.rs`).

use stave_test::face::{dy, FaceDriver, Key};
use stave_tolex_vst3::Tolex;

/// The face fits a 1000 × 720 pt window.
#[test]
fn face_fits_the_window() {
    let (w, h) = FaceDriver::of::<Tolex>().size();
    assert!(w <= 1000.0 && h <= 720.0, "face is {w} x {h}");
}

#[test]
fn dragging_the_drive_knob_up_swings_the_cone_harder_and_shows_it() {
    let mut ui = FaceDriver::of::<Tolex>();
    assert_eq!(ui.value("drive"), 6.0);
    ui.press("drive").move_to(dy(-55.0));
    assert_eq!(
        ui.value("drive"),
        15.0,
        "a quarter of the travel is a quarter of the range"
    );
    assert!(
        ui.shows("15.0 dB"),
        "the readout shows the value while dragging: {:?}",
        ui.texts()
    );
    ui.release().exit();
    ui.assert_bracketed();
}

#[test]
fn the_back_toggle_opens_the_cabinet() {
    let mut ui = FaceDriver::of::<Tolex>();
    assert_eq!(ui.value("back"), 0.0, "BREAKDOWN is closed-back");
    ui.click("back");
    assert_eq!(ui.value("back"), 1.0);
    assert!(ui.shows("OPEN"), "{:?}", ui.texts());
}

#[test]
fn the_keyboard_walks_the_mic_to_the_end_of_its_range() {
    let mut ui = FaceDriver::of::<Tolex>();
    ui.click("mic");
    assert_eq!(ui.focus(), Some(ui.part("mic")));
    ui.key(Key::End);
    assert_eq!(ui.value("mic"), 60.0);
    ui.key(Key::Home);
    assert_eq!(ui.value("mic"), 0.5);
    ui.assert_bracketed();
}

/// THE CONE'S TRACE SCROLLS WHILE IT MOVES, AND ONLY IT REPAINTS: while
/// the cab plays, each 30 Hz frame repaints the trace and response patches,
/// never the window; once it has gone silent and the trace has run flat,
/// no frame repaints anything (an idle editor costs nothing).
#[test]
fn a_playing_face_repaints_what_moves_and_an_idle_one_nothing() {
    use stave_test::face::{Canvas, Damage};
    use stave_test::PluginHarness;

    const FRAME: f64 = 1.0 / 60.0;
    let mut harness = PluginHarness::<Tolex>::new(48_000.0, 800);
    let mut ui = FaceDriver::with_telemetry::<Tolex>(harness.params(), harness.telemetry().clone());
    let (w, h) = ui.size();
    let mut canvas = Canvas::new(0, 0);
    let mut seed = 0x2545_F491_u32;
    let mut noise = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed as f32 / u32::MAX as f32 - 0.5) * 0.5
    };
    assert_eq!(ui.update(2.0, &mut canvas), Damage::Full, "the first frame paints the face");
    // Live damage is paced to the face's 30 Hz, so of 60 vsyncs about
    // every second one paints and the rest paint nothing.
    let mut paints = 0;
    for frame in 0..60 {
        let block: Vec<f32> = (0..800).map(|_| noise()).collect();
        for input in harness.inputs_mut() {
            input.copy_from_slice(&block);
        }
        harness.process(&[]);
        ui.advance(FRAME);
        match ui.update(2.0, &mut canvas) {
            Damage::Parts(patches) => {
                let area: f64 = patches.iter().map(|r| r.w * r.h).sum();
                assert!(area < 0.25 * w * h, "frame {frame}: repainted {area:.0} of {:.0} pt²", w * h);
                paints += 1;
            }
            Damage::None => {}
            Damage::Full => panic!("frame {frame}: a playing cab repaints its patches, not the window"),
        }
    }
    assert!((29..=31).contains(&paints), "a playing cab paints at 30 Hz: {paints} of 60 vsyncs");
    for _ in 0..480 {
        for input in harness.inputs_mut() {
            input.fill(0.0);
        }
        harness.process(&[]);
        ui.advance(FRAME);
        ui.update(2.0, &mut canvas);
    }
    for frame in 0..60 {
        harness.process(&[]);
        ui.advance(FRAME);
        assert_eq!(ui.damage(), Damage::None, "idle frame {frame} repaints");
    }
}
