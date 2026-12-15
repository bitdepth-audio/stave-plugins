//! Every check Strata owes (validation, no allocation, perf, the
//! face's laws, host behaviour), from one line — perf at the default
//! quality and at the heaviest one.

stave_test::plugin_checks!(stave_strata_vst3::Strata, {
    perf: vec![
        PerfCase { name: "DEFAULT", set: &[] },
        PerfCase { name: "BEST", set: &[("adaa", 2.0), ("oversampling", 4.0), ("state", 4.0)] },
    ],
    off_face: &["output"],
});
