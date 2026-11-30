//! The loader thread, one per instance: it reads and builds what the
//! face or a session chose, off the audio thread, and offers it to the
//! engine through the exchanges; it also drops what the engine retired.
//!
//! It wakes when asked (a session restore, a new rate) and every
//! [`POLL`] otherwise, to notice a file chooser that moved: the face
//! moves the chooser parameter, the loader turns its step into a path
//! (catalog.rs) and loads it. A failed load keeps the old model or
//! response playing and says why on the face.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use stave::Tap;

use super::catalog::{self, Kind};
use super::{ir_file, model_file, Request, Shared};
use crate::engine::{IrPayload, ModelPayload};
use crate::params::ReplicaParameters;

/// How often the loader looks at the file choosers when not woken.
pub const POLL: Duration = Duration::from_millis(40);

/// The running loader; dropping it stops and joins the thread.
pub struct Loader {
    shared: Arc<Shared>,
    handle: Option<JoinHandle<()>>,
}

impl Loader {
    /// Start the loader for `params`; `status` counts every status
    /// change, so the face repaints.
    pub fn spawn(params: &Arc<ReplicaParameters>, status: Tap) -> Self {
        let shared = params.shared.clone();
        let weak = Arc::downgrade(params);
        let seen = (params.model_file.value().0, params.ir_file.value().0);
        shared.seen[0].store(seen.0, Ordering::Release);
        shared.seen[1].store(seen.1, Ordering::Release);
        let thread_shared = shared.clone();
        let handle = thread::Builder::new()
            .name("replica-loader".into())
            .spawn(move || run(weak, thread_shared, status, seen))
            .ok();
        if let Some(h) = &handle {
            shared.set_loader(Some(h.thread().clone()));
        }
        Self { shared, handle }
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.shared.wake();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        self.shared.set_loader(None);
    }
}

/// What chooser step `slot` asks for: nothing at 0, its file, or no
/// request at all for a step past the listing.
fn slot_request(kind: Kind, slot: u32) -> Option<Request> {
    if slot == 0 {
        return Some(Request::Nothing);
    }
    catalog::path_of(kind, slot).map(Request::Path)
}

fn run(weak: Weak<ReplicaParameters>, shared: Arc<Shared>, status_tap: Tap, mut seen: (u32, u32)) {
    let mut serial = 0u64;
    let mut changes = 0u64;
    while !shared.stop.load(Ordering::Acquire) {
        drop(shared.models.collect());
        drop(shared.irs.collect());
        let rate = shared.rate();
        if rate > 0.0 {
            let Some(params) = weak.upgrade() else { break };
            // The choosers are read under the request lock too: a request
            // moves them under it (engine `load`), so they are seen
            // either before it or with it, never as a choice of their own.
            let (mut model, mut ir, slots) = {
                let mut r = shared.requests();
                let taken = (r.model.take(), r.ir.take());
                let slots = (params.model_file.value().0, params.ir_file.value().0);
                // A request carries its own choice: the chooser as it
                // stands now is part of it, not a new choice.
                if taken.0.is_some() {
                    seen.0 = slots.0;
                }
                if taken.1.is_some() {
                    seen.1 = slots.1;
                }
                (taken.0, taken.1, slots)
            };
            drop(params);
            if model.is_none() && slots.0 != seen.0 {
                seen.0 = slots.0;
                model = slot_request(Kind::Model, slots.0);
            }
            if ir.is_none() && slots.1 != seen.1 {
                seen.1 = slots.1;
                ir = slot_request(Kind::Ir, slots.1);
            }
            shared.seen[0].store(seen.0, Ordering::Release);
            shared.seen[1].store(seen.1, Ordering::Release);
            if shared.rebuild.swap(false, Ordering::AcqRel) {
                let s = shared.status();
                model = model.or(s.model_path.map(Request::Path));
                ir = ir.or(s.ir_path.map(Request::Path));
            }
            if let Some(req) = model {
                serial += 1;
                load_model(&shared, req, rate, serial);
                changes += 1;
            }
            if let Some(req) = ir {
                serial += 1;
                load_ir(&shared, req, rate, serial);
                changes += 1;
            }
            status_tap.set(changes as f64);
        }
        thread::park_timeout(POLL);
    }
}

fn load_model(shared: &Shared, req: Request, rate: f32, serial: u64) {
    let (payload, info, error, path) = match req {
        Request::Nothing => (Some(ModelPayload::none(rate, serial)), None, None, None),
        Request::Path(p) => match model_file::read(&p) {
            Ok(f) => (Some(ModelPayload::new(f.network, rate, serial)), Some(f.info), None, Some(p)),
            Err(e) => (None, None, Some(e), Some(p)),
        },
    };
    if let Some(payload) = payload {
        drop(shared.models.offer(Box::new(payload)));
    }
    let mut s = shared.status_mut();
    if error.is_none() {
        s.model = info;
    }
    s.model_error = error;
    s.model_path = path;
}

fn load_ir(shared: &Shared, req: Request, rate: f32, serial: u64) {
    let (payload, info, error, path): (_, _, _, Option<PathBuf>) = match req {
        Request::Nothing => (Some(IrPayload::none(rate, serial)), None, None, None),
        Request::Path(p) => match ir_file::read(&p) {
            Ok(f) => (Some(IrPayload::new(&f.response, rate, serial)), Some(f.info), None, Some(p)),
            Err(e) => (None, None, Some(e), Some(p)),
        },
    };
    if let Some(payload) = payload {
        drop(shared.irs.offer(Box::new(payload)));
    }
    let mut s = shared.status_mut();
    if error.is_none() {
        s.ir = info;
    }
    s.ir_error = error;
    s.ir_path = path;
}
