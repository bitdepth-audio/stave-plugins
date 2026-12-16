//! The sample manifest gate, shared by build.rs (which refuses to build)
//! and tests/manifest.rs (which proves it refuses). A bundled sample is
//! accepted only with a `samples/manifest.csv` row (path, source, url,
//! license, author, sha256, retrieved_at) whose license is accepted
//! (docs/drums/sources.md: CC0, public domain, CC BY 4.0 with credit),
//! whose fields are filled, and whose sha256 is the file's.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// The licenses a bundled sample may carry.
pub const ACCEPTED: &[&str] = &["CC0-1.0", "CC-BY-4.0", "public-domain"];

pub const HEADER: [&str; 7] = ["path", "source", "url", "license", "author", "sha256", "retrieved_at"];

/// One manifest row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: String,
    pub source: String,
    pub url: String,
    pub license: String,
    pub author: String,
    pub sha256: String,
    pub retrieved_at: String,
}

/// Parse RFC 4180 CSV (quoted fields may hold commas and doubled quotes).
pub fn parse_csv(text: &str) -> Result<Vec<Vec<String>>, String> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            (true, '"') => quoted = false,
            (true, c) => field.push(c),
            (false, '"') if field.is_empty() => quoted = true,
            (false, ',') => row.push(std::mem::take(&mut field)),
            (false, '\r') => {}
            (false, '\n') => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            (false, c) => field.push(c),
        }
    }
    if quoted {
        return Err("unterminated quoted field".into());
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    Ok(rows)
}

/// The manifest's rows, keyed by path.
pub fn read_manifest(dir: &Path) -> Result<BTreeMap<String, Row>, String> {
    let path = dir.join("manifest.csv");
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut rows = parse_csv(&text)?.into_iter();
    let header = rows.next().ok_or("manifest.csv is empty")?;
    if header != HEADER {
        return Err(format!("manifest.csv header is {header:?}, expected {HEADER:?}"));
    }
    let mut out = BTreeMap::new();
    for (i, r) in rows.enumerate() {
        let [path, source, url, license, author, sha256, retrieved_at]: [String; 7] =
            r.try_into().map_err(|r: Vec<String>| format!("manifest.csv row {}: {} fields, expected 7", i + 2, r.len()))?;
        let row = Row { path: path.clone(), source, url, license, author, sha256, retrieved_at };
        if out.insert(path.clone(), row).is_some() {
            return Err(format!("manifest.csv: {path} has two rows"));
        }
    }
    Ok(out)
}

/// Every audio file under `dir`, as a path relative to it with `/`.
pub fn audio_files(dir: &Path) -> Result<Vec<String>, String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), String> {
        let mut entries: Vec<PathBuf> = fs::read_dir(dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .map(|e| e.map(|e| e.path()).map_err(|e| e.to_string()))
            .collect::<Result<_, _>>()?;
        entries.sort();
        for p in entries {
            if p.is_dir() {
                walk(root, &p, out)?;
            } else if p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                matches!(e.to_ascii_lowercase().as_str(), "wav" | "flac" | "aif" | "aiff" | "ogg" | "mp3")
            }) {
                let rel = p.strip_prefix(root).map_err(|e| e.to_string())?;
                out.push(rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"));
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out)?;
    Ok(out)
}

/// Check every audio file in `dir` against its manifest; returns the
/// accepted files (relative paths), or every problem found.
pub fn verify(dir: &Path) -> Result<Vec<String>, String> {
    let rows = read_manifest(dir)?;
    let files = audio_files(dir)?;
    let mut problems = Vec::new();
    for f in &files {
        let Some(row) = rows.get(f) else {
            problems.push(format!("{f}: no manifest row"));
            continue;
        };
        if !ACCEPTED.contains(&row.license.as_str()) {
            problems.push(format!("{f}: license {:?} is not accepted ({ACCEPTED:?})", row.license));
        }
        for (name, value) in [("source", &row.source), ("url", &row.url), ("author", &row.author), ("retrieved_at", &row.retrieved_at)] {
            if value.trim().is_empty() {
                problems.push(format!("{f}: empty {name}"));
            }
        }
        match fs::read(dir.join(f)) {
            Ok(bytes) => {
                let digest = sha256_hex(&bytes);
                if digest != row.sha256 {
                    problems.push(format!("{f}: sha256 {digest} does not match the manifest's {}", row.sha256));
                }
            }
            Err(e) => problems.push(format!("{f}: {e}")),
        }
    }
    for path in rows.keys() {
        if !files.contains(path) {
            problems.push(format!("{path}: manifest row without a file"));
        }
    }
    let credits = fs::read_to_string(dir.join("CREDITS.md")).unwrap_or_default();
    for row in rows.values() {
        let title = row.source.split(':').next().unwrap_or("");
        if !credits.contains(title) || !credits.contains(&row.license) {
            problems.push(format!("CREDITS.md does not credit {title} ({})", row.license));
            break;
        }
    }
    if problems.is_empty() {
        Ok(files)
    } else {
        Err(problems.join("\n"))
    }
}

/// SHA-256 (FIPS 180-4) of `data`, lower-case hex.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98,
        0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
        0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8,
        0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
        0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819,
        0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
        0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] =
        [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    let mut w = [0u32; 64];
    // The padding above makes the message a whole number of 64-byte blocks.
    for chunk in msg.as_chunks::<64>().0 {
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}
