//! What a sampler saves in a session: the instrument as self-contained
//! SFZ text (every include resolved, every sample path absolute) and a
//! table of the samples it plays, each with its size and a content
//! fingerprint, so a moved or changed sample is named at load instead of
//! playing something else.
//!
//! ```text
//! BITDEPTH-SAMPLER 1
//! name <name>
//! sample <size> <fingerprint hex> <absolute path>
//! …
//! sfz
//! <SFZ text to the end>
//! ```

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::sfz::{emit, Loaded};

const MAGIC: &str = "BITDEPTH-SAMPLER 1";
/// Bytes read from each end of a sample for its fingerprint.
const ENDS: u64 = 64 * 1024;

/// One sample the saved instrument plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedSample {
    pub path: PathBuf,
    pub size: u64,
    pub fingerprint: u64,
}

/// A saved instrument.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub name: String,
    pub samples: Vec<SavedSample>,
    pub sfz: String,
}

/// FNV-1a over the size and the first and last 64 KiB of `path`.
pub fn fingerprint(path: &Path) -> std::io::Result<(u64, u64)> {
    let mut f = std::fs::File::open(path)?;
    let size = f.metadata()?.len();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |bytes: &[u8]| {
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01B3);
        }
    };
    eat(&size.to_le_bytes());
    let mut buf = vec![0u8; ENDS.min(size) as usize];
    f.read_exact(&mut buf)?;
    eat(&buf);
    if size > ENDS {
        let tail = ENDS.min(size - ENDS);
        f.seek(SeekFrom::Start(size - tail))?;
        let mut buf = vec![0u8; tail as usize];
        f.read_exact(&mut buf)?;
        eat(&buf);
    }
    Ok((size, h))
}

impl State {
    /// The state of a loaded instrument (reads each sample's ends).
    pub fn of(loaded: &Loaded) -> Result<Self, String> {
        let mut samples = Vec::with_capacity(loaded.samples.len());
        let mut names = Vec::with_capacity(loaded.samples.len());
        for p in &loaded.samples {
            let abs = std::path::absolute(p).map_err(|e| format!("{}: {e}", p.display()))?;
            let (size, fp) = fingerprint(&abs).map_err(|e| format!("{}: {e}", abs.display()))?;
            names.push(abs.to_string_lossy().replace('\\', "/"));
            samples.push(SavedSample { path: abs, size, fingerprint: fp });
        }
        let sfz = emit(&loaded.instrument, &names)?;
        Ok(Self { name: loaded.instrument.name.to_string(), samples, sfz })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut s = format!("{MAGIC}\nname {}\n", self.name.replace('\n', " "));
        for x in &self.samples {
            s.push_str(&format!("sample {} {:016x} {}\n", x.size, x.fingerprint, x.path.display()));
        }
        s.push_str("sfz\n");
        s.push_str(&self.sfz);
        s.into_bytes()
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let text = std::str::from_utf8(bytes).map_err(|_| "saved sampler state is not UTF-8".to_string())?;
        let mut lines = text.split_inclusive('\n');
        let first = lines.next().unwrap_or("").trim_end();
        if first != MAGIC {
            return Err(format!("saved sampler state starts '{first}', not '{MAGIC}'"));
        }
        let mut name = String::new();
        let mut samples = Vec::new();
        let mut consumed = first.len() + 1;
        for line in lines {
            consumed += line.len();
            let l = line.trim_end_matches(['\n', '\r']);
            if l == "sfz" {
                return Ok(Self { name, samples, sfz: text[consumed.min(text.len())..].to_string() });
            }
            if let Some(n) = l.strip_prefix("name ") {
                name = n.to_string();
            } else if let Some(rest) = l.strip_prefix("sample ") {
                let mut it = rest.splitn(3, ' ');
                let (Some(size), Some(fp), Some(path)) = (it.next(), it.next(), it.next()) else {
                    return Err(format!("saved sample line '{l}'"));
                };
                samples.push(SavedSample {
                    path: PathBuf::from(path),
                    size: size.parse().map_err(|_| format!("saved sample size '{size}'"))?,
                    fingerprint: u64::from_str_radix(fp, 16).map_err(|_| format!("saved sample fingerprint '{fp}'"))?,
                });
            } else {
                return Err(format!("saved sampler state line '{l}'"));
            }
        }
        Err("saved sampler state has no sfz section".into())
    }

    /// Every saved sample is where it was, unchanged; otherwise each one
    /// that is not, named.
    pub fn verify(&self) -> Result<(), Vec<String>> {
        let problems: Vec<String> = self
            .samples
            .iter()
            .filter_map(|s| match fingerprint(&s.path) {
                Ok((size, fp)) if size == s.size && fp == s.fingerprint => None,
                Ok(_) => Some(format!("{}: changed since the session was saved", s.path.display())),
                Err(e) => Some(format!("{}: {e}", s.path.display())),
            })
            .collect();
        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems)
        }
    }
}
