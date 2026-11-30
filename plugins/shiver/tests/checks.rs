//! Every check Shiver owes (validation, no allocation, perf, the
//! face's laws, host behaviour), from one line.

stave_test::plugin_checks!(stave_shiver_vst3::Shiver, {
    perf: vec![
        PerfCase { name: "DEFAULT", set: &[] },
        // Two EL84 pairs, ADAA at a moving bias, the thump following.
        PerfCase { name: "BIAS hot", set: &[("mode", 1.0), ("bias", 1.0), ("depth", 1.0), ("thump", 1.0), ("shape", 1.0)] },
        // Four cascaded two-poles a channel, five waves.
        PerfCase { name: "SPIRAL", set: &[("mode", 4.0), ("depth", 1.0), ("stereo", 90.0), ("swing", 0.5)] },
        PerfCase { name: "WARBLE", set: &[("mode", 6.0), ("depth", 1.0), ("rate", 9.0)] },
        PerfCase { name: "AMPLITUDE optical", set: &[("optical", 1.0), ("depth", 1.0), ("mix", 0.5), ("output", 3.0)] },
    ],
});
