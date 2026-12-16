//! Handing a loaded model or response to the audio thread, and the old
//! one back, without a lock or an allocation on the audio thread, and
//! crossfading between them.
//!
//! [`Exchange`] (the workspace's `exchange` crate) is two one-slot
//! mailboxes of boxed payloads: the loader offers, the audio thread takes
//! and retires, the loader drops what was retired.
//!
//! [`Fader`] is the audio thread's side: the sounding payload, the
//! incoming one during a crossfade (both run, raised-cosine gains), and
//! a displaced one waiting for the `retired` mailbox to be free.

pub use exchange::Exchange;

/// `at` one `step` toward `target`, landing on it exactly.
#[inline]
pub fn glide(at: f32, target: f32, step: f32) -> f32 {
    if at < target {
        (at + step).min(target)
    } else {
        (at - step).max(target)
    }
}

/// The audio thread's side of an [`Exchange`]: the payload that sounds,
/// a crossfade to the next, and the retirement of the last.
pub struct Fader<T> {
    current: Option<Box<T>>,
    incoming: Option<Box<T>>,
    displaced: Option<Box<T>>,
    /// Crossfade position and length, samples.
    at: usize,
    len: usize,
}

impl<T> Default for Fader<T> {
    fn default() -> Self {
        Self { current: None, incoming: None, displaced: None, at: 0, len: 1 }
    }
}

impl<T> Fader<T> {
    /// Crossfades last `len` samples.
    pub fn set_fade(&mut self, len: usize) {
        self.len = len.max(1);
    }

    /// Once a block: retire what the last fade displaced, and start a
    /// fade to the exchange's offer when idle (`accept` may refuse it: it
    /// is retired unheard). Returns true when a new payload arrived.
    pub fn poll(&mut self, exchange: &Exchange<T>, accept: impl FnOnce(&T) -> bool) -> bool {
        if let Some(old) = self.displaced.take() {
            if let Err(old) = exchange.retire(old) {
                self.displaced = Some(old);
                return false;
            }
        }
        if self.incoming.is_some() {
            return false;
        }
        let Some(next) = exchange.take() else { return false };
        if !accept(&next) {
            self.displaced = Some(next);
            return false;
        }
        self.incoming = Some(next);
        self.at = 0;
        true
    }

    pub fn current(&self) -> Option<&T> {
        self.current.as_deref()
    }

    /// The sounding payload and the incoming one, mutably.
    pub fn both_mut(&mut self) -> (Option<&mut T>, Option<&mut T>) {
        (self.current.as_deref_mut(), self.incoming.as_deref_mut())
    }

    /// Advance the fade one sample: the incoming payload's gain for it
    /// (a raised cosine), finishing the swap at the end.
    #[inline]
    pub fn step(&mut self) -> f32 {
        if self.incoming.is_none() {
            return 0.0;
        }
        self.at += 1;
        if self.at >= self.len {
            let old = core::mem::replace(&mut self.current, self.incoming.take());
            // Never dropped here: retired at the next poll.
            if let Some(old) = old {
                self.displaced = Some(old);
            }
            return 1.0;
        }
        let t = self.at as f32 / self.len as f32;
        0.5 - 0.5 * (core::f32::consts::PI * t).cos()
    }

    /// Every payload held, for off-audio-thread maintenance (prepare at a
    /// new rate).
    pub fn each_mut(&mut self, mut f: impl FnMut(&mut T)) {
        for p in [&mut self.current, &mut self.incoming, &mut self.displaced].into_iter().flatten() {
            f(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_payload_crosses_and_comes_back() {
        let ex = Exchange::<u32>::default();
        assert!(ex.offer(Box::new(1)).is_none());
        // A newer offer replaces an untaken one; the loader drops the old.
        assert_eq!(ex.offer(Box::new(2)).as_deref(), Some(&1));
        let mut fader = Fader::default();
        fader.set_fade(4);
        assert!(fader.poll(&ex, |_| true));
        let gains: Vec<f32> = (0..4).map(|_| fader.step()).collect();
        assert_eq!(gains[3], 1.0);
        assert!(gains.windows(2).all(|w| w[1] > w[0]));
        assert_eq!(fader.current(), Some(&2));
        // The next payload displaces 2, which is retired at the next poll.
        ex.offer(Box::new(3));
        assert!(fader.poll(&ex, |_| true));
        for _ in 0..4 {
            fader.step();
        }
        assert!(!fader.poll(&ex, |_| true));
        assert_eq!(ex.collect().as_deref(), Some(&2));
        assert_eq!(fader.current(), Some(&3));
    }

    #[test]
    fn a_refused_offer_is_retired_unheard() {
        let ex = Exchange::<u32>::default();
        ex.offer(Box::new(9));
        let mut fader = Fader::<u32>::default();
        assert!(!fader.poll(&ex, |_| false));
        assert!(fader.current().is_none());
        fader.poll(&ex, |_| true);
        assert_eq!(ex.collect().as_deref(), Some(&9));
    }
}
