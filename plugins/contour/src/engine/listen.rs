//! `Listen` — a band's SOLO: the input through a band-pass at the band's
//! frequency (its Q, at least 0.3), on the band's part of the image, in
//! place of the EQ's output. It fades in and out, and fades through
//! silence when the soloed band changes.

use super::band::{Coefs, Place, Svf, FADE_S};
use crate::response::{bandpass, Shape};

pub(super) struct Listen {
    /// The band being heard now, and the one asked for.
    band: Option<usize>,
    want: Option<usize>,
    place: Place,
    coefs: Coefs,
    svf: [Svf; 2],
    amount: f32,
    fade: f32,
    sr: f64,
}

impl Listen {
    pub(super) fn new() -> Listen {
        Listen { band: None, want: None, place: Place::Stereo, coefs: Coefs::default(), svf: [Svf::default(); 2], amount: 0.0, fade: 0.0, sr: 48_000.0 }
    }

    pub(super) fn prepare(&mut self, sr: f32) {
        self.sr = f64::from(sr);
        self.fade = 1.0 / (FADE_S * sr);
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        self.band = None;
        self.amount = 0.0;
        self.svf = [Svf::default(); 2];
    }

    /// The soloed band, if any.
    pub(super) fn set(&mut self, want: Option<usize>) {
        self.want = want;
    }

    /// Soloing (or fading out of it).
    pub(super) fn active(&self) -> bool {
        self.want.is_some() || self.amount > 0.0
    }

    /// Once a control tick: follow the heard band's live shape.
    pub(super) fn control(&mut self, shape: impl Fn(usize) -> (Shape, Place)) {
        if self.amount == 0.0 && self.band != self.want {
            self.band = self.want;
            self.svf = [Svf::default(); 2];
        }
        if let Some(b) = self.band {
            let (s, place) = shape(b);
            self.place = place;
            self.coefs = Coefs::of(&bandpass(s.freq, s.q.max(0.3), self.sr));
        }
    }

    /// One frame: `input` is the plugin's input, `eq` the EQ's output.
    #[inline]
    pub(super) fn tick(&mut self, input: (f32, f32), eq: (f32, f32)) -> (f32, f32) {
        let on = self.want.is_some() && self.band == self.want;
        self.amount = if on { (self.amount + self.fade).min(1.0) } else { (self.amount - self.fade).max(0.0) };
        if self.amount == 0.0 || self.band.is_none() {
            return eq;
        }
        let (l, r) = input;
        let c = &self.coefs;
        let heard = match self.place {
            Place::Stereo => (self.svf[0].tick(c, l), self.svf[1].tick(c, r)),
            Place::Left => (self.svf[0].tick(c, l), 0.0),
            Place::Right => (0.0, self.svf[1].tick(c, r)),
            Place::Mid => {
                let m = self.svf[0].tick(c, 0.5 * (l + r));
                (m, m)
            }
            Place::Side => {
                let s = self.svf[0].tick(c, 0.5 * (l - r));
                (s, -s)
            }
        };
        let a = self.amount;
        (eq.0 + a * (heard.0 - eq.0), eq.1 + a * (heard.1 - eq.1))
    }
}
