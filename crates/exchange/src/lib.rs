//! Handing a payload built on a loader thread (a model, a convolver) to
//! the audio thread, and the one it displaces back, without a lock or an
//! allocation on the audio thread.
//!
//! [`Exchange`] is two one-slot mailboxes of boxed payloads: `incoming`
//! (loader → audio) and `retired` (audio → loader). The loader builds a
//! payload whole (allocating), [`offer`](Exchange::offer)s it, and drops
//! whatever the audio thread retired. The audio thread only swaps
//! pointers.

use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};

/// Two one-slot mailboxes of `Box<T>`.
pub struct Exchange<T> {
    incoming: AtomicPtr<T>,
    retired: AtomicPtr<T>,
}

// SAFETY-relevant contract: a pointer in either slot came from
// `Box::into_raw` and is owned by the slot until one side swaps it out;
// exactly one side ever holds it after the swap.
impl<T> Default for Exchange<T> {
    fn default() -> Self {
        Self { incoming: AtomicPtr::new(ptr::null_mut()), retired: AtomicPtr::new(ptr::null_mut()) }
    }
}

impl<T> Exchange<T> {
    /// Loader: offer `next`, replacing (and returning, to drop here) an
    /// offer the audio thread has not taken yet.
    pub fn offer(&self, next: Box<T>) -> Option<Box<T>> {
        let old = self.incoming.swap(Box::into_raw(next), Ordering::AcqRel);
        // SAFETY: a non-null slot pointer came from `Box::into_raw` and the
        // swap made this side its only owner.
        (!old.is_null()).then(|| unsafe { Box::from_raw(old) })
    }

    /// Audio thread: take the offer, if any. No allocation.
    pub fn take(&self) -> Option<Box<T>> {
        let p = self.incoming.swap(ptr::null_mut(), Ordering::AcqRel);
        // SAFETY: as in `offer`: the swap transferred sole ownership.
        (!p.is_null()).then(|| unsafe { Box::from_raw(p) })
    }

    /// Audio thread: hand `old` back for the loader to drop; `Err(old)`
    /// while the mailbox still holds the previous one (try next block).
    pub fn retire(&self, old: Box<T>) -> Result<(), Box<T>> {
        let p = Box::into_raw(old);
        match self.retired.compare_exchange(ptr::null_mut(), p, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => Ok(()),
            // SAFETY: `p` was never published (the exchange failed), so this
            // side still owns it.
            Err(_) => Err(unsafe { Box::from_raw(p) }),
        }
    }

    /// Loader: take what the audio thread retired (to drop off the audio
    /// thread).
    pub fn collect(&self) -> Option<Box<T>> {
        let p = self.retired.swap(ptr::null_mut(), Ordering::AcqRel);
        // SAFETY: as in `offer`.
        (!p.is_null()).then(|| unsafe { Box::from_raw(p) })
    }
}

impl<T> Drop for Exchange<T> {
    fn drop(&mut self) {
        drop(self.take());
        drop(self.collect());
    }
}

// SAFETY: the slots move `Box<T>` between threads; that is sound when `T`
// may be sent, and the atomics make the hand-over itself race-free.
unsafe impl<T: Send> Send for Exchange<T> {}
// SAFETY: every method takes `&self` and touches only the atomics.
unsafe impl<T: Send> Sync for Exchange<T> {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_offer_crosses_once_and_a_newer_one_replaces_it() {
        let ex = Exchange::<u32>::default();
        assert!(ex.offer(Box::new(1)).is_none());
        assert_eq!(ex.offer(Box::new(2)).as_deref(), Some(&1), "the loader drops the untaken offer");
        assert_eq!(ex.take().as_deref(), Some(&2));
        assert!(ex.take().is_none(), "taken once");
    }

    #[test]
    fn the_retired_mailbox_holds_one_until_collected() {
        let ex = Exchange::<u32>::default();
        assert!(ex.retire(Box::new(7)).is_ok());
        assert_eq!(ex.retire(Box::new(8)).map_err(|b| *b), Err(8), "full: the audio thread keeps it");
        assert_eq!(ex.collect().as_deref(), Some(&7));
        assert!(ex.retire(Box::new(8)).is_ok());
        assert_eq!(ex.collect().as_deref(), Some(&8));
    }

    #[test]
    fn payloads_left_in_flight_are_dropped_with_the_exchange() {
        use std::sync::Arc;
        let alive = Arc::new(());
        {
            let ex = Exchange::default();
            ex.offer(Box::new(alive.clone()));
            assert!(ex.retire(Box::new(alive.clone())).is_ok());
            assert_eq!(Arc::strong_count(&alive), 3);
        }
        assert_eq!(Arc::strong_count(&alive), 1);
    }
}
