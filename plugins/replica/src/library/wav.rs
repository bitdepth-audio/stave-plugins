//! Reading an impulse response's WAV file: PCM 16/24/32-bit and IEEE
//! float 32/64, plain or WAVE_FORMAT_EXTENSIBLE, any channel count (the
//! first two are kept). Runs on the loader thread only.

/// A decoded file: one `Vec` per channel, and its rate.
#[derive(Clone, Debug, PartialEq)]
pub struct Audio {
    pub sample_rate: f32,
    pub channels: Vec<Vec<f32>>,
}

impl Audio {
    pub fn frames(&self) -> usize {
        self.channels.first().map_or(0, Vec::len)
    }
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// Decode `bytes`, keeping at most `max_frames` frames and two channels.
pub fn decode(bytes: &[u8], max_frames: usize) -> Result<Audio, String> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a WAV file".into());
    }
    let mut at = 12;
    let mut fmt: Option<(u16, usize, u32, u16)> = None;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32_at(bytes, at + 4) as usize;
        let body = at + 8;
        let end = body.saturating_add(size).min(bytes.len());
        if id == b"fmt " {
            if end - body < 16 {
                return Err("short fmt chunk".into());
            }
            let mut tag = u16_at(bytes, body);
            let channels = u16_at(bytes, body + 2) as usize;
            let rate = u32_at(bytes, body + 4);
            let bits = u16_at(bytes, body + 14);
            if tag == 0xFFFE && end - body >= 26 {
                tag = u16_at(bytes, body + 24);
            }
            fmt = Some((tag, channels, rate, bits));
        } else if id == b"data" {
            let (tag, channels, rate, bits) = fmt.ok_or("data before fmt")?;
            if channels == 0 || rate == 0 {
                return Err("no channels or no rate".into());
            }
            let width = usize::from(bits / 8);
            let read: fn(&[u8]) -> f32 = match (tag, bits) {
                (1, 16) => |b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32_768.0,
                (1, 24) => |b| (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0,
                (1, 32) => |b| (i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64 / 2_147_483_648.0) as f32,
                (3, 32) => |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                (3, 64) => |b| f64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]) as f32,
                _ => return Err(format!("unsupported WAV encoding (format {tag}, {bits} bits)")),
            };
            let stride = width * channels;
            let frames = ((end - body) / stride).min(max_frames);
            let keep = channels.min(2);
            let mut out = vec![Vec::with_capacity(frames); keep];
            for f in 0..frames {
                let base = body + f * stride;
                for (c, ch) in out.iter_mut().enumerate() {
                    let v = read(&bytes[base + c * width..base + (c + 1) * width]);
                    ch.push(if v.is_finite() { v } else { 0.0 });
                }
            }
            return Ok(Audio { sample_rate: rate as f32, channels: out });
        }
        at = body + size + (size & 1);
    }
    Err("no data chunk".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(tag: u16, bits: u16, channels: u16, data: &[u8]) -> Vec<u8> {
        let mut b = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        b.extend(16u32.to_le_bytes());
        b.extend(tag.to_le_bytes());
        b.extend(channels.to_le_bytes());
        b.extend(48_000u32.to_le_bytes());
        b.extend((48_000 * u32::from(bits / 8) * u32::from(channels)).to_le_bytes());
        b.extend((bits / 8 * channels).to_le_bytes());
        b.extend(bits.to_le_bytes());
        b.extend(b"data");
        b.extend((data.len() as u32).to_le_bytes());
        b.extend(data);
        b
    }

    #[test]
    fn decodes_pcm_and_float() {
        let a = decode(&wav(1, 16, 1, &[0, 0x40, 0, 0xC0]), usize::MAX).unwrap();
        assert_eq!(a.channels, vec![vec![0.5, -0.5]]);
        let a = decode(&wav(1, 24, 1, &[0, 0, 0x40]), usize::MAX).unwrap();
        assert_eq!(a.channels, vec![vec![0.5]]);
        let f: Vec<u8> = [0.25f32, -1.0].iter().flat_map(|v| v.to_le_bytes()).collect();
        let a = decode(&wav(3, 32, 2, &f), usize::MAX).unwrap();
        assert_eq!(a.channels, vec![vec![0.25], vec![-1.0]]);
    }

    #[test]
    fn truncates_and_refuses_garbage() {
        let f: Vec<u8> = (0..10).flat_map(|i| (i as f32).to_le_bytes()).collect();
        assert_eq!(decode(&wav(3, 32, 1, &f), 4).unwrap().frames(), 4);
        assert!(decode(b"RIFF", usize::MAX).is_err());
        assert!(decode(&wav(2, 4, 1, &[0]), usize::MAX).is_err());
    }
}
