//! SFZ: the instrument interchange format, and what a sampler saves
//! (docs/sampler/design.md §1). The supported subset maps onto an
//! [`Instrument`]; anything outside it is refused by name, every error in
//! the file reported at once, with its file and line. No instrument
//! loads with regions missing.
//!
//! ```text
//! lex.rs    text → headers and opcode=value tokens, with lines
//! parse.rs  tokens → regions with their inherited opcodes (#define, #include)
//! map.rs    regions → zones and slots, against the subset; samples loaded
//! emit.rs   an instrument → SFZ text (the subset, every opcode explicit)
//! ```

mod emit;
mod lex;
mod map;
mod parse;

use std::path::{Path, PathBuf};

pub use emit::emit;
pub use lex::{lex, LexError, Lexed, Token};
pub use map::key;
pub use parse::{parse, Control, Opcode, Parsed, Region};

use crate::{Instrument, Sample};

/// One reason an SFZ file does not load.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SfzError {
    pub file: PathBuf,
    pub line: u32,
    /// The opcode or header at fault ("" when none).
    pub opcode: String,
    pub reason: String,
}

impl SfzError {
    pub fn at(file: &Path, line: u32, opcode: &str, reason: String) -> Self {
        Self { file: file.to_path_buf(), line, opcode: opcode.into(), reason }
    }
}

impl core::fmt::Display for SfzError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let name = self.file.file_name().map_or_else(|| self.file.display().to_string(), |n| n.to_string_lossy().into_owned());
        if self.opcode.is_empty() {
            write!(f, "{name}:{}: {}", self.line, self.reason)
        } else {
            write!(f, "{name}:{}: {}: {}", self.line, self.opcode, self.reason)
        }
    }
}

/// A sample as a loader returns it.
#[derive(Clone, Debug)]
pub struct LoadedSample {
    pub sample: Sample,
    /// The file's own loop (a `smpl` chunk): start, end inclusive.
    pub smpl_loop: Option<(u32, u32)>,
}

/// A loaded SFZ instrument and the sample files it plays (in sample
/// order).
#[derive(Clone, Debug)]
pub struct Loaded {
    pub instrument: Instrument,
    pub samples: Vec<PathBuf>,
}

/// Load `text`, the SFZ file at `file`: includes read through
/// `read_text`, samples through `load` (paths resolved against the file's
/// folder and `default_path`).
pub fn load(
    text: &str,
    file: &Path,
    read_text: &mut dyn FnMut(&Path) -> Result<String, String>,
    load: &mut dyn FnMut(&Path) -> Result<LoadedSample, String>,
) -> Result<Loaded, Vec<SfzError>> {
    let parsed = parse(text, file, read_text)?;
    let name = file.file_stem().map_or_else(|| "instrument".to_string(), |s| s.to_string_lossy().into_owned());
    let base = file.parent().unwrap_or(Path::new(""));
    let (instrument, samples) = map::build(&name, &parsed, base, load)?;
    Ok(Loaded { instrument, samples })
}

/// Read a WAV file whole, keeping mono or stereo (the resident loader).
pub fn load_wav(path: &Path) -> Result<LoadedSample, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let info = crate::wav::scan(&mut std::io::Cursor::new(&bytes)).map_err(|e| e.to_string())?;
    let sample = crate::wav::decode(&bytes).map_err(|e| e.to_string())?;
    Ok(LoadedSample { sample, smpl_loop: info.smpl_loop })
}

/// Load the SFZ file at `path` from disk, samples resident.
pub fn load_file(path: &Path) -> Result<Loaded, Vec<SfzError>> {
    let text = std::fs::read_to_string(path).map_err(|e| vec![SfzError::at(path, 0, "", e.to_string())])?;
    load(&text, path, &mut |p| std::fs::read_to_string(p).map_err(|e| e.to_string()), &mut load_wav)
}
