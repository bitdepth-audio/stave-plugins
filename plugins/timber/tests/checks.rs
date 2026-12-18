//! Every check Timber owes (VST3 & CLAP host behaviour, zero allocation under
//! a full note/controller storm, CPU budget compliance, and face layout laws).

stave_test::plugin_checks!(stave_timber_vst3::Timber, {
    perf: vec![
        PerfCase { name: "STUDIO", set: &[] },
        PerfCase { name: "ANALOGUE_808", set: &[("circuit", 1.0), ("room", 0.0)] },
        PerfCase { name: "FULL_HYBRID", set: &[("circuit", 0.5), ("punch", 1.6), ("neural", 1.3), ("room", 0.8), ("bleed", 0.8)] },
    ],
});
