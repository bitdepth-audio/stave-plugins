//! The LIBRARY half: what is chosen and loaded, and the thread that
//! loads it.
//!
//! * `catalog.rs`    — the captures folder, listed for the dropdowns
//! * `model_file.rs` — a `.replica.json` / `.nam` file → network + info
//! * `ir_file.rs`    — a WAV file → impulse response + info
//! * `wav.rs`, `json.rs` — the readers they use
//! * `loader.rs`     — the per-instance loader thread
//!
//! [`Shared`] is what the engine, the loader thread and the face share
//! (it rides in the parameter struct, so the face can read it): the
//! exchanges that carry built payloads to the audio thread, and the
//! status the face shows. The audio thread touches only the exchanges
//! and atomics; the status mutex is the loader's, the face's and the
//! host's state calls'.

pub mod catalog;
pub mod ir_file;
pub mod json;
pub mod loader;
pub mod model_file;
pub mod wav;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::Thread;

use crate::engine::{IrPayload, ModelPayload};
use crate::engine::swap::Exchange;
pub use ir_file::IrInfo;
pub use model_file::ModelInfo;

/// What is chosen, loaded or wrong, for the face and for saving.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// The chosen files (what a session saves), loaded or not.
    pub model_path: Option<PathBuf>,
    pub ir_path: Option<PathBuf>,
    pub model: Option<ModelInfo>,
    pub ir: Option<IrInfo>,
    pub model_error: Option<String>,
    pub ir_error: Option<String>,
}

/// A load the loader should make: a file, or nothing (unload).
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Path(PathBuf),
    Nothing,
}

#[derive(Default)]
pub struct Requests {
    pub model: Option<Request>,
    pub ir: Option<Request>,
}

#[derive(Default)]
pub struct Shared {
    pub models: Exchange<ModelPayload>,
    pub irs: Exchange<IrPayload>,
    /// The rate the engine is prepared at (f32 bits; 0 before prepare).
    rate: AtomicU32,
    /// The audio thread refused a payload built for an old rate.
    pub rebuild: AtomicBool,
    pub stop: AtomicBool,
    /// The chooser steps the loader has acted on (model, IR).
    pub seen: [AtomicU32; 2],
    status: Mutex<Status>,
    requests: Mutex<Requests>,
    loader: Mutex<Option<Thread>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    pub fn rate(&self) -> f32 {
        f32::from_bits(self.rate.load(Ordering::Acquire))
    }

    pub fn set_rate(&self, rate: f32) {
        self.rate.store(rate.to_bits(), Ordering::Release);
        self.wake();
    }

    /// The files chosen now: the status, with a chooser the loader has
    /// not acted on yet resolved as it will resolve it (so a save right
    /// after a choice keeps the choice).
    pub fn chosen(&self, slots: (u32, u32)) -> Status {
        let mut s = self.status();
        let resolve = |kind, slot: u32, seen: &AtomicU32, path: &mut Option<PathBuf>| {
            if slot != seen.load(Ordering::Acquire) {
                match slot {
                    0 => *path = None,
                    k => {
                        if let Some(p) = catalog::path_of(kind, k) {
                            *path = Some(p);
                        }
                    }
                }
            }
        };
        resolve(catalog::Kind::Model, slots.0, &self.seen[0], &mut s.model_path);
        resolve(catalog::Kind::Ir, slots.1, &self.seen[1], &mut s.ir_path);
        s
    }

    /// A copy of the status (not for the audio thread).
    pub fn status(&self) -> Status {
        lock(&self.status).clone()
    }

    pub fn status_mut(&self) -> MutexGuard<'_, Status> {
        lock(&self.status)
    }

    pub fn requests(&self) -> MutexGuard<'_, Requests> {
        lock(&self.requests)
    }

    /// Ask for `model` and/or `ir` (session restore, tests) and wake
    /// the loader.
    pub fn request(&self, model: Option<Request>, ir: Option<Request>) {
        self.request_with(model, ir, || {});
    }

    /// [`request`](Self::request), running `adopt` under the request
    /// lock (the loader then takes whatever `adopt` changed as part of
    /// the request).
    pub fn request_with(&self, model: Option<Request>, ir: Option<Request>, adopt: impl FnOnce()) {
        {
            let mut r = self.requests();
            let mut s = self.status_mut();
            if let Some(m) = model {
                s.model_path = match &m { Request::Path(p) => Some(p.clone()), Request::Nothing => None };
                r.model = Some(m);
            }
            if let Some(i) = ir {
                s.ir_path = match &i { Request::Path(p) => Some(p.clone()), Request::Nothing => None };
                r.ir = Some(i);
            }
            adopt();
        }
        self.wake();
    }

    pub fn set_loader(&self, thread: Option<Thread>) {
        *lock(&self.loader) = thread;
    }

    /// Wake the loader (not from the audio thread: it locks).
    pub fn wake(&self) {
        if let Some(t) = lock(&self.loader).as_ref() {
            t.unpark();
        }
    }
}

