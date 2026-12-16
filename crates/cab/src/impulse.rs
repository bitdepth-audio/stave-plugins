//! An impulse response as the CAB plays it: decoded (WAV, AIFF), one
//! channel, cut at [`MAX_SECONDS`], and measured — the gain that makes
//! every response equally loud, and the curve the face draws.
//!
//! Loudness: the gain that brings the response's power gain, weighted
//! by what Anvil feeds it (the head's long-term spectrum, [`HEAD_DB`])
//! and by how loudness is measured (ITU-R BS.1770's K-weighting, the
//! LUFS curve), to 0 dB. A unit impulse measures exactly 0 dB, so
//! switching responses, or the cab on and off, moves the loudness of
//! Anvil's own output by the response's tone alone.

use std::path::Path;

use stave::dsp::units::SampleRate;
use stave::dsp::ImpulseResponse;

use super::aiff;

/// The longest response kept; the rest is cut with a short fade (a
/// cabinet's response is over in a few hundred ms; a room's is not a cab).
pub const MAX_SECONDS: f32 = 2.0;
/// A file larger than this is refused unread.
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// The fade over a cut response's last samples.
const CUT_FADE_SECONDS: f32 = 0.01;
/// The response is trimmed after its last sample above this, re its peak.
const TAIL_FLOOR_DB: f32 = -100.0;
/// How much of the response the loudness and the curve measure: a
/// cabinet's energy is all in it, and it bounds the measuring cost.
const MEASURE_SECONDS: f32 = 0.25;

/// Frequencies the face's curve is drawn at: log-spaced over this span.
pub const CURVE_LOW_HZ: f32 = 30.0;
pub const CURVE_HIGH_HZ: f32 = 18_000.0;
pub const CURVE_POINTS: usize = 96;

/// The `i`th of the curve's frequencies.
pub fn curve_frequency(i: usize) -> f32 {
    let t = i as f32 / (CURVE_POINTS - 1) as f32;
    CURVE_LOW_HZ * (CURVE_HIGH_HZ / CURVE_LOW_HZ).powf(t)
}

/// One response, at the rate it was recorded at.
#[derive(Clone, Debug, PartialEq)]
pub struct Impulse {
    /// What the face calls it (a file's name without its extension).
    pub name: String,
    pub samples: Vec<f32>,
    pub rate: f32,
    /// The file ran past [`MAX_SECONDS`] and was cut.
    pub cut: bool,
}

/// The name a file shows under: its stem.
pub fn display_name(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .map_or_else(|| "IR".to_string(), str::to_string)
}

