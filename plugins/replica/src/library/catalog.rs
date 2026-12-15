//! The captures folder — `~/Music/Bitdepth/Captures` (or
//! `$REPLICA_CAPTURES`) — listed for the two dropdowns: models
//! (`*.replica.json`, `*.nam`) and impulse responses (`*.wav`, a capture
//! folder's `ir.wav` named after its folder; a device capture's
//! `input.wav`/`output.wav` are not responses). Three folders deep,
//! sorted by name, re-read at most once a second. Never called on the
//! audio thread.
//!
//! A slot is a FILE-CHOOSER parameter's step: 0 is "none", step `k` the
//! `k`th file of the listing as it was when chosen. The chosen path is
//! what a session stores; the step only carries the choice from the face.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::params::SLOTS;

/// What a listing holds.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Model,
    Ir,
}

/// One file the dropdown offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
}

/// The "none" row's label.
pub const NONE: &str = "— NONE —";
/// A listing is re-read when older than this.
const FRESH: Duration = Duration::from_secs(1);
/// Folders below the root a listing walks into.
const DEPTH: usize = 3;

type Cached = Option<(Instant, PathBuf, Arc<Vec<Entry>>)>;
static MODELS: Mutex<Cached> = Mutex::new(None);
static IRS: Mutex<Cached> = Mutex::new(None);

/// The captures folder.
pub fn root() -> PathBuf {
    if let Some(dir) = std::env::var_os("REPLICA_CAPTURES") {
        return PathBuf::from(dir);
    }
    let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from);
    home.join("Music/Bitdepth/Captures")
}

/// Whether `path` is a model file this plugin reads.
pub fn is_model(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    name.ends_with(".replica.json") || name.ends_with(".nam")
}

fn is_ir(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    name.ends_with(".wav") && name != "input.wav" && name != "output.wav"
}

/// The name a file shows under.
pub fn display_name(path: &Path) -> String {
    let file = path.file_name().and_then(|n| n.to_str()).unwrap_or("?");
    let lower = file.to_ascii_lowercase();
    if lower == "ir.wav" {
        if let Some(dir) = path.parent().and_then(Path::file_name).and_then(|n| n.to_str()) {
            return dir.to_string();
        }
    }
    for ext in [".replica.json", ".nam", ".wav"] {
        if lower.ends_with(ext) {
            return file[..file.len() - ext.len()].to_string();
        }
    }
    file.to_string()
}

fn walk(dir: &Path, depth: usize, want: fn(&Path) -> bool, out: &mut Vec<Entry>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    let mut paths: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        let hidden = p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.'));
        if hidden {
            continue;
        }
        if p.is_dir() {
            if depth > 0 {
                walk(&p, depth - 1, want, out);
            }
        } else if want(&p) {
            out.push(Entry { name: display_name(&p), path: p });
        }
    }
}

/// The files of `kind` under the captures folder, sorted by name; at
/// most `SLOTS − 1` (the chooser's steps after "none").
pub fn list(kind: Kind) -> Arc<Vec<Entry>> {
    let cache = match kind {
        Kind::Model => &MODELS,
        Kind::Ir => &IRS,
    };
    let root = root();
    let mut cached = cache.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((at, dir, entries)) = cached.as_ref() {
        if at.elapsed() < FRESH && *dir == root {
            return entries.clone();
        }
    }
    let mut entries = Vec::new();
    walk(&root, DEPTH, if kind == Kind::Model { is_model } else { is_ir }, &mut entries);
    entries.sort_by_key(|e| e.name.to_lowercase());
    entries.truncate(SLOTS as usize - 1);
    let entries = Arc::new(entries);
    *cached = Some((Instant::now(), root, entries.clone()));
    entries
}

/// The dropdown's rows: "none", then every file.
pub fn labels(kind: Kind) -> Vec<String> {
    std::iter::once(NONE.to_string()).chain(list(kind).iter().map(|e| e.name.clone())).collect()
}

pub fn model_labels() -> Vec<String> {
    labels(Kind::Model)
}

pub fn ir_labels() -> Vec<String> {
    labels(Kind::Ir)
}

/// The file chooser step `slot` names now (`None` for "none" or a step
/// past the listing).
pub fn path_of(kind: Kind, slot: u32) -> Option<PathBuf> {
    let i = (slot as usize).checked_sub(1)?;
    list(kind).get(i).map(|e| e.path.clone())
}

/// The step that names `path` now (0 when it is not listed).
pub fn slot_of(kind: Kind, path: &Path) -> u32 {
    list(kind).iter().position(|e| e.path == path).map_or(0, |i| i as u32 + 1)
}
