//! The taps — what fracture reports out to its face: how far the
//! chopper has cut (the screen dims with it) and the vowel as played
//! (the knob's, leaned by the mod wheel or aftertouch).

use stave::prelude::*;

#[derive(Taps)]
pub struct FractureTaps {
    /// How far the chopper has cut: 0 open (and before any audio), 1 shut.
    pub chop: Tap,
    /// The vowel position the mouth is at, 0..1.
    pub vowel: Tap,
}

impl FractureTaps {
    pub(super) fn publish(&self, gate: f32, vowel: f32) {
        self.chop.set(f64::from(1.0 - gate));
        self.vowel.set(f64::from(vowel));
    }
}
