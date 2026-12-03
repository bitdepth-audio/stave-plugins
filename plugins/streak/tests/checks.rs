//! Every check Streak owes (validation, no allocation while every
//! param sweeps — windows re-cut, spans re-sorted, FREEZE copying a
//! window and looping it — perf, the face's laws, host behaviour),
//! from one line.
//!
//! The perf cases: the default beat repeat; the costliest sort (2 ms
//! grains through an 8 s window: 7 999 grains sorted at every window);
//! LIVE with the shortest grains and glue resampling; FREEZE re-sorting
//! at random every pass.
//!
//! Baselines (release, Apple M-series build host, ns a sample a channel
//! at 48 kHz): DEFAULT 47.8 · 2 ms grains, 8 s window 60.8 · LIVE glue
//! 63.9 · FREEZE random 47.2 · searched worst 64.8.

stave_test::plugin_checks!(stave_streak_vst3::Streak, {
    perf: vec![
        PerfCase { name: "DEFAULT", set: &[] },
        PerfCase { name: "2 ms grains, 8 s window", set: &[("grain", 2.0), ("free", 8_000.0), ("low", 0.0), ("high", 1.0)] },
        PerfCase { name: "LIVE glue", set: &[("mode", 1.0), ("live", 250.0), ("grain", 2.0), ("glue", 1.0), ("sort", 2.0), ("low", 0.0), ("high", 1.0)] },
        PerfCase { name: "FREEZE random", set: &[("freeze", 1.0), ("direction", 3.0), ("free", 200.0), ("low", 0.0), ("high", 1.0)] },
    ],
    off_face: &["output"],
});
