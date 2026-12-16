//! A factory cabinet: its selector name and its embedded file (each head
//! ships three, voiced for it; `tools/cab_irs.py` generates them).

use super::impulse::{self, Impulse};

/// The cabinets a head ships: always three, ahead of USER on its selector.
pub const FACTORY: usize = 3;

/// One factory cabinet.
pub struct Cabinet {
    pub name: &'static str,
    wav: &'static [u8],
}

impl Cabinet {
    /// `name` over the WAV `wav` (an `include_bytes!`).
    pub const fn new(name: &'static str, wav: &'static [u8]) -> Self {
        Cabinet { name, wav }
    }

    /// The decoded response.
    ///
    /// # Panics
    /// If the embedded file does not decode (a build that ships a broken
    /// IR fails its tests, not a session).
    pub fn impulse(&self) -> Impulse {
        impulse::decode(self.wav, self.name).expect("a factory IR decodes")
    }
}
