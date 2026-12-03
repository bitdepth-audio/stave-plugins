//! The taps — what the face draws: the playhead through the window, the
//! window's length and grain count, how much of it the mask took, and
//! whether it is frozen. The window's grains themselves go out as the
//! telemetry curve (`publish_grains`), the "pixel sort" picture.

use stave::prelude::*;

use super::arrange::Arrangement;

/// Bars the picture holds per row (the curve holds 1 + 2·BARS values).
pub const BARS: usize = 127;
/// Added to a bar's key when its grain lies in a span.
pub const IN_SPAN: f32 = 2.0;

#[derive(Taps)]
pub struct StreakTaps {
    /// Where playback is in its window, 0..1.
    pub playhead: Tap,
    /// The playing window's length (ms).
    pub window_ms: Tap,
    /// Its sortable grains.
    pub grains: Tap,
    /// The fraction of them inside spans (left channel).
    pub masked: Tap,
    /// 1 while FREEZE holds a window.
    pub frozen: Tap,
}

impl StreakTaps {
    pub(super) fn publish(&self, playhead: f64, window_ms: f64, grains: usize, masked: usize, frozen: bool) {
        self.playhead.set(playhead.clamp(0.0, 1.0));
        self.window_ms.set(window_ms);
        self.grains.set(grains as f64);
        self.masked.set(if grains > 0 { masked as f64 / grains as f64 } else { 0.0 });
        self.frozen.set(if frozen { 1.0 } else { 0.0 });
    }
}

/// The picture, as the curve: `[n, before₀..before_{n−1},
/// after₀..after_{n−1}]` — the sort key of each grain in source order,
/// then in the order it plays (left channel), `IN_SPAN` added where the
/// slot lies in a span. Windows of more than `BARS` grains are sampled.
pub(super) fn publish_grains(telemetry: &Telemetry, a: &Arrangement, sort: usize) {
    let grains = a.grains;
    let n = grains.min(BARS);
    let mut ys = [0.0f32; 1 + 2 * BARS];
    ys[0] = n as f32;
    for b in 0..n {
        let g = b * grains / n;
        let mark = if a.inside[g] { IN_SPAN } else { 0.0 };
        ys[1 + b] = a.keys[g].key(sort) + mark;
        ys[1 + n + b] = a.keys[a.perm[0][g] as usize].key(sort) + mark;
    }
    telemetry.publish_curve(&ys[..1 + 2 * n]);
}
