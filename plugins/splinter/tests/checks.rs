//! Every check Splinter owes (validation, no allocation under the note
//! storm, perf, the face's laws, host behaviour), from one line. The
//! storm cycles keys 36–83, which covers both the GM-friendly layout and
//! the SPLINTER block, so it plays real hits, chokes and steals.
//! Baselines 2026-12-03 (Apple Silicon, release, ns a sample a channel):
//! DEFAULT ~94, DRY ~85, worst knobs ~85 — under 40% of the budget.

stave_test::plugin_checks!(stave_splinter_vst3::Splinter, {
    perf: vec![
        PerfCase { name: "DEFAULT", set: &[] },
        PerfCase { name: "DRY", set: &[("room", 0.0)] },
    ],
});
