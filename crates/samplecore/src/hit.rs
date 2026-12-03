//! The one thing every drum voice takes.

/// One stroke, as the player made it.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Hit {
    /// The physical body struck (one snare, one kick, one stand). Chokes
    /// are per body, and a later mic mixer routes per body.
    pub piece: u16,
    /// What the stick did to it: an index into the [`SampleSet`].
    ///
    /// [`SampleSet`]: super::SampleSet
    pub articulation: u16,
    /// 0..=1: picks and crossfades the velocity layers.
    pub velocity: f32,
    /// 0 (the spot the samples were played on) ..=1 (as far off it as the
    /// voice shades): darker and slightly quieter further out.
    pub position: f32,
    /// The hit's own randomness: its round-robin choice and its
    /// micro-variation are pure functions of this and the voice state.
    pub seed: u32,
}
