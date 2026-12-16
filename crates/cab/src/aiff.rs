//! AIFF and AIFF-C, read whole: the `COMM` chunk's channels, length,
//! depth and rate (an 80-bit float), the `SSND` chunk's frames. PCM of
//! 8 to 32 bits (big-endian; AIFF-C `sowt` little-endian) and AIFF-C
//! 32/64-bit float. Compressed AIFF-C is refused.

/// A file's rate and its channels.
pub struct Audio {
    pub rate: f32,
    pub channels: Vec<Vec<f32>>,
}

/// How the sample words are stored.
#[derive(Copy, Clone)]
enum Encoding {
    Pcm { bytes: usize, little: bool },
    Float { bytes: usize },
}

fn be_u16(b: &[u8]) -> u16 {
    u16::from_be_bytes([b[0], b[1]])
}

fn be_u32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

/// IEEE 754 80-bit extended (the `COMM` rate), as `f64`.
fn extended(b: &[u8]) -> f64 {
    let exponent = i32::from(be_u16(&b[0..2]) & 0x7FFF);
    let sign = if b[0] & 0x80 != 0 { -1.0 } else { 1.0 };
    let mantissa = u64::from_be_bytes([b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9]]);
    if exponent == 0 && mantissa == 0 {
        return 0.0;
    }
    sign * mantissa as f64 * 2f64.powi(exponent - 16_383 - 63)
}

/// Whether `bytes` start like an AIFF or AIFF-C file.
pub fn is_aiff(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && &bytes[0..4] == b"FORM" && (&bytes[8..12] == b"AIFF" || &bytes[8..12] == b"AIFC")
}

pub fn decode(bytes: &[u8]) -> Result<Audio, String> {
    if !is_aiff(bytes) {
        return Err("not an AIFF file".into());
    }
    let compressed_form = &bytes[8..12] == b"AIFC";
    let mut at = 12;
    let mut comm: Option<(usize, usize, Encoding, f64)> = None;
    let mut sound: Option<&[u8]> = None;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let len = be_u32(&bytes[at + 4..at + 8]) as usize;
        let body = &bytes[at + 8..(at + 8 + len).min(bytes.len())];
        match id {
            b"COMM" if body.len() >= 18 => {
                let channels = usize::from(be_u16(&body[0..2]));
                let frames = be_u32(&body[2..6]) as usize;
                let bits = usize::from(be_u16(&body[6..8]));
                let rate = extended(&body[8..18]);
                let kind = if compressed_form && body.len() >= 22 { &body[18..22] } else { b"NONE" };
                let encoding = match kind {
                    b"NONE" | b"twos" if (8..=32).contains(&bits) => Encoding::Pcm { bytes: bits.div_ceil(8), little: false },
                    b"sowt" if (8..=32).contains(&bits) => Encoding::Pcm { bytes: bits.div_ceil(8), little: true },
                    b"fl32" | b"FL32" => Encoding::Float { bytes: 4 },
                    b"fl64" | b"FL64" => Encoding::Float { bytes: 8 },
                    other => {
                        return Err(format!(
                            "unsupported AIFF-C encoding '{}' ({bits} bits)",
                            String::from_utf8_lossy(other)
                        ))
                    }
                };
                comm = Some((channels, frames, encoding, rate));
            }
            b"SSND" if body.len() >= 8 => {
                let offset = be_u32(&body[0..4]) as usize;
                sound = body.get(8 + offset..);
            }
            _ => {}
        }
        // Chunks are padded to an even length.
        at += 8 + len + (len & 1);
    }
    let (channels, frames, encoding, rate) = comm.ok_or("no COMM chunk")?;
    let data = sound.ok_or("no SSND chunk")?;
    if channels == 0 {
        return Err("no channels".into());
    }
    if !(1.0..=1.0e6).contains(&rate) {
        return Err(format!("sample rate {rate} out of range"));
    }
    let width = match encoding {
        Encoding::Pcm { bytes, .. } | Encoding::Float { bytes } => bytes,
    };
    let frames = frames.min(data.len() / (width * channels));
    let mut out = vec![Vec::with_capacity(frames); channels];
    for frame in data.chunks_exact(width * channels).take(frames) {
        for (channel, word) in out.iter_mut().zip(frame.chunks_exact(width)) {
            channel.push(sample(word, encoding));
        }
    }
    Ok(Audio { rate: rate as f32, channels: out })
}

