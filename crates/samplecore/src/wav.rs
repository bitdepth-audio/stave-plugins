//! WAV decoding (RIFF/WAVE, integer PCM 16/24-bit or 32-bit float). Runs
//! at load, never on the audio thread. [`decode_mono`] folds any channel
//! count to mono (drum one-shots); [`decode`] keeps mono or stereo and
//! refuses more.

use super::Sample;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WavError {
    NotRiff,
    NoFormat,
    NoData,
    Unsupported { format: u16, bits: u16 },
    Channels(u16),
    Truncated,
}

impl core::fmt::Display for WavError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            WavError::NotRiff => write!(f, "not a RIFF/WAVE file"),
            WavError::NoFormat => write!(f, "no fmt chunk"),
            WavError::NoData => write!(f, "no data chunk"),
            WavError::Unsupported { format, bits } => write!(f, "unsupported encoding (format {format}, {bits} bit)"),
            WavError::Channels(n) => write!(f, "{n} channels (mono or stereo only)"),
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

/// The format and the data of a WAV file.
struct Pcm<'a> {
    rate: u32,
    channels: usize,
    width: usize,
    data: &'a [u8],
}

impl Pcm<'_> {
    #[inline]
    fn value(&self, s: &[u8]) -> f32 {
        match self.width {
            2 => f32::from(i16::from_le_bytes([s[0], s[1]])) / 32_768.0,
            3 => (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8_388_608.0,
            _ => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
        }
    }
}

/// Decode `bytes` to a mono sample (channels averaged).
pub fn decode_mono(bytes: &[u8]) -> Result<Sample, WavError> {
    let pcm = parse(bytes)?;
    let (ch, width) = (pcm.channels, pcm.width);
    let frame_bytes = width * ch;
    let frames = pcm.data.len() / frame_bytes;
    let mut out = Vec::with_capacity(frames);
    for f in 0..frames {
        let mut sum = 0.0f32;
        for c in 0..ch {
            let s = &pcm.data[f * frame_bytes + c * width..f * frame_bytes + (c + 1) * width];
            sum += pcm.value(s);
        }
        out.push(sum / ch as f32);
    }
    Ok(Sample::mono(pcm.rate as f32, out))
}

/// Decode `bytes`, keeping mono or stereo.
pub fn decode(bytes: &[u8]) -> Result<Sample, WavError> {
    let pcm = parse(bytes)?;
    if pcm.channels > 2 {
        return Err(WavError::Channels(pcm.channels as u16));
    }
    let values = pcm.data.len() / pcm.width / pcm.channels * pcm.channels;
    let out: Vec<f32> = (0..values).map(|i| pcm.value(&pcm.data[i * pcm.width..(i + 1) * pcm.width])).collect();
    Ok(if pcm.channels == 2 { Sample::stereo(pcm.rate as f32, out) } else { Sample::mono(pcm.rate as f32, out) })
}

fn parse(bytes: &[u8]) -> Result<Pcm<'_>, WavError> {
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
    Ok(Pcm { rate, channels: usize::from(channels.max(1)), width, data })
}

/// What a WAV file holds, read from its chunk headers alone (the audio
/// is not read): enough to stream it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct WavInfo {
    pub rate: u32,
    pub channels: u16,
    /// Bytes per sample: 2 (16-bit), 3 (24-bit) or 4 (32-bit float).
    pub width: u8,
    /// Where the audio starts in the file.
    pub data_offset: u64,
    pub frames: u64,
    /// The first loop of a `smpl` chunk: start, end (inclusive), frames.
    pub smpl_loop: Option<(u32, u32)>,
}

/// Read `r`'s chunk headers (seeking past the audio).
pub fn scan<R: std::io::Read + std::io::Seek>(r: &mut R) -> Result<WavInfo, WavError> {
    use std::io::SeekFrom;
    let mut head = [0u8; 12];
    r.read_exact(&mut head).map_err(|_| WavError::NotRiff)?;
    if &head[0..4] != b"RIFF" || &head[8..12] != b"WAVE" {
        return Err(WavError::NotRiff);
    }
    let mut at = 12u64;
    let (mut fmt, mut data, mut smpl_loop) = (None, None, None);
    loop {
        let mut ch = [0u8; 8];
        if r.read_exact(&mut ch).is_err() {
            break;
        }
        let len = u64::from(u32::from_le_bytes([ch[4], ch[5], ch[6], ch[7]]));
        let body = at + 8;
        match &ch[0..4] {
            b"fmt " => {
                let mut b = vec![0u8; len.min(64) as usize];
                r.read_exact(&mut b).map_err(|_| WavError::Truncated)?;
                let format = u16_at(&b, 0)?;
                let format = if format == 0xFFFE { u16_at(&b, 24)? } else { format };
                fmt = Some((format, u16_at(&b, 2)?, u32_at(&b, 4)?, u16_at(&b, 14)?));
            }
            b"data" => data = Some((body, len)),
            b"smpl" if len >= 36 + 24 => {
                let mut b = vec![0u8; 60];
                r.read_exact(&mut b).map_err(|_| WavError::Truncated)?;
                if u32_at(&b, 28)? > 0 {
                    smpl_loop = Some((u32_at(&b, 36 + 8)?, u32_at(&b, 36 + 12)?));
                }
            }
            _ => {}
        }
        at = body + len + (len & 1);
        r.seek(SeekFrom::Start(at)).map_err(|_| WavError::Truncated)?;
    }
    let (format, channels, rate, bits) = fmt.ok_or(WavError::NoFormat)?;
    let (data_offset, data_len) = data.ok_or(WavError::NoData)?;
    let width: u8 = match (format, bits) {
        (1, 16) => 2,
        (1, 24) => 3,
        (3, 32) => 4,
        _ => return Err(WavError::Unsupported { format, bits }),
    };
    if channels == 0 {
        return Err(WavError::Channels(0));
    }
    let frames = data_len / (u64::from(width) * u64::from(channels));
    Ok(WavInfo { rate, channels, width, data_offset, frames, smpl_loop })
}

/// Convert `bytes` of interleaved PCM in `info`'s encoding to f32.
pub fn convert(info: &WavInfo, bytes: &[u8], out: &mut [f32]) {
    let w = usize::from(info.width);
    for (o, s) in out.iter_mut().zip(bytes.chunks_exact(w)) {
        *o = match w {
            2 => f32::from(i16::from_le_bytes([s[0], s[1]])) / 32_768.0,
            3 => (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8_388_608.0,
            _ => f32::from_le_bytes([s[0], s[1], s[2], s[3]]),
        };
    }
}
