//! The face, as a player uses it: the garden's own controls do what
//! their legends say (the generic face laws run in `checks.rs`).

use stave_smear_vst3::Smear;
use stave_test::face::{dy, FaceDriver, Key};

#[test]
fn dragging_seed_up_drives_the_garden_harder() {
    let mut ui = FaceDriver::of::<Smear>();
    ui.press("seed").move_to(dy(-55.0));
    assert!((ui.value("seed") - 0.75).abs() < 1e-9, "a quarter of the travel: {}", ui.value("seed"));
    ui.release().exit();
    ui.assert_bracketed();
}

#[test]
fn the_keyboard_tops_out_the_output() {
    let mut ui = FaceDriver::of::<Smear>();
    ui.click("output");
    ui.key(Key::End);
    assert_eq!(ui.value("output"), 12.0);
    ui.assert_bracketed();
}

/// The face fits a 1000 × 720 pt window.
#[test]
fn face_fits_the_window() {
    let (w, h) = FaceDriver::of::<Smear>().size();
    assert!(w <= 1000.0 && h <= 720.0, "face is {w} x {h}");
}

/// THE GARDEN MOVES WITH THE SOUND, AND ONLY THE GARDEN REPAINTS: while
/// the plugin plays, each 30 Hz frame repaints the screen's patch and the meters,
/// never the window; once it has gone silent and its taps rest, no frame
/// repaints anything (an idle editor costs nothing).
#[test]
fn a_playing_face_repaints_what_moves_and_an_idle_one_nothing() {
    use stave_test::face::{Canvas, Damage};
    use stave_test::PluginHarness;

    const FRAME: f64 = 1.0 / 60.0;
    let mut harness = PluginHarness::<Smear>::new(48_000.0, 800);
    let mut ui = FaceDriver::with_telemetry::<Smear>(harness.params(), harness.telemetry().clone());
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
                assert!(area < 0.4 * w * h, "frame {frame}: repainted {area:.0} of {:.0} pt²", w * h);
                paints += 1;
            }
            Damage::None => {}
            Damage::Full => panic!("frame {frame}: a playing garden repaints its patches, not the window"),
        }
    }
    assert!((29..=31).contains(&paints), "a playing garden paints at 30 Hz: {paints} of 60 vsyncs");
    // The garden rings on: its taps rest at their floor (−120 dB) some
    // six seconds into the silence.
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
