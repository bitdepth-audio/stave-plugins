//! Every check Fracture owes (validation, no allocation, perf, the
//! face's laws, host behaviour), from one line.

stave_test::plugin_checks!(stave_fracture_vst3::Fracture, {
    perf: vec![PerfCase { name: "DEFAULT", set: &[] }],
});
