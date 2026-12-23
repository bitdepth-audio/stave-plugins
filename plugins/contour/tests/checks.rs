//! Every check Contour owes (validation, no allocation, perf, the
//! face's laws, host behaviour), from one line.

stave_test::plugin_checks!(stave_contour_vst3::Contour, {
    perf: vec![
        PerfCase { name: "DEFAULT", set: &[] },
        // Every slot a dynamic bell, always over threshold, resonance in.
        PerfCase {
            name: "eight dynamic bands + resonance",
            set: &[
                ("b1 type", 0.0), ("b4 type", 0.0),
                ("b5 used", 1.0), ("b6 used", 1.0), ("b7 used", 1.0), ("b8 used", 1.0),
                ("b1 range", -12.0), ("b2 range", -12.0), ("b3 range", -12.0), ("b4 range", 12.0),
                ("b5 range", -12.0), ("b6 range", -12.0), ("b7 range", 12.0), ("b8 range", -12.0),
                ("b1 threshold", -60.0), ("b2 threshold", -60.0), ("b3 threshold", -60.0), ("b4 threshold", -60.0),
                ("b5 threshold", -60.0), ("b6 threshold", -60.0), ("b7 threshold", -60.0), ("b8 threshold", -60.0),
            ],
        },
        // Every slot a 48 dB/oct cut on its own side (the most stages).
        PerfCase {
            name: "eight 48 dB cuts on M/S",
            set: &[
                ("b5 used", 1.0), ("b6 used", 1.0), ("b7 used", 1.0), ("b8 used", 1.0),
                ("b1 type", 4.0), ("b2 type", 4.0), ("b3 type", 4.0), ("b4 type", 4.0),
                ("b5 type", 5.0), ("b6 type", 5.0), ("b7 type", 5.0), ("b8 type", 5.0),
                ("b1 slope", 3.0), ("b2 slope", 3.0), ("b3 slope", 3.0), ("b4 slope", 3.0),
                ("b5 slope", 3.0), ("b6 slope", 3.0), ("b7 slope", 3.0), ("b8 slope", 3.0),
                ("b2 stereo", 3.0), ("b3 stereo", 4.0), ("b6 stereo", 3.0), ("b7 stereo", 4.0),
            ],
        },
    ],
});

#[test]
fn controller_pages_and_macros_name_valid_parameters() {
    use stave::prelude::{AnyParam, Plugin};
    let params = stave_contour_vst3::ContourParams::default();
    let controls = stave_contour_vst3::Contour::controls(&params);
    assert_eq!(controls.pages.len(), 3);
    assert_eq!(controls.macros.len(), 3);
    controls.check(&params).expect("plugin controller declaration");
    assert_eq!(params.output.meta().role, Some(stave::Role::Gain));
}
