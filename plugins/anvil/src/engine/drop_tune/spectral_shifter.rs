//! The polyphonic pitch shifter under DROP: a peak-locked phase
//! vocoder that moves each spectral peak, with its whole region, to
//! its shifted frequency (Laroche & Dolson, "New phase-vocoder
//! techniques for pitch-shifting, harmonizing and other exotic
//! effects", WASPAA 1999), on a LOW-LATENCY asymmetric window pair.
//!
//! Why this and not the alternatives (the measurements are the laws
//! below and `frame_size_report`):
//! * a pitch-synchronous (PSOLA/YIN) shifter needs one period — a chord
//!   has none, so it fails exactly where a drop pedal lives;
//! * a two-tap rotating delay shifter is polyphonic but warbles (its
//!   crossfade combs the low strings) and its latency is not fixed;
//! * a symmetric-window phase vocoder resolves a drop-tuned low E only
//!   with ≥2048-sample frames, which is ≥43 ms of latency.
//!
//! The asymmetric pair (Mauler & Martin, "A low delay, variable
//! resolution, perfect reconstruction spectral analysis-synthesis
//! system", 2007): the analysis window is long (N = 2048 at 48 kHz, the
//! frequency resolution a low string needs) but rises slowly and falls
//! in one hop; the synthesis window covers only the last two hops. The
//! delay is the synthesis window, 2·hop = 256 samples (5.3 ms at 48 kHz).
//!
//! Transients: the frame after a pick (the dry onset detector, shared
//! with COLLAPSE) re-seeds the synthesis phases of every bin whose
//! energy jumped from the analysis phases, so the pick's partials line
//! up as they did in the input instead of smearing over the frame (a
//! partial out of nowhere always starts from its analysis phase). The
//! pedal around this (`drop_tune.rs`) also copies each pick's first
//! milliseconds dry, while the long window fills.
//!
//! Measured (`frame_size_report`, −5 st, 0.3 in): N=512 or 1024 lose
//! the 110+165 Hz chord's root (0.001); N=2048 keeps both (0.22/0.28);
//! 4096 buys nothing more. A semitone cluster on the low E (82.4+87.3
//! Hz) beats inside any window this short and comes out ~12 dB down —
//! the known limit.

use stave::dsp::primitives::spectral::{Complex, Fft};

/// Bins whose energy rose this much at an onset are re-seeded (+6 dB).
const TRANSIENT_RISE: f32 = 4.0;
/// Peaks below this fraction of the frame's loudest are not peaks (−80 dB).
const PEAK_FLOOR: f32 = 1e-4;
/// A partial this far over last frame's level (+24 dB) is new.
const NEW_PARTIAL_RISE: f32 = 16.0;
/// Frames re-seeded after an onset (the pick arrives, then fills the window's peak).
const TRANSIENT_FRAMES: u8 = 2;

#[inline]
fn wrap_phase(phase: f32) -> f32 {
    let turns = (phase / core::f32::consts::TAU).round();
    phase - turns * core::f32::consts::TAU
}

#[derive(Clone)]
pub struct SpectralShifter {
    size: usize,
    hop: usize,
    fft: Fft<f32>,
    analysis_window: Vec<f32>,
    /// Zero but for the last two hops; the 1/N folded in.
    synthesis_window: Vec<f32>,
    input: Vec<f32>,
    /// The overlap-add accumulator over the last two hops.
    output: Vec<f32>,
    frame: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    shifted: Vec<Complex<f32>>,
    magnitude: Vec<f32>,
    previous_magnitude: Vec<f32>,
    /// Each bin seen from the synthesis window's centre (`size − hop`,
    /// the only part of a frame that is heard): the spectrum times
    /// [`centre_rotation`](Self::centre_rotation). Its argument is the
    /// bin's phase there; a region turns as a whole by one rotor, so
    /// no bin needs its phase as a number (no arctangent, no sine).
    rotated: Vec<Complex<f32>>,
    previous_rotated: Vec<Complex<f32>>,
    /// `e^{i·2π·(bin·(size − hop) mod size)/size}`: a bin's turn from the
    /// frame's start to the centre.
    centre_rotation: Vec<Complex<f32>>,
    /// The synthesis phase (at the centre) of each peak, by the input
    /// bin it sat on, last frame; `None` = no peak there.
    peak_phase: Vec<Option<f32>>,
    next_peak_phase: Vec<Option<f32>>,
    peaks: Vec<usize>,
    position: usize,
    ratio: f32,
    transient_frames: u8,
}

