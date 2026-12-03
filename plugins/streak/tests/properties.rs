//! Streak's OWN properties — the promises only this plugin makes, each
//! measured through the whole plugin:
//! * A span plays a PERMUTATION of its own grains: the output nulls
//!   against a reference sorted and overlap-added independently here.
//! * The latency is a constant 250 ms in both modes, and everything is
//!   aligned to it: audio outside the mask passes BIT-EXACT at the
//!   latency (plus one window in SYNC — a beat repeat), and MIX 0 is the
//!   dry, bit for bit, at the latency.
//! * Joins don't click: high-frequency energy at grain joins stays
//!   under a bound — and rectangular splices (`Joins::Butt`) break it,
//!   so the bound can see a click.
//! * A render is the same at any block size (offline = realtime).
//! * FREEZE holds the window: every pass plays the same.
//! * ANGLE shears the stereo image; at 0 the channels are identical.

mod common;

use common::{drum_loop, harness, pad, plucks, render, render_with, Clock, Noise, DRUM_SWEEP, FS};
use stave_streak_vst3::{Joins, Streak};
use stave_test::PluginHarness;

/// FREE 500 ms at 48 kHz, 40 ms grains: 24 000-sample windows of 25
/// hops of 960 (24 sortable grains).
const W: usize = 24_000;
const HOP: usize = 960;
const SEGS: usize = 25;
/// The latency (both modes) at 48 kHz.
const D: usize = 12_000;

/// A 330 Hz tone whose level steps every hop, by `level(window, seg)`.
fn stepped(windows: usize, seg_len: usize, segs: usize, w: usize, level: impl Fn(usize, usize) -> f32) -> (Vec<f32>, Vec<f32>) {
    let n = windows * w;
    let x: Vec<f32> = (0..n)
        .map(|t| {
            let (k, o) = (t / w, t % w);
            let seg = (o / seg_len).min(segs - 1);
            level(k, seg) * (core::f32::consts::TAU * 330.0 * t as f32 / FS).sin()
        })
        .collect();
    (x.clone(), x)
}

/// The reference: window `src[0..w]` overlap-added with grain `perm[k]`
/// in slot `k` (Hann, 50 %), computed here in f64.
fn reference(src: &[f32], perm: &[usize], hop: usize, segs: usize, w: usize) -> Vec<f32> {
    let g = segs - 1;
    (0..w)
        .map(|o| {
            let (j, i) = (o / hop, o % hop);
            if j >= segs {
                return src[o];
            }
            let rise = 0.5 - 0.5 * (std::f64::consts::PI * (i as f64 + 0.5) / hop as f64).cos();
            // The window's first and last half-grains are their own.
            let a = if j < g { src[perm[j] * hop + i] } else { src[o] };
            let b = if j >= 1 { src[perm[j - 1] * hop + hop + i] } else { src[o] };
            let (a, b) = (f64::from(a), f64::from(b));
            (a * rise + b * (1.0 - rise)) as f32
        })
        .collect()
}

#[test]
fn a_span_plays_a_permutation_of_its_grains() {
    // Every hop at its own level, shuffled: the grains' loudness order
    // is unambiguous, and sorting it UP moves nearly every grain.
    let mut noise = Noise::new(77);
    // Levels a geometric ladder (×1.15 a rung), the rungs shuffled.
    let mut levels = Vec::new();
    for _ in 0..3 {
        let mut rungs: Vec<i32> = (0..SEGS as i32).collect();
        for j in (1..SEGS).rev() {
            let i = ((0.5 + 0.5 * noise.next()) * (j + 1) as f32) as usize;
            rungs.swap(i.min(j), j);
        }
        levels.extend(rungs.iter().map(|r| 0.03 * 1.15f32.powi(*r)));
    }
    let input = stepped(4, HOP, SEGS, W, |k, s| levels[(k % 3) * SEGS + s]);
    let set = [("free", 500.0), ("grain", 40.0), ("low", 0.0), ("high", 1.0), ("streak", 1.0)];
    let (l, r) = render(&set, &input, 256, None);

    // Window 1 (source W..2W) plays at 2W..3W on the playback's clock,
    // D late — after window 0, contiguous, so no jump fade touches it.
    let src = &input.0[W..2 * W];
    let rms = |k: usize| {
        let g = &src[k * HOP..(k + 2) * HOP];
        (g.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / g.len() as f64).sqrt()
    };
    let mut perm: Vec<usize> = (0..SEGS - 1).collect();
    perm.sort_by(|a, b| rms(*a).total_cmp(&rms(*b)));
    let keys: Vec<f64> = perm.iter().map(|k| rms(*k)).collect();
    assert!(keys.windows(2).all(|w| w[1] / w[0] > 1.002), "the material's levels must be distinct: {keys:?}");
    let moved = perm.iter().enumerate().filter(|(i, p)| *i != **p).count();
    assert!(moved > 18, "the sort moves the grains ({moved} of 24)");

    let want = reference(src, &perm, HOP, SEGS, W);
    let got = &l[2 * W + D..3 * W + D];
    let worst = got.iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(worst < 2e-6, "the output nulls against the reference sort: worst {worst:e}");
    assert_eq!(&r[2 * W + D..3 * W + D], got, "ANGLE 0: both channels play the same order");
}

