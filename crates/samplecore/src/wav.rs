//! WAV decoding (RIFF/WAVE, integer PCM 16/24-bit or 32-bit float, any
//! channel count, folded to mono). Runs at load, never on the audio thread.

use super::Take;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WavError {
    NotRiff,
    NoFormat,
    NoData,
    Unsupported { format: u16, bits: u16 },
    Truncated,
}

impl core::fmt::Display for WavError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            WavError::NotRiff => write!(f, "not a RIFF/WAVE file"),
            WavError::NoFormat => write!(f, "no fmt chunk"),
            WavError::NoData => write!(f, "no data chunk"),
            WavError::Unsupported { format, bits } => write!(f, "unsupported encoding (format {format}, {bits} bit)"),
            WavError::Truncated => write!(f, "truncated"),
        }
    }
}

fn u16_at(b: &[u8], i: usize) -> Result<u16, WavError> {
    b.get(i..i + 2).map(|s| u16::from_le_bytes([s[0], s[1]])).ok_or(WavError::Truncated)
}

fn u32_at(b: &[u8], i: usize) -> Result<u32, WavError> {
    b.get(i..i + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).ok_or(WavError::Truncated)
}

/// Decode `bytes` to a mono take (channels averaged).
pub fn decode(bytes: &[u8]) -> Result<Take, WavError> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(WavError::NotRiff);
    }
    let mut fmt = None;
    let mut data = None;
    let mut i = 12;
    while i + 8 <= bytes.len() {
        let id = &bytes[i..i + 4];
        let len = u32_at(bytes, i + 4)? as usize;
        let body = bytes.get(i + 8..i + 8 + len).ok_or(WavError::Truncated)?;
        match id {
            b"fmt " => {
                let format = u16_at(body, 0)?;
                let channels = u16_at(body, 2)?;
                let rate = u32_at(body, 4)?;
                let bits = u16_at(body, 14)?;
                // WAVE_FORMAT_EXTENSIBLE carries the real format in its sub-GUID.
                let format = if format == 0xFFFE { u16_at(body, 24)? } else { format };
                fmt = Some((format, channels, rate, bits));
            }
            b"data" => data = Some(body),
            _ => {}
        }
        i += 8 + len + (len & 1);
    }
    let (format, channels, rate, bits) = fmt.ok_or(WavError::NoFormat)?;
    let data = data.ok_or(WavError::NoData)?;
    let width = match (format, bits) {
        (1, 16) => 2,
        (1, 24) => 3,
        (3, 32) => 4,
        _ => return Err(WavError::Unsupported { format, bits }),
    };
    let ch = usize::from(channels.max(1));
    let frame_bytes = width * ch;
    let frames = data.len() / frame_bytes;
    let mut out = Vec::with_capacity(frames);
    for f in 0..frames {
        let mut sum = 0.0f32;
        for c in 0..ch {
            let s = &data[f * frame_bytes + c * width..f * frame_bytes + (c + 1) * width];
            sum += match width {
                2 => f32::from(i16::from_le_bytes([s[0], s[1]])) / 32_768.0,
                3 => (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8_388_608.0,
                _ => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
            };
        }
        out.push(sum / ch as f32);
    }
    Ok(Take::new(rate as f32, out))
}
