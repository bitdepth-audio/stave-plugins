//! The taps — where the cycle is, how far back the playhead sits, and
//! how fast it is moving through the recording. The face draws the
//! running cursor from them.

use stave::prelude::*;

#[derive(Taps)]
pub struct WorldlineTaps {
    /// Where the cycle is, 0..1.
    pub cycle_phase: Tap,
    /// How far behind NOW the playhead is, 0..1 of a cycle.
    pub playhead_depth: Tap,
    /// The playhead's speed through the recording (1 = as recorded).
    pub playhead_speed: Tap,
}

impl WorldlineTaps {
    pub(super) fn publish(&self, phase: f64, depth: f64, speed: f32) {
        self.cycle_phase.set(phase);
        self.playhead_depth.set(depth);
        self.playhead_speed.set(f64::from(speed));
    }
}