/// Quiet (−40 dB, outside the mask) at the window's ends, loud and
/// stepped (inside) in the middle segments `loud`.
fn islands(windows: usize, seg: usize, segs: usize, w: usize, loud: std::ops::Range<usize>) -> (Vec<f32>, Vec<f32>) {
    let mut noise = Noise::new(5);
    let levels: Vec<f32> = (0..windows * segs).map(|_| 0.3 + 0.6 * (0.5 + 0.5 * noise.next())).collect();
    stepped(windows, seg, segs, w, |k, s| if loud.contains(&s) { levels[k * segs + s] } else { 0.01 })
}

#[test]
fn masked_out_audio_is_bit_exact_in_sync() {
    // Segments 8..17 loud: grains 0..6 and 17..23 are quiet, so slots
    // 0..7 and 18..25 play their own audio.
    let input = islands(5, HOP, SEGS, W, 8..17);
    let set = [("free", 500.0), ("grain", 40.0), ("low", 0.6), ("high", 1.0), ("sort", 0.0), ("direction", 1.0)];
    let mut h = harness(&set, 512);
    assert_eq!(h.latency() as usize, D, "SYNC reports the same 250 ms");
    let (l, r) = render_with(&mut h, &input, 512, None);
    for k in 1..3 {
        // Window k plays from (k + 1)·W, plus the latency.
        for o in (0..7 * HOP).chain(18 * HOP..W) {
            let (t, u) = ((k + 1) * W + o + D, k * W + o);
            assert_eq!(l[t].to_bits(), input.0[u].to_bits(), "window {k}, sample {o}");
            assert_eq!(r[t].to_bits(), input.1[u].to_bits(), "window {k}, sample {o}");
        }
        let middle = (k + 1) * W + 9 * HOP + D..(k + 1) * W + 16 * HOP + D;
        let changed = middle.clone().filter(|&t| l[t] != input.0[t - W - D]).count();
        assert!(changed > middle.len() / 2, "the span in between is sorted ({changed} samples moved)");
    }
}

#[test]
fn masked_out_audio_is_bit_exact_in_live_at_the_reported_latency() {
    // LIVE 240 ms: 11 520-sample windows of 12 hops; loud hops 4..8.
    let (w, segs) = (11_520, 12);
    let input = islands(8, HOP, segs, w, 4..8);
    let set = [("mode", 1.0), ("live", 240.0), ("grain", 40.0), ("low", 0.6), ("high", 1.0), ("direction", 1.0)];
    let mut h = harness(&set, 333);
    assert_eq!(h.latency() as usize, D, "LIVE reports its 250 ms");
    let (l, _) = render_with(&mut h, &input, 333, None);
    for k in 1..6 {
        for o in (0..3 * HOP).chain(9 * HOP..w) {
            let u = k * w + o;
            assert_eq!(l[u + D].to_bits(), input.0[u].to_bits(), "window {k}, sample {o}");
        }
    }
    let changed = (5 * HOP..7 * HOP).filter(|o| l[2 * w + o + D] != input.0[2 * w + o]).count();
    assert!(changed > HOP, "the span is sorted ({changed} samples moved)");
}

#[test]
fn the_latency_is_the_same_in_both_modes() {
    let mut h = harness(&[], 256);
    assert_eq!(h.latency() as usize, D);
    h.set("mode", 1.0);
    assert_eq!(h.latency() as usize, D, "switching MODE leaves nothing stale");
}

#[test]
fn mix_zero_is_the_dry() {
    let input = drum_loop(2.0);
    let mut sorting = DRUM_SWEEP.to_vec();
    sorting.push(("mix", 0.0));
    let (l, r) = render(&sorting, &input, 256, Some(Clock { bpm: 120.0 }));
    assert!(l[..D].iter().all(|x| *x == 0.0), "SYNC: silence while the latency fills");
    for t in D..l.len() {
        assert_eq!(l[t].to_bits(), input.0[t - D].to_bits(), "SYNC, sample {t}");
        assert_eq!(r[t].to_bits(), input.1[t - D].to_bits(), "SYNC, sample {t}");
    }
    sorting.extend([("mode", 1.0), ("live", 200.0)]);
    let (l, _) = render(&sorting, &input, 256, None);
    assert!(l[..D].iter().all(|x| *x == 0.0), "LIVE: silence while the latency fills");
    for t in D..l.len() {
        assert_eq!(l[t].to_bits(), input.0[t - D].to_bits(), "LIVE, sample {t}");
    }
}

