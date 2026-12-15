//! Every check Undertow owes (validation, no allocation, perf, the
//! face's laws, host behaviour), from one line.

stave_test::plugin_checks!(stave_undertow_vst3::Undertow, {
    perf: vec![
        PerfCase { name: "DEFAULT", set: &[] },
        PerfCase { name: "everything on", set: &[("drive", 1.0), ("growl", 1.0), ("root", 18.0), ("focus", 1.0)] },
    ],
    // Output trim stays in the host's menus.
    off_face: &["output"],
});