impl SpectralShifter {
    /// Unallocated; [`prepare`](Self::prepare) plans it for a rate.
    pub fn new() -> Self {
        Self {
            size: 0,
            hop: 0,
            fft: Fft::new(2),
            analysis_window: Vec::new(),
            synthesis_window: Vec::new(),
            input: Vec::new(),
            output: Vec::new(),
            frame: Vec::new(),
            spectrum: Vec::new(),
            shifted: Vec::new(),
            magnitude: Vec::new(),
            previous_magnitude: Vec::new(),
            rotated: Vec::new(),
            previous_rotated: Vec::new(),
            centre_rotation: Vec::new(),
            peak_phase: Vec::new(),
            next_peak_phase: Vec::new(),
            peaks: Vec::new(),
            position: 0,
            ratio: 1.0,
            transient_frames: 0,
        }
    }

    /// The frame for `sample_rate`: 2048 at 48 kHz, scaled with the
    /// rate (so the resolution in Hz and the delay in ms hold), a
    /// sixteenth of it a hop.
    pub fn prepare(&mut self, sample_rate: f32) {
        let size = ((2048.0 * sample_rate / 48_000.0) as usize).next_power_of_two().clamp(64, 1 << 16);
        self.prepare_frame(size, size / 16);
    }

    /// Plan a frame of `size` samples every `hop` (the delay is 2·hop).
    fn prepare_frame(&mut self, size: usize, hop: usize) {
        self.size = size;
        self.hop = hop;
        self.fft = Fft::new(size);
        let bins = size / 2 + 1;
        let long_rise = size - hop;
        self.analysis_window = (0..size)
            .map(|index| {
                if index < long_rise {
                    (0.5 - 0.5 * (core::f64::consts::PI * index as f64 / long_rise as f64).cos()).sqrt()
                } else {
                    let fall = (index - long_rise) as f64 / hop as f64;
                    (0.5 + 0.5 * (core::f64::consts::PI * fall).cos()).sqrt()
                }
            })
            .map(|weight| weight as f32)
            .collect();
        let synthesis_length = 2 * hop;
        let synthesis_start = size - synthesis_length;
        self.synthesis_window = (0..size)
            .map(|index| {
                if index < synthesis_start {
                    return 0.0;
                }
                let offset = (index - synthesis_start) as f64;
                let product = 0.5 - 0.5 * (core::f64::consts::TAU * offset / synthesis_length as f64).cos();
                let analysis = f64::from(self.analysis_window[index]);
                if analysis > 1e-6 { (product / analysis / size as f64) as f32 } else { 0.0 }
            })
            .collect();
        let resize = |buffer: &mut Vec<f32>, length: usize| {
            buffer.clear();
            buffer.resize(length, 0.0);
        };
        resize(&mut self.input, size);
        resize(&mut self.output, synthesis_length);
        resize(&mut self.frame, size);
        for buffer in [&mut self.magnitude, &mut self.previous_magnitude] {
            resize(buffer, bins);
        }
        for buffer in [&mut self.rotated, &mut self.previous_rotated] {
            buffer.clear();
            buffer.resize(bins, Complex::default());
        }
        self.centre_rotation = (0..bins)
            .map(|bin| {
                let turns = ((bin * (size - hop)) % size) as f64 / size as f64;
                let (sine, cosine) = (core::f64::consts::TAU * turns).sin_cos();
                Complex::new(cosine as f32, sine as f32)
            })
            .collect();
        for buffer in [&mut self.peak_phase, &mut self.next_peak_phase] {
            buffer.clear();
            buffer.resize(bins, None);
        }
        self.spectrum.clear();
        self.spectrum.resize(bins, Complex::default());
        self.shifted.clear();
        self.shifted.resize(bins, Complex::default());
        self.peaks.clear();
        self.peaks.reserve(bins);
        self.reset();
    }

    pub fn reset(&mut self) {
        for buffer in [
            &mut self.input,
            &mut self.output,
            &mut self.magnitude,
            &mut self.previous_magnitude,
        ] {
            buffer.fill(0.0);
        }
        self.rotated.fill(Complex::default());
        self.previous_rotated.fill(Complex::default());
        self.peak_phase.fill(None);
        self.position = 0;
        self.transient_frames = 0;
    }

    /// Become a copy of `other`, planned for the same frame, without
    /// allocating (the plan and windows are the same; the history is
    /// copied).
    pub fn copy_state_from(&mut self, other: &Self) {
        debug_assert_eq!((self.size, self.hop), (other.size, other.hop));
        self.input.copy_from_slice(&other.input);
        self.output.copy_from_slice(&other.output);
        self.magnitude.copy_from_slice(&other.magnitude);
        self.previous_magnitude.copy_from_slice(&other.previous_magnitude);
        self.rotated.copy_from_slice(&other.rotated);
        self.previous_rotated.copy_from_slice(&other.previous_rotated);
        self.peak_phase.copy_from_slice(&other.peak_phase);
        self.next_peak_phase.copy_from_slice(&other.next_peak_phase);
        self.position = other.position;
        self.ratio = other.ratio;
        self.transient_frames = other.transient_frames;
    }

