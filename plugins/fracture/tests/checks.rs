//! Every check Fracture owes (validation with a held chord, no
//! allocation under the note storm, perf, the face's laws, host
//! behaviour), from one line. The perf report holds a chord for an
//! instrument (an idle choir's cost is not the number that matters):
//! the defaults, and everything that costs turned up.

stave_test::plugin_checks!(stave_fracture_vst3::Fracture, {
    perf: vec![
        PerfCase { name: "CHORD", set: &[] },
        PerfCase { name: "SHATTER", set: &[("stutter", 1.0), ("rate", 18.0), ("edge", 1.0), ("shimmer", 0.8), ("drive", 0.85), ("scatter", 0.7), ("detune", 0.6)] },
    ],
});