fn sample(word: &[u8], encoding: Encoding) -> f32 {
    match encoding {
        Encoding::Pcm { bytes, little } => {
            let mut v: i64 = 0;
            for k in 0..bytes {
                let b = if little { word[bytes - 1 - k] } else { word[k] };
                v = (v << 8) | i64::from(b);
            }
            let bits = 8 * bytes as u32;
            // Sign-extend from the word's width.
            let v = (v << (64 - bits)) >> (64 - bits);
            (v as f64 / (1i64 << (bits - 1)) as f64) as f32
        }
        Encoding::Float { bytes: 4 } => f32::from_be_bytes([word[0], word[1], word[2], word[3]]),
        Encoding::Float { .. } => {
            f64::from_be_bytes([word[0], word[1], word[2], word[3], word[4], word[5], word[6], word[7]]) as f32
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// 80-bit extended of a positive whole rate.
    fn extended_of(rate: u32) -> [u8; 10] {
        let exponent = 31 - rate.leading_zeros();
        let mantissa = u64::from(rate) << (63 - exponent);
        let mut out = [0u8; 10];
        out[0..2].copy_from_slice(&((16_383 + exponent) as u16).to_be_bytes());
        out[2..10].copy_from_slice(&mantissa.to_be_bytes());
        out
    }

    /// An AIFF (or AIFF-C `kind`) file of 16-bit `frames`, one channel.
    pub(crate) fn aiff16(rate: u32, frames: &[i16], kind: Option<&[u8; 4]>) -> Vec<u8> {
        let mut comm = Vec::new();
        comm.extend_from_slice(&1u16.to_be_bytes());
        comm.extend_from_slice(&(frames.len() as u32).to_be_bytes());
        comm.extend_from_slice(&16u16.to_be_bytes());
        comm.extend_from_slice(&extended_of(rate));
        if let Some(k) = kind {
            comm.extend_from_slice(k);
            comm.extend_from_slice(&[0, 0]);
        }
        let little = kind == Some(b"sowt");
        let mut ssnd = vec![0u8; 8];
        for s in frames {
            ssnd.extend_from_slice(&if little { s.to_le_bytes() } else { s.to_be_bytes() });
        }
        let mut body = Vec::new();
        body.extend_from_slice(if kind.is_some() { b"AIFC" } else { b"AIFF" });
        for (id, chunk) in [(b"COMM", &comm), (b"SSND", &ssnd)] {
            body.extend_from_slice(id);
            body.extend_from_slice(&(chunk.len() as u32).to_be_bytes());
            body.extend_from_slice(chunk);
            if chunk.len() % 2 == 1 {
                body.push(0);
            }
        }
        let mut out = b"FORM".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn aiff_and_aifc_sowt_read_the_same_samples_and_rate() {
        for kind in [None, Some(b"sowt"), Some(b"NONE")] {
            let audio = decode(&aiff16(44_100, &[0, 16_384, -32_768, 32_767], kind)).unwrap();
            assert_eq!(audio.rate, 44_100.0);
            assert_eq!(audio.channels.len(), 1);
            let want = [0.0, 0.5, -1.0, 32_767.0 / 32_768.0];
            for (got, want) in audio.channels[0].iter().zip(want) {
                assert!((got - want).abs() < 1e-6, "{got} vs {want}");
            }
        }
    }

    #[test]
    fn compressed_aifc_and_other_files_are_refused() {
        assert!(decode(&aiff16(48_000, &[1, 2], Some(b"ulaw"))).is_err());
        assert!(decode(b"RIFF....WAVEfmt ").is_err());
        assert!(!is_aiff(b"FORM"));
    }
}
