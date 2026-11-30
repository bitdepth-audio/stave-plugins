//! Every check Ballast owes (validation, no allocation while every param
//! moves, perf, the face's laws, host behaviour), from one line.

stave_test::plugin_checks!(stave_ballast_vst3::Ballast, {
    perf: vec![
        PerfCase { name: "DEFAULT", set: &[] },
        PerfCase { name: "LAPTOP SPEAKERS", set: &[("freq", 110.0), ("intensity", 0.8), ("character", 0.4), ("original", -6.0)] },
    ],
});
