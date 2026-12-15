//! Every check Lucid owes (validation, no allocation, perf, the face's
//! laws, host behaviour), from one line.

stave_test::plugin_checks!(stave_lucid_vst3::Lucid, {
    perf: vec![
        PerfCase { name: "DEFAULT", set: &[] },
        // Everything moving: full recover and tame, fast, brightened.
        PerfCase {
            name: "full, fast, every bell moving",
            set: &[("recover", 1.0), ("tame", 1.0), ("brighten", 0.6), ("speed", 20.0), ("boost", 3.0), ("mix", 0.7)],
        },
    ],
});
