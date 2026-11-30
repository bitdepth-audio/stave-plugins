//! Every check Replica owes (validation, no allocation, perf, the
//! face's laws, host behaviour), from one line.

stave_test::plugin_checks!(stave_replica_vst3::Replica, {
    perf: vec![PerfCase { name: "DEFAULT", set: &[] }],
});