/// Read and condition the response in `path` (WAV or AIFF).
pub fn read(path: &Path) -> Result<Impulse, String> {
    let name = display_name(path);
    let size = std::fs::metadata(path).map_err(|e| format!("{name}: {e}"))?.len();
    if size > MAX_FILE_BYTES {
        return Err(format!("{name}: {size} bytes is too large for an impulse response"));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{name}: {e}"))?;
    decode(&bytes, &name)
}

/// Decode and condition a WAV or AIFF file's bytes.
pub fn decode(bytes: &[u8], name: &str) -> Result<Impulse, String> {
    let (rate, channels) = if aiff::is_aiff(bytes) {
        let audio = aiff::decode(bytes).map_err(|e| format!("{name}: {e}"))?;
        (audio.rate, audio.channels)
    } else {
        let audio = stave_wav::read(&mut std::io::Cursor::new(bytes)).map_err(|e| format!("{name}: {e}"))?;
        (audio.sample_rate as f32, audio.channels)
    };
    // A stereo file's left channel: a blend of two mics would comb.
    let first = channels.into_iter().next().ok_or_else(|| format!("{name}: no channels"))?;
    Impulse::conditioned(name, first, rate)
}

impl Impulse {
    /// `samples` at `rate`, validated, trimmed and cut.
    pub fn conditioned(name: &str, mut samples: Vec<f32>, rate: f32) -> Result<Self, String> {
        if !(8_000.0..=768_000.0).contains(&rate) {
            return Err(format!("{name}: sample rate {rate} Hz is out of range"));
        }
        if samples.iter().any(|s| !s.is_finite()) {
            return Err(format!("{name}: the file holds non-finite samples"));
        }
        let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        if peak <= 1e-9 {
            return Err(format!("{name}: silent response"));
        }
        let floor = peak * 10f32.powf(TAIL_FLOOR_DB / 20.0);
        let end = samples.iter().rposition(|s| s.abs() > floor).map_or(1, |i| i + 1);
        samples.truncate(end);
        let cap = (MAX_SECONDS * rate) as usize;
        let cut = samples.len() > cap;
        if cut {
            samples.truncate(cap);
            let fade = ((CUT_FADE_SECONDS * rate) as usize).clamp(1, cap);
            let n = samples.len();
            for (k, s) in samples[n - fade..].iter_mut().enumerate() {
                *s *= 1.0 - (k + 1) as f32 / fade as f32;
            }
        }
        Ok(Impulse { name: name.to_string(), samples, rate, cut })
    }

    /// A unit impulse: the head as it is (USER with no file).
    pub fn unit() -> Self {
        Impulse { name: "NO FILE".into(), samples: vec![1.0], rate: 48_000.0, cut: false }
    }

    /// The samples the measurements read.
    fn measured(&self) -> &[f32] {
        let n = ((MEASURE_SECONDS * self.rate) as usize).min(self.samples.len());
        &self.samples[..n]
    }

    /// The power gain `|H(f)|²` at `hz`.
    fn power_at(&self, hz: f32) -> f64 {
        power_at(self.measured(), self.rate, hz)
    }

    /// The gain that makes this response as loud as a unit impulse (see
    /// the module doc): three points a third-octave band.
    pub fn loudness_gain(&self) -> f32 {
        let (mut weighted, mut weights) = (0.0f64, 0.0f64);
        for (band, head_db) in HEAD_DB.iter().enumerate() {
            for k in [-1.0, 0.0, 1.0] {
                let hz = 40.0 * 2f64.powf((band as f64 + k / 3.0) / 3.0);
                // Each point stands for a ninth of an octave: its share
                // of the band's power, through the K curve.
                let w = 10f64.powf(head_db / 10.0) * k_weighting(hz).powi(2);
                weighted += w * self.power_at(hz as f32);
                weights += w;
            }
        }
        let mean = weighted / weights;
        if mean <= 1e-24 {
            return 1.0;
        }
        (1.0 / mean.sqrt()) as f32
    }

    /// The level-matched response in dB at each of [`curve_frequency`],
    /// smoothed over a sixth of an octave.
    pub fn curve(&self, gain: f32) -> Vec<f32> {
        let g2 = f64::from(gain) * f64::from(gain);
        (0..CURVE_POINTS)
            .map(|i| {
                let fc = curve_frequency(i);
                let power: f64 = (-2..=2)
                    .map(|k| self.power_at(fc * 2f32.powf(k as f32 / 24.0)))
                    .sum::<f64>()
                    / 5.0;
                (10.0 * (power * g2).max(1e-12).log10()) as f32
            })
            .collect()
    }

    /// The response for the cab's two lanes (the same response on each),
    /// scaled by `gain`, marked with its rate (the convolver resamples it
    /// to the rate it is prepared at).
    pub fn response(&self, gain: f32) -> ImpulseResponse {
        let scaled: Vec<f32> = self.samples.iter().map(|s| s * gain).collect();
        ImpulseResponse::stereo(&scaled, &scaled).recorded_at(SampleRate::new(self.rate))
    }
}

/// What Anvil feeds the cab: the head's long-term power per third-octave
/// band from 40 Hz to 10 kHz, dB re the loudest (defaults, CAB off, a
/// drop-B chug riff from Alnico, smoothed over three bands). A low-tuned
/// metal guitar's energy is in its fundamentals, so this is where a
/// cabinet's low end decides how loud it sounds.
pub const HEAD_DB: [f64; 25] = [
    -9.4, -0.3, 0.0, -0.1, -3.1, -3.6, -2.5, -4.7, -3.9, -3.4, -3.9, -4.9, -9.6, -11.2, -9.9, -7.8, -5.6, -4.5, -4.5, -5.4,
    -7.1, -9.2, -12.2, -15.3, -18.9,
];

/// ITU-R BS.1770's K-weighting (its high shelf and its high-pass), as an
/// amplitude gain, analog prototypes of its two biquads.
pub fn k_weighting(hz: f64) -> f64 {
    // Stage 1: +4 dB high shelf at 1681.97 Hz, Q 0.7072 (RBJ form:
    // A·(A s² + (√A/Q) s + 1) / (s² + (√A/Q) s + A), A = 10^(dB/40)).
    let (a, f0, q) = (10f64.powf(3.999_843_853_973_347 / 40.0), 1_681.974_450_955_533, 0.707_175_236_955_419_6);
    let r = hz / f0;
    let k = a.sqrt() / q * r;
    let (num_re, num_im) = (a * (1.0 - a * r * r), a * k);
    let (den_re, den_im) = (a - r * r, k);
    let shelf = ((num_re * num_re + num_im * num_im) / (den_re * den_re + den_im * den_im)).sqrt();
    // Stage 2: 2nd-order high-pass at 38.135 Hz, Q 0.5003.
    let (fh, qh) = (38.135_470_876_024_44, 0.500_327_037_323_877_3);
    let rh = hz / fh;
    let hp = rh * rh / ((1.0 - rh * rh).powi(2) + (rh / qh).powi(2)).sqrt();
    shelf * hp
}

/// `|Σ h[n]·e^{-iωn}|²` at `hz`, by a rotating phasor in f64.
fn power_at(h: &[f32], rate: f32, hz: f32) -> f64 {
    let w = core::f64::consts::TAU * f64::from(hz) / f64::from(rate);
    let (step_re, step_im) = (w.cos(), -w.sin());
    let (mut re, mut im) = (1.0f64, 0.0f64);
    let (mut sum_re, mut sum_im) = (0.0f64, 0.0f64);
    for &x in h {
        sum_re += f64::from(x) * re;
        sum_im += f64::from(x) * im;
        let next_re = re * step_re - im * step_im;
        im = re * step_im + im * step_re;
        re = next_re;
    }
    sum_re * sum_re + sum_im * sum_im
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn k_weighting_is_the_bs1770_curve() {
        let db = |hz: f64| 20.0 * k_weighting(hz).log10();
        // BS.1770's response: the high-pass's -3 dB region, flat mids,
        // +4 dB at the top.
        assert!(db(20.0) < -10.0, "{}", db(20.0));
        assert!(db(500.0).abs() < 0.3, "{}", db(500.0));
        assert!((db(10_000.0) - 4.0).abs() < 0.3, "{}", db(10_000.0));
    }

    #[test]
    fn a_unit_impulse_is_already_at_reference_loudness_and_flat() {
        let ir = Impulse::conditioned("unit", vec![1.0], 48_000.0).unwrap();
        assert!((ir.loudness_gain() - 1.0).abs() < 1e-6);
        assert!(ir.curve(1.0).iter().all(|db| db.abs() < 1e-4));
    }

    #[test]
    fn loudness_matching_cancels_a_level_difference() {
        let quiet = Impulse::conditioned("q", vec![0.1, 0.05, 0.02], 48_000.0).unwrap();
        let loud = Impulse::conditioned("l", vec![0.8, 0.4, 0.16], 48_000.0).unwrap();
        let (gq, gl) = (quiet.loudness_gain(), loud.loudness_gain());
        assert!((gq * 0.1 - gl * 0.8).abs() < 1e-5, "{gq} {gl}");
    }

    #[test]
    fn the_tail_is_trimmed_and_a_long_file_is_cut_and_faded() {
        let mut samples = vec![0.0f32; 48_000 * 3];
        samples[0] = 1.0;
        samples[100] = 0.5;
        let short = Impulse::conditioned("s", samples.clone(), 48_000.0).unwrap();
        assert_eq!(short.samples.len(), 101, "trailing silence trimmed");
        assert!(!short.cut);
        samples.iter_mut().skip(1).for_each(|s| *s = 0.01);
        let long = Impulse::conditioned("l", samples, 48_000.0).unwrap();
        assert!(long.cut);
        assert_eq!(long.samples.len(), (MAX_SECONDS * 48_000.0) as usize);
        assert_eq!(*long.samples.last().unwrap(), 0.0, "faded to zero");
    }

    #[test]
    fn silent_non_finite_and_absurd_rates_are_refused() {
        assert!(Impulse::conditioned("z", vec![0.0; 64], 48_000.0).is_err());
        assert!(Impulse::conditioned("n", vec![f32::NAN, 1.0], 48_000.0).is_err());
        assert!(Impulse::conditioned("r", vec![1.0], 100.0).is_err());
    }

    #[test]
    fn wav_and_aiff_decode_to_the_same_response() {
        let frames: Vec<i16> = vec![16_384, -8_192, 4_096, 0];
        let floats: Vec<f32> = frames.iter().map(|&s| f32::from(s) / 32_768.0).collect();
        let mut wav = Vec::new();
        stave_wav::write(&mut wav, 44_100, stave_wav::Sample::I16, std::slice::from_ref(&floats)).unwrap();
        let a = decode(&wav, "w").unwrap();
        let b = decode(&aiff::tests::aiff16(44_100, &frames, None), "a").unwrap();
        assert_eq!(a.rate, 44_100.0);
        assert_eq!(a.samples, b.samples);
        assert_eq!(a.samples, floats[..3].to_vec(), "the trailing zero is trimmed");
        assert!(decode(b"not audio", "x").is_err());
    }
}