/// The worst high-frequency spike (second difference) within ±24
/// samples of a hop boundary, in dB re the output's RMS, over windows
/// 1..4 (played from 2W).
fn join_spike_db(joins: Joins) -> f64 {
    // Two low partials (their second difference is ≥ 60 dB down), the
    // level stepping per hop so the keys differ; grains shuffled.
    let mut noise = Noise::new(9);
    let n = 5 * W;
    let levels: Vec<f32> = (0..=n / HOP + 1).map(|_| 0.2 + 0.7 * (0.5 + 0.5 * noise.next())).collect();
    // The level glides from hop to hop (a raised cosine), so the source
    // itself has no edge for the measure to find.
    let x: Vec<f32> = (0..n)
        .map(|t| {
            let ph = core::f32::consts::TAU * t as f32 / FS;
            let (k, f) = (t / HOP, (t % HOP) as f32 / HOP as f32);
            let s = 0.5 - 0.5 * (core::f32::consts::PI * f).cos();
            let lv = levels[k] + (levels[k + 1] - levels[k]) * s;
            lv * (0.6 * (110.0 * ph).sin() + 0.4 * (165.0 * ph).sin())
        })
        .collect();
    let set = [("free", 500.0), ("grain", 40.0), ("low", 0.0), ("high", 1.0), ("direction", 3.0)];
    let mut h: PluginHarness<Streak> = harness(&set, 256);
    h.plugin_mut().set_joins(joins);
    let (l, _) = render_with(&mut h, &(x.clone(), x), 256, None);
    let out = &l[2 * W + D..5 * W];
    let rms = (out.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / out.len() as f64).sqrt();
    let mut worst = 0.0f64;
    for b in (0..out.len()).step_by(HOP).skip(1) {
        for t in b.saturating_sub(24).max(2)..(b + 24).min(out.len()) {
            let d2 = f64::from(out[t] - 2.0 * out[t - 1] + out[t - 2]).abs();
            worst = worst.max(d2);
        }
    }
    let db = 20.0 * (worst / rms).log10();
    eprintln!("{joins:?} joins: worst spike {db:.1} dB re the output");
    db
}

/// The click bound: a join's high-frequency spike stays 45 dB under the
/// signal. (Hann joins measure −56.7 dB; rectangular ones +13.4 dB.)
const CLICK_BOUND_DB: f64 = -45.0;

#[test]
fn joins_do_not_click() {
    let hann = join_spike_db(Joins::Hann);
    assert!(hann < CLICK_BOUND_DB, "Hann joins: {hann:.1} dB");
}

#[test]
fn rectangular_joins_fail_the_click_bound() {
    let butt = join_spike_db(Joins::Butt);
    assert!(butt > CLICK_BOUND_DB, "the bound catches a click: rectangular joins measure {butt:.1} dB");
}

#[test]
fn a_render_is_the_same_at_any_block_size() {
    let input = drum_loop(4.0);
    for (set, clock) in [(DRUM_SWEEP.to_vec(), Some(Clock { bpm: 120.0 })), (
        vec![("mode", 1.0), ("live", 180.0), ("grain", 20.0), ("glue", 1.0), ("sort", 2.0), ("direction", 3.0)],
        None,
    )] {
        let a = render(&set, &input, 64, clock);
        let b = render(&set, &input, 1031, clock);
        let c = render(&set, &input, 4096, clock);
        assert!(a.0 == b.0 && a.1 == b.1, "64 vs 1031 frames: {set:?}");
        assert!(a.0 == c.0 && a.1 == c.1, "64 vs 4096 frames: {set:?}");
        let moved = a.0.iter().zip(&input.0).filter(|(y, x)| y != x).count();
        assert!(moved > input.0.len() / 4, "the render sorts something ({moved} samples moved)");
    }
}

#[test]
fn freeze_holds_the_window() {
    let input = plucks(4.0);
    // FREE 250 ms, frozen from the start: the window that finishes
    // playing first loops, each pass the same (UP is deterministic).
    let set = [("free", 250.0), ("grain", 20.0), ("low", 0.0), ("high", 1.0), ("freeze", 1.0)];
    let (l, _) = render(&set, &input, 256, None);
    let w = 12_000;
    // Passes start at 3W, 4W, ... (plus the latency); past each pass's
    // 5 ms fade they match.
    let (fade, at) = (240, |p: usize| p * w + D);
    for p in 4..8 {
        let (a, b) = (&l[at(3) + fade..at(4)], &l[at(p) + fade..at(p + 1)]);
        assert_eq!(a, b, "pass {p} plays the held window");
    }
    let energy: f32 = l[at(4)..at(5)].iter().map(|x| x * x).sum();
    assert!(energy > 1.0, "the held window is not silence");
}

#[test]
fn angle_shears_the_stereo_image() {
    let input = pad(3.0);
    let mono = (input.0.clone(), input.0.clone());
    let flat = render(&[("window", 2.0), ("low", 0.0), ("high", 1.0)], &mono, 256, Some(Clock { bpm: 120.0 }));
    assert_eq!(flat.0, flat.1, "ANGLE 0: identical inputs give identical channels");
    let shear = render(&[("window", 2.0), ("low", 0.0), ("high", 1.0), ("angle", 1.0), ("streak", 0.3)], &mono, 256, Some(Clock { bpm: 120.0 }));
    let differ = shear.0.iter().zip(&shear.1).filter(|(a, b)| a != b).count();
    assert!(differ > shear.0.len() / 3, "ANGLE 1: the right channel's streaks start later ({differ} samples differ)");
}
