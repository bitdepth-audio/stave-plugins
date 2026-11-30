//! Every check Alnico owes (validation, no allocation under the note
//! storm, perf, the face's laws, host behaviour), from one line. The
//! perf report holds a chord for an instrument (an idle neck's cost is
//! not the number that matters).

stave_test::plugin_checks!(stave_alnico_vst3::Alnico, {
    perf: vec![
        PerfCase { name: "GUITAR CHORD", set: &[] },
        PerfCase { name: "BASS 5 CHORD", set: &[("instrument", 2.0)] },
    ],
});
