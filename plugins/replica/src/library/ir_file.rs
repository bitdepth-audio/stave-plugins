//! Reading an impulse response: a WAV file (mono or stereo, any common
//! encoding), at most [`MAX_IR_SECONDS`] long (a longer file is cut
//! there with a short fade, and says so), normalised to unit energy so
//! a cabinet and a hall land at comparable loudness.

use std::path::{Path, PathBuf};

use stave::dsp::units::SampleRate;
use stave::dsp::ImpulseResponse;

use super::catalog::display_name;
use super::wav;

/// The longest response loaded (a long hall); the rest is cut.
pub const MAX_IR_SECONDS: f32 = 10.0;
/// A WAV file larger than this is refused unread.
pub const MAX_IR_BYTES: u64 = 256 * 1024 * 1024;
/// The fade over the last samples of a cut response.
const CUT_FADE_SECONDS: f32 = 0.05;

/// What the face shows about a loaded response.
#[derive(Clone, Debug, PartialEq)]
pub struct IrInfo {
    pub path: PathBuf,
    pub name: String,
    pub seconds: f32,
    pub channels: usize,
    pub sample_rate: f32,
    /// The file ran past [`MAX_IR_SECONDS`].
    pub truncated: bool,
}

pub struct IrFile {
    pub info: IrInfo,
    /// Two lanes (a mono file twice), recorded at its rate.
    pub response: ImpulseResponse,
}

pub fn read(path: &Path) -> Result<IrFile, String> {
    let size = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?.len();
    if size > MAX_IR_BYTES {
        return Err(format!("{} is {size} bytes (more than {MAX_IR_BYTES})", path.display()));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    decode(&bytes, path)
}

pub fn decode(bytes: &[u8], path: &Path) -> Result<IrFile, String> {
    let name = display_name(path);
    // Read one frame past the cap to know whether it was cut.
    let probe = wav::decode(bytes, usize::MAX).map_err(|e| format!("{name}: {e}"))?;
    let cap = (MAX_IR_SECONDS * probe.sample_rate) as usize;
    let truncated = probe.frames() > cap;
    let mut audio = probe;
    if audio.frames() == 0 {
        return Err(format!("{name}: empty response"));
    }
    if truncated {
        let fade = ((CUT_FADE_SECONDS * audio.sample_rate) as usize).clamp(1, cap);
        for ch in &mut audio.channels {
            ch.truncate(cap);
            for (k, s) in ch[cap - fade..].iter_mut().enumerate() {
                *s *= 1.0 - (k + 1) as f32 / fade as f32;
            }
        }
    }
    let energy: f64 = audio.channels.iter().flatten().map(|&s| f64::from(s) * f64::from(s)).sum::<f64>()
        / audio.channels.len() as f64;
    if energy <= 1e-20 {
        return Err(format!("{name}: silent response"));
    }
    let scale = (1.0 / energy.sqrt()) as f32;
    for ch in &mut audio.channels {
        for s in ch.iter_mut() {
            *s *= scale;
        }
    }
    let (left, right) = match audio.channels.as_slice() {
        [mono] => (mono.as_slice(), mono.as_slice()),
        [l, r, ..] => (l.as_slice(), r.as_slice()),
        [] => return Err(format!("{name}: no channels")),
    };
    let response = ImpulseResponse::stereo(left, right).recorded_at(SampleRate::new(audio.sample_rate));
    Ok(IrFile {
        info: IrInfo {
            path: path.to_path_buf(),
            name,
            seconds: audio.frames() as f32 / audio.sample_rate,
            channels: audio.channels.len(),
            sample_rate: audio.sample_rate,
            truncated,
        },
        response,
    })
}
