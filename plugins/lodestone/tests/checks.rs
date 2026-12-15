//! Every check Lodestone owes (validation, no allocation, perf, the
//! face's laws, host behaviour), from one line.

stave_test::plugin_checks!(stave_lodestone_vst3::Lodestone, {
    perf: vec![
        PerfCase { name: "DEFAULT", set: &[] },
        PerfCase { name: "stuck hard, ringing", set: &[("magnet", 1.0), ("wobble", 6.0), ("drift", 1.0)] },
    ],
    // Output trim stays in the host's menus.
    off_face: &["output"],
});
