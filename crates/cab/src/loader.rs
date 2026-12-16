//! The cab's loader thread, one per instance: it reads the file the face
//! chose, builds the user's response at the engine's rate and offers it
//! to the audio thread, drops what the audio thread retired, and keeps
//! the face's name and curve on what the `ir` selector names — every
//! file read and the user's allocations off the audio thread (the
//! factory cabinets are built in `prepare`).
//!
//! It wakes when asked (a file chosen, a session restored) and every
//! [`POLL`] otherwise, to notice the selector move. A file that fails to
//! load keeps the response that sounds and says why on the face.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use stave::Tap;

use super::library::{self, CabLibrary, Payload};

/// How often the loader looks at the selector when not woken.
pub const POLL: Duration = Duration::from_millis(40);

/// The running loader; dropping it stops and joins the thread.
pub struct Loader {
    library: Arc<CabLibrary>,
    handle: Option<JoinHandle<()>>,
}

impl Loader {
    /// Start the loader for `library`; `step` reads the `ir` selector
    /// (`None` once the parameters are gone), `changes` counts every
    /// change the face shows (a load, a failure), so it repaints.
    pub fn spawn(library: &Arc<CabLibrary>, changes: Tap, step: impl Fn() -> Option<u32> + Send + 'static) -> Self {
        let library = library.clone();
        let thread_library = library.clone();
        let handle = thread::Builder::new()
            .name("cab-loader".into())
            .spawn(move || run(&step, &thread_library, &changes))
            .ok();
        if let Some(h) = &handle {
            library.set_loader(Some(h.thread().clone()));
        }
        Self { library, handle }
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.library.stop.store(true, Ordering::Release);
        self.library.wake();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        self.library.set_loader(None);
    }
}

fn run(step: &dyn Fn() -> Option<u32>, library: &CabLibrary, changes: &Tap) {
    let mut count = 0u64;
    // The user response last offered: its serial and rate.
    let mut offered: Option<(u64, f32)> = None;
    while !library.stop.load(Ordering::Acquire) {
        drop(library.exchange.collect());
        if let Some(path) = library.take_chosen() {
            match library::read_user(path) {
                Ok(user) => library.set_user(Some(user)),
                Err(e) => library.set_error(e),
            }
            library.end_pending();
            count += 1;
        }
        let rate = library.rate();
        if rate > 0.0 {
            let Some(step) = step() else { break };
            if library.take_rebuild() {
                offered = None;
            }
            // The face: what the selector names.
            let want = library.wanted(step, rate);
            if library.built() != Some(want) {
                library.show(want);
                count += 1;
            }
            // The audio thread: the user's response, built at its rate.
            if let Some(user) = library.user() {
                let serial = library.user_state().1;
                if offered != Some((serial, rate)) {
                    let conv = CabLibrary::convolver(&user.impulse, rate);
                    drop(library.exchange.offer(Box::new(Payload { conv: Some(conv), rate, serial })));
                    offered = Some((serial, rate));
                    count += 1;
                }
            }
        }
        changes.set(count as f64);
        thread::park_timeout(POLL);
    }
}
