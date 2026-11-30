//! Reading a model file: a Replica model (`*.replica.json`, written by
//! `replica-train`; docs/replica-model-format.md in the stave repo) or
//! any Neural Amp Modeler `.nam` file. A Replica model IS a `.nam`
//! document with a `replica` block added, so stave-dsp's `.nam` reader
//! builds the network for both; the `replica` block adds the calibration
//! and the training metrics the face shows.

use std::path::{Path, PathBuf};

use stave::dsp::learned::nam::{self, Network};

use super::catalog::display_name;
use super::json::Json;

/// A model file larger than this is refused unread (the largest
/// slimmable `.nam` files are a few MB).
pub const MAX_MODEL_BYTES: u64 = 64 * 1024 * 1024;

/// What the face shows about a loaded model.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelInfo {
    pub path: PathBuf,
    pub name: String,
    /// "WAVENET", "LSTM" or "SLIMMABLE".
    pub architecture: &'static str,
    /// The size preset ("LITE", "LSTM16") when the file names one.
    pub size: Option<String>,
    pub validation_esr: Option<f64>,
    /// The rate it was trained at.
    pub sample_rate: f32,
    /// The capture's send level, dBFS: INPUT at 0 dB drives the model as
    /// that level drove the hardware.
    pub send_dbfs: Option<f32>,
    pub multiply_adds: usize,
}

/// A model file, read: its network (unprepared) and what it says.
pub struct ModelFile {
    pub info: ModelInfo,
    pub network: Network,
}

pub fn read(path: &Path) -> Result<ModelFile, String> {
    let size = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?.len();
    if size > MAX_MODEL_BYTES {
        return Err(format!("{} is {size} bytes (more than {MAX_MODEL_BYTES})", path.display()));
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&text, path)
}

pub fn parse(text: &str, path: &Path) -> Result<ModelFile, String> {
    let file = nam::parse(text).map_err(|e| format!("{}: {e}", display_name(path)))?;
    let json = Json::parse(text).map_err(|e| format!("{}: {e}", display_name(path)))?;
    let replica = json.get("replica");
    let name = replica
        .and_then(|r| r.get("name"))
        .and_then(Json::str)
        .map(String::from)
        .or(file.metadata.name.clone())
        .unwrap_or_else(|| display_name(path));
    let architecture = match &file.network {
        Network::WaveNet(_) => "WAVENET",
        Network::Lstm(_) => "LSTM",
        Network::Container(_) => "SLIMMABLE",
    };
    let size = replica.and_then(|r| r.get("size")).and_then(Json::str).map(str::to_uppercase);
    let validation_esr = replica
        .and_then(|r| r.at(&["metrics", "validation_esr"]))
        .or_else(|| json.at(&["metadata", "training", "validation_esr"]))
        .and_then(Json::num);
    let send_dbfs = replica.and_then(|r| r.at(&["calibration", "input_dbfs"])).and_then(Json::num).map(|v| v as f32);
    Ok(ModelFile {
        info: ModelInfo {
            path: path.to_path_buf(),
            name,
            architecture,
            size,
            validation_esr,
            sample_rate: file.network.sample_rate(),
            send_dbfs,
            multiply_adds: file.network.multiply_adds(),
        },
        network: file.network,
    })
}