    /// The fixed delay, samples: the synthesis window.
    pub fn latency(&self) -> usize {
        2 * self.hop
    }

    /// The pitch ratio applied from the next frame on.
    pub fn set_ratio(&mut self, ratio: f32) {
        self.ratio = ratio;
    }

    /// One sample in, one out, [`latency`](Self::latency) late.
    /// `onset`: a pick was recognised on this sample.
    #[inline]
    pub fn tick(&mut self, input_sample: f32, onset: bool) -> f32 {
        if onset {
            self.transient_frames = TRANSIENT_FRAMES;
        }
        let output_sample = self.output[self.position];
        self.input[self.size - self.hop + self.position] = input_sample;
        self.position += 1;
        if self.position == self.hop {
            self.position = 0;
            self.step();
        }
        output_sample
    }

    fn step(&mut self) {
        let (size, hop) = (self.size, self.hop);
        for ((frame_sample, input_sample), weight) in
            self.frame.iter_mut().zip(&self.input).zip(&self.analysis_window)
        {
            *frame_sample = input_sample * weight;
        }
        self.fft.forward_real(&self.frame, &mut self.spectrum);
        self.shift_spectrum();
        self.fft.inverse_real(&mut self.shifted, &mut self.frame);
        let synthesis_length = 2 * hop;
        self.output.copy_within(hop.., 0);
        self.output[synthesis_length - hop..].fill(0.0);
        let start = size - synthesis_length;
        for ((output_sample, frame_sample), weight) in self
            .output
            .iter_mut()
            .zip(&self.frame[start..])
            .zip(&self.synthesis_window[start..])
        {
            *output_sample += frame_sample * weight;
        }
        self.input.copy_within(hop.., 0);
    }

