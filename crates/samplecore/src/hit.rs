//! What starts voices: a drum [`Hit`] (the hit model of
//! docs/drums/design.md, unchanged) or a melodic [`Note`], each beside
//! the [`NoteTag`] that later note-offs and expression find it by.

/// One stroke, as the player made it.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Hit {
    /// The physical body struck (one snare, one kick, one stand). Chokes
    /// are per body, and a later mic mixer routes per body.
    pub piece: u16,
    /// What the stick did to it: an index into the instrument's
    /// articulations.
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

/// One melodic note-on.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Note {
    pub key: u8,
    /// 0..=1.
    pub velocity: f32,
    /// Picks round robins and micro-variation, as a hit's seed does.
    pub seed: u32,
}

/// The host's name for a note (CLAP's: −1 matches anything), carried by
/// every voice the note starts.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct NoteTag {
    pub id: i32,
    pub channel: i16,
    pub key: i16,
}

impl NoteTag {
    /// No note: a hit nothing will release.
    pub const NONE: Self = Self { id: -1, channel: -1, key: -1 };

    /// Whether a note-off or choke naming `query` reaches this tag:
    /// a note id names exactly one note; without one, the key (and the
    /// channel, when given) do.
    pub fn matches(&self, query: &NoteTag) -> bool {
        if query.id >= 0 {
            return self.id == query.id;
        }
        (query.key < 0 || query.key == self.key) && (query.channel < 0 || query.channel == self.channel)
    }
}
