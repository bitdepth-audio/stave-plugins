//! Every check Meridian owes (validation, no allocation, perf, the
//! face's laws, host behaviour), from one line.

stave_test::plugin_checks!(stave_meridian_vst3::Meridian, {
    perf: vec![
        PerfCase { name: "DEFAULT", set: &[] },
        PerfCase {
            name: "everything on",
            set: &[("pan", -0.4), ("width", 1.7), ("time pan", 1.5), ("mono below", 180.0), ("mono check", 1.0)],
        },
    ],
});