/// The session's extra state: the chosen files' paths, as text:
///
/// ```text
/// replica-state 1
/// model=/any/path/Amp.nam
/// ir=/any/path/Cab.wav
/// ```
///
/// A path is any file on disk, not only one in the captures folder; an
/// empty value unloads; a line left out leaves that slot as it is.
///
/// # Host control
///
/// A host loads a model and/or a response of its choosing by handing
/// Replica a state chunk (VST3 `setState`, CLAP `state.load`): the
/// instance's current state (from `getState`) with its extra state
/// replaced by the lines to change, in stave's chunk layout,
/// little-endian:
///
/// ```text
/// "STVE" | u32 1 (format) | u32 state version (the current chunk's)
/// u32 1 (PARAMS) | u32 len | the current chunk's knob values, unchanged
/// u32 2 (EXTRA) | u32 len | the text above (len bytes)
/// u32 0 | u32 0 (end)
/// ```
///
/// The PARAMS section is what keeps the knobs: stave gives a parameter a
/// chunk never mentions its default (exact-state semantics for presets
/// and undo), so a chunk with only the extra state resets every knob.
/// The file is read and built on the loader thread and reaches the audio
/// thread through the lock-free exchange with a crossfade, exactly as a
/// choice on the face does; the next `getState` holds the whole state,
/// the new path included. Bitdepth's DAW builds this chunk
/// (tools/bitdepth-daw, `models/replica.rs`); [`host_chunk`] here builds
/// it for tests and tools. See docs/replica-model-format.md, "Loading
/// from a host".
pub fn encode_state(status: &Status) -> Vec<u8> {
    let path = |p: &Option<PathBuf>| p.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    format!("replica-state 1\nmodel={}\nir={}\n", path(&status.model_path), path(&status.ir_path)).into_bytes()
}

/// The state chunk a host hands Replica to load `model` and/or `ir`
/// (`None`: leave that slot as it is) and change nothing else: `current`
/// (the instance's `getState`) with its extra state replaced by the
/// lines to change, every other section (the knobs, anything newer)
/// kept as it is. With an empty or unreadable `current` (a fresh
/// instance) the chunk holds the extra state alone, and the knobs take
/// their defaults. See "Host control" on [`encode_state`].
pub fn host_chunk(current: &[u8], model: Option<&Request>, ir: Option<&Request>) -> Vec<u8> {
    let line = |key: &str, r: &Request| match r {
        Request::Path(p) => format!("{key}={}\n", p.to_string_lossy()),
        Request::Nothing => format!("{key}=\n"),
    };
    let mut text = String::from("replica-state 1\n");
    text.extend(model.map(|r| line("model", r)));
    text.extend(ir.map(|r| line("ir", r)));
    let section = |out: &mut Vec<u8>, tag: u32, payload: &[u8]| {
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(payload);
    };
    let (header, kept) = chunk_sections(current).unwrap_or(([1, 1], Vec::new()));
    let mut out = b"STVE".to_vec();
    for word in header {
        out.extend_from_slice(&word.to_le_bytes());
    }
    for (tag, payload) in kept.into_iter().filter(|(tag, _)| *tag != EXTRA) {
        section(&mut out, tag, payload);
    }
    section(&mut out, EXTRA, text.as_bytes());
    out.extend_from_slice(&[0; 8]);
    out
}

/// Stave's EXTRA section tag (the plugin's own state).
const EXTRA: u32 = 2;

/// A stave state chunk's header words (format, state version) and its
/// sections (tag, payload) up to the end sentinel.
type Sections<'a> = ([u32; 2], Vec<(u32, &'a [u8])>);

/// `bytes` read as a stave state chunk; `None` if it is not one.
fn chunk_sections(bytes: &[u8]) -> Option<Sections<'_>> {
    let word = |at: usize| bytes.get(at..at + 4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]));
    if bytes.get(..4) != Some(b"STVE".as_slice()) {
        return None;
    }
    let header = [word(4)?, word(8)?];
    let mut sections = Vec::new();
    let mut at = 12;
    while at < bytes.len() {
        let (tag, len) = (word(at)?, word(at + 4)? as usize);
        if tag == 0 {
            break;
        }
        let start = at + 8;
        sections.push((tag, bytes.get(start..start.checked_add(len)?)?));
        at = start + len;
    }
    Some((header, sections))
}

/// The paths a session chose (`None`: that line is absent; an empty
/// path: nothing chosen).
pub fn decode_state(bytes: &[u8]) -> (Option<Request>, Option<Request>) {
    let Ok(text) = std::str::from_utf8(bytes) else { return (None, None) };
    let mut lines = text.lines();
    if lines.next() != Some("replica-state 1") {
        return (None, None);
    }
    let (mut model, mut ir) = (None, None);
    for line in lines {
        let req = |v: &str| if v.is_empty() { Request::Nothing } else { Request::Path(PathBuf::from(v)) };
        if let Some(v) = line.strip_prefix("model=") {
            model = Some(req(v));
        } else if let Some(v) = line.strip_prefix("ir=") {
            ir = Some(req(v));
        }
    }
    (model, ir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_round_trips_paths_with_spaces() {
        let status = Status {
            model_path: Some("/a b/Amp Lite.replica.json".into()),
            ir_path: None,
            ..Status::default()
        };
        let (m, i) = decode_state(&encode_state(&status));
        assert_eq!(m, Some(Request::Path("/a b/Amp Lite.replica.json".into())));
        assert_eq!(i, Some(Request::Nothing));
        assert_eq!(decode_state(b"garbage"), (None, None));
    }
}
