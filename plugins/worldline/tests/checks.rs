//! Every check Worldline owes (validation, no allocation, perf, the
//! face's laws, host behaviour), from one line.

stave_test::plugin_checks!(stave_worldline_vst3::Worldline, {
    perf: vec![
        PerfCase { name: "DEFAULT", set: &[] },
        PerfCase {
            name: "long grains, sprayed, folded, pitched up",
            set: &[("size", 250.0), ("spray", 1.0), ("fold", 1.0), ("pitch", 12.0)],
        },
        PerfCase { name: "short grains, stretch", set: &[("size", 8.0), ("doppler", 0.0)] },
        // The widest read: catching up at twice speed, an octave up (rate 4).
        PerfCase {
            name: "rate 4: catch-up, an octave up",
            set: &[("pitch", 12.0), ("v9", 2.0), ("v10", 2.0), ("v11", 2.0), ("v12", 2.0),
                   ("v13", 2.0), ("v14", 2.0), ("v15", 2.0), ("v16", 2.0)],
        },
    ],
    // Output trim stays in the host's menus.
    off_face: &["output"],
});