    /// Peak-locked shift of `spectrum` into `shifted`. Phases are kept
    /// at the synthesis window's centre (`size − hop`), not the frame's
    /// start: the only part of a frame that is heard is there, so a peak
    /// that changes bin between frames stays continuous where it plays.
    fn shift_spectrum(&mut self) {
        let bins = self.spectrum.len();
        let size = self.size as f32;
        let hop = self.hop as f32;
        let bin_radians = core::f32::consts::TAU / size;
        let mut loudest = 0.0f32;
        for bin in 0..bins {
            let value = self.spectrum[bin];
            let magnitude = value.norm();
            self.magnitude[bin] = magnitude;
            self.rotated[bin] = value * self.centre_rotation[bin];
            loudest = loudest.max(magnitude);
        }
        self.peaks.clear();
        let floor = loudest * PEAK_FLOOR;
        for bin in 1..bins - 1 {
            let magnitude = self.magnitude[bin];
            if magnitude > floor
                && magnitude > self.magnitude[bin - 1]
                && magnitude >= self.magnitude[bin + 1]
            {
                self.peaks.push(bin);
            }
        }
        self.shifted.fill(Complex::default());
        self.next_peak_phase.fill(None);
        let transient = self.transient_frames > 0;
        self.transient_frames = self.transient_frames.saturating_sub(1);
        let peak_count = self.peaks.len();
        for peak_index in 0..peak_count {
            let peak = self.peaks[peak_index];
            let region_start = if peak_index == 0 { 0 } else { (self.peaks[peak_index - 1] + peak) / 2 + 1 };
            let region_end = if peak_index + 1 == peak_count { bins } else { (peak + self.peaks[peak_index + 1]) / 2 + 1 };
            // The peak's true frequency from its phase advance over a hop.
            let analysis_phase = self.rotated[peak].arg();
            let expected = bin_radians * peak as f32 * hop;
            let deviation = wrap_phase(analysis_phase - self.previous_rotated[peak].arg() - expected);
            let frequency = bin_radians * peak as f32 + deviation / hop;
            let shifted_frequency = frequency * self.ratio;
            let target = (shifted_frequency / bin_radians).round() as isize;
            let shift = target - peak as isize;
            if target <= 0 || target as usize >= bins {
                continue;
            }
            // The same partial last frame: the nearest peak within two bins.
            let continued = [0isize, -1, 1, -2, 2].iter().find_map(|offset| {
                let bin = peak as isize + offset;
                (bin >= 0 && (bin as usize) < bins).then(|| self.peak_phase[bin as usize]).flatten()
            });
            // A pick re-seeds what it brought in; a partial out of nowhere
            // (last frame's phase there was noise) always starts from its
            // own analysis phase — its advance would be a guess.
            let rise = self.magnitude[peak];
            let previous = self.previous_magnitude[peak];
            let reseed = (transient && rise > TRANSIENT_RISE * previous) || rise > NEW_PARTIAL_RISE * previous;
            let peak_phase = match continued {
                Some(previous) if !reseed => wrap_phase(previous + shifted_frequency * hop),
                _ => analysis_phase,
            };
            self.next_peak_phase[peak] = Some(peak_phase);
            // The region turns with its peak, from the peak's analysis
            // phase to its synthesis phase: one rotor for every bin.
            let (sine, cosine) = (peak_phase - analysis_phase).sin_cos();
            let rotor = Complex::new(cosine, sine);
            for bin in region_start..region_end {
                let destination = bin as isize + shift;
                if destination <= 0 || destination as usize >= bins {
                    continue;
                }
                let destination = destination as usize;
                // Back from the centre to the frame's start, at the new bin.
                let value = self.rotated[bin] * rotor * self.centre_rotation[destination].conj();
                self.shifted[destination].re += value.re;
                self.shifted[destination].im += value.im;
            }
        }
        core::mem::swap(&mut self.peak_phase, &mut self.next_peak_phase);
        core::mem::swap(&mut self.previous_rotated, &mut self.rotated);
        core::mem::swap(&mut self.previous_magnitude, &mut self.magnitude);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    fn shift(input: &[f32], ratio: f32, onsets: &[usize]) -> Vec<f32> {
        shift_with(input, ratio, onsets, 2048, 128)
    }

    fn shift_with(input: &[f32], ratio: f32, onsets: &[usize], size: usize, hop: usize) -> Vec<f32> {
        let mut shifter = SpectralShifter::new();
        shifter.prepare_frame(size, hop);
        shifter.set_ratio(ratio);
        input
            .iter()
            .enumerate()
            .map(|(index, sample)| shifter.tick(*sample, onsets.contains(&index)))
            .collect()
    }

    fn tone(frequencies: &[f32], length: usize) -> Vec<f32> {
        (0..length)
            .map(|index| {
                frequencies
                    .iter()
                    .map(|frequency| (core::f32::consts::TAU * frequency * index as f32 / RATE).sin() * 0.3)
                    .sum()
            })
            .collect()
    }

    /// Magnitude at `frequency` over `signal` (Hann-windowed projection).
    fn magnitude_at(signal: &[f32], frequency: f64) -> f64 {
        let length = signal.len() as f64;
        let (mut real, mut imaginary) = (0.0f64, 0.0f64);
        for (index, sample) in signal.iter().enumerate() {
            let weight = 0.5 - 0.5 * (core::f64::consts::TAU * index as f64 / length).cos();
            let angle = core::f64::consts::TAU * frequency * index as f64 / f64::from(RATE);
            real += f64::from(*sample) * weight * angle.cos();
            imaginary += f64::from(*sample) * weight * angle.sin();
        }
        (real * real + imaginary * imaginary).sqrt() * 4.0 / length
    }

    /// The strongest frequency in `low..high` Hz, to 0.01 Hz (a dense scan).
    fn strongest(signal: &[f32], low: f64, high: f64) -> f64 {
        let mut best = (low, 0.0);
        let mut frequency = low;
        while frequency <= high {
            let magnitude = magnitude_at(signal, frequency);
            if magnitude > best.1 {
                best = (frequency, magnitude);
            }
            frequency += 0.05;
        }
        best.0
    }

    #[test]
    fn the_delay_is_the_synthesis_window() {
        // A 1 kHz burst under a Hann envelope, picked (onset) as it
        // starts; unshifted, its energy centre moves by the delay alone.
        let burst: Vec<f32> = (0..16_384)
            .map(|index| {
                let offset = index as f32 - 6_000.0;
                if !(0.0..960.0).contains(&offset) {
                    return 0.0;
                }
                let envelope = 0.5 - 0.5 * (core::f32::consts::TAU * offset / 960.0).cos();
                (core::f32::consts::TAU * 1_000.0 * index as f32 / RATE).sin() * envelope * 0.5
            })
            .collect();
        let output = shift(&burst, 1.0, &[6_000]);
        let centre = |signal: &[f32]| {
            let (weighted, total) = signal.iter().enumerate().fold((0.0f64, 0.0f64), |(weighted, total), (index, sample)| {
                let energy = f64::from(*sample).powi(2);
                (weighted + energy * index as f64, total + energy)
            });
            weighted / total
        };
        let delay = centre(&output) - centre(&burst);
        eprintln!("measured delay {delay:.1} samples");
        // Within a third of a millisecond: what is left is the shifted
        // spectrum's own ringing after the burst, not delay.
        assert!((delay - 256.0).abs() < 16.0, "measured {delay}, reported 256");
    }

    #[test]
    fn a_tone_lands_five_semitones_down() {
        let output = shift(&tone(&[110.0], 48_000), (-5.0f32 / 12.0).exp2(), &[]);
        let found = strongest(&output[12_000..], 75.0, 90.0);
        let expected = 110.0 * (-5.0f64 / 12.0).exp2();
        eprintln!("110 Hz -5 st: {found:.2} Hz (expected {expected:.2})");
        assert!((found / expected - 1.0).abs() < 0.005, "{found} Hz, expected {expected}");
    }

    #[test]
    fn a_chord_keeps_both_notes() {
        let output = shift(&tone(&[110.0, 165.0], 48_000), (-5.0f32 / 12.0).exp2(), &[]);
        let settled = &output[12_000..];
        let ratio = (-5.0f64 / 12.0).exp2();
        let root = magnitude_at(settled, 110.0 * ratio);
        let fifth = magnitude_at(settled, 165.0 * ratio);
        let old_root = magnitude_at(settled, 110.0);
        let old_fifth = magnitude_at(settled, 165.0);
        eprintln!("chord: root {root:.3} fifth {fifth:.3} leftovers {old_root:.4} {old_fifth:.4}");
        assert!(root > 0.2 && fifth > 0.2, "a partial was lost: {root} {fifth}");
        assert!(old_root < 0.03 && old_fifth < 0.03, "unshifted energy remains");
    }

    #[test]
    fn a_click_stays_where_it_was() {
        // A pick: silence, then a bright burst over a held low tone.
        let mut input = tone(&[82.4], 24_000);
        input[..12_000].fill(0.0);
        for (offset, sample) in input[12_000..12_048].iter_mut().enumerate() {
            *sample += if offset % 2 == 0 { 0.8 } else { -0.8 };
        }
        for ratio_semitones in [-2.0f32, -5.0, -12.0] {
            let output = shift(&input, (ratio_semitones / 12.0).exp2(), &[12_000]);
            let energy = |range: core::ops::Range<usize>| -> f64 {
                output[range].iter().map(|sample| f64::from(*sample).powi(2)).sum()
            };
            let aligned = 12_000 + 256;
            let before = energy(aligned - 1440..aligned - 48);
            let total = energy(aligned - 1440..aligned + 1440);
            eprintln!("click {ratio_semitones} st: {:.1} % of the burst's energy is early", 100.0 * before / total);
            assert!(before < 0.1 * total, "the click smeared ahead of itself ({ratio_semitones} st)");
        }
    }

    /// The frame-size evidence behind 2048/128 (docs/drop.md): per size,
    /// the −5 st tone's error, the chord's weaker partial and the
    /// leftover of a low-E pair (82.4 + 87.3 Hz, a semitone apart).
    #[test]
    #[ignore = "report: prints measurements, asserts nothing"]
    fn frame_size_report() {
        let ratio = (-5.0f32 / 12.0).exp2();
        for (size, hop) in [(512, 128), (1024, 128), (2048, 128), (4096, 128), (2048, 256)] {
            let output = shift_with(&tone(&[110.0], 48_000), ratio, &[], size, hop);
            let found = strongest(&output[12_000..], 75.0, 90.0);
            let error = (found / (110.0 * f64::from(ratio)) - 1.0) * 100.0;
            let chord = shift_with(&tone(&[110.0, 165.0], 48_000), ratio, &[], size, hop);
            let root = magnitude_at(&chord[12_000..], 110.0 * f64::from(ratio));
            let fifth = magnitude_at(&chord[12_000..], 165.0 * f64::from(ratio));
            let pair = shift_with(&tone(&[82.4, 87.3], 48_000), ratio, &[], size, hop);
            let low = magnitude_at(&pair[12_000..], 82.4 * f64::from(ratio));
            let high = magnitude_at(&pair[12_000..], 87.3 * f64::from(ratio));
            eprintln!(
                "N={size:5} hop={hop:3} delay={:4.1} ms  tone err {error:+.2}%  chord {root:.3}/{fifth:.3}  semitone pair {low:.3}/{high:.3} (0.3 each in)",
                2.0 * hop as f32 / 48.0
            );
        }
    }
}
