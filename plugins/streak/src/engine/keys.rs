//! `Analyzer` — what every grain is measured by, accumulated as the
//! audio arrives so a grain's keys cost nothing when it completes.
//!
//! A grain is two hop-long SEGMENTS (grains overlap by half), and every
//! measurement here is a SUM over samples, so a segment's sums are kept
//! once and a grain's are its two segments' added — the analysis runs
//! each sample exactly once whatever the overlap.
//!
//! * LOUD — energy: Σx².
//! * BRIGHT — the RMS frequency, √(spectral second moment): the first
//!   difference's energy over the signal's is 4·sin²(πf/fs) for a tone
//!   at f, so `f = fs/π · asin(√ratio / 2)` (exact for a sinusoid; the
//!   power-weighted mean of 4·sin²(πf/fs) for a mixture).
//! * PITCH, NOISE — YIN on a ≤12.8 kHz decimation of the mono sum: the
//!   difference function d(τ) is a sum too, accumulated per segment;
//!   the cumulative-mean-normalised minimum gives the period (PITCH)
//!   and the aperiodicity (NOISE: 0 a clean tone, 1 noise). Zero
//!   crossings were rejected for NOISE: by Rice's formula a Gaussian
//!   noise crosses zero at twice its RMS frequency, exactly as a tone
//!   does — the zero-crossing rate is BRIGHT again, not noisiness.

use stave::prelude::*;

/// The decimated analysis rate's ceiling (Hz).
const ANALYSIS_MAX_HZ: f32 = 12_800.0;
/// YIN's search range.
const PITCH_LO_HZ: f32 = 50.0;
const PITCH_HI_HZ: f32 = 1_000.0;
/// The most lags d(τ) holds: the analysis rate over the lowest pitch.
pub const MAX_LAG: usize = (ANALYSIS_MAX_HZ / PITCH_LO_HZ) as usize;
/// YIN's absolute threshold on the normalised difference.
const YIN_THRESHOLD: f32 = 0.15;
/// The key scales, 0..1: LOUD over −60..0 dBFS, BRIGHT over 50 Hz..
/// 20 kHz (log), PITCH over 50 Hz..1 kHz (log).
const LOUD_FLOOR_DB: f32 = -60.0;
const BRIGHT_LO_HZ: f32 = 50.0;
const BRIGHT_HI_HZ: f32 = 20_000.0;
/// Below this mean power a grain is silence: every key 0, NOISE 1.
const SILENCE: f32 = 1e-10;

/// A grain's four keys (indexed by the `Key` enum: LOUD, BRIGHT, PITCH,
/// NOISE), each on its own 0..1 scale, and its pitch in Hz for glue.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GrainKeys {
    pub keys: [f32; 4],
    pub f0: f32,
}

impl GrainKeys {
    /// The key used to sort/mask by (`which` = the `Key` index).
    #[inline]
    pub fn key(&self, which: usize) -> f32 {
        self.keys[which]
    }
    /// True when the grain has a clear pitch (glue moves only these).
    #[inline]
    pub fn pitched(&self) -> bool {
        self.keys[3] < 0.35 && self.f0 > 0.0
    }
}

/// One segment's sums.
#[derive(Clone, Copy)]
struct Sums {
    energy: f32,
    diff: f32,
    n: u32,
}

impl Sums {
    const ZERO: Sums = Sums { energy: 0.0, diff: 0.0, n: 0 };
}

/// The running analysis. Feed it every mono sample with [`push`]; at
/// each segment boundary call [`close_segment`], which returns the keys
/// of the grain that ended there (the previous segment + this one).
pub struct Analyzer {
    sample_rate: f32,
    /// Decimation factor to the analysis rate, and its phase.
    factor: u32,
    phase: u32,
    analysis_hz: f32,
    /// Lags searched: [lag_lo, lag_hi].
    lag_lo: usize,
    lag_hi: usize,
    /// Anti-alias for the decimation: two SVF low-passes (4th order
    /// Butterworth).
    aa: [Svf; 2],
    last: f32,
    cur: Sums,
    prev: Sums,
    /// d(τ) of the segment in progress and of the one before.
    d_cur: [f32; MAX_LAG + 1],
    d_prev: [f32; MAX_LAG + 1],
    /// The decimated history YIN differences against (a ring).
    hist: [f32; 2 * MAX_LAG],
    hist_pos: usize,
}

impl Analyzer {
    pub fn new() -> Self {
        Self {
            sample_rate: 48_000.0,
            factor: 4,
            phase: 0,
            analysis_hz: 12_000.0,
            lag_lo: 12,
            lag_hi: 240,
            aa: [Svf::new(hz(4_800.0), 0.541_196_1), Svf::new(hz(4_800.0), 1.306_563)],
            last: 0.0,
            cur: Sums::ZERO,
            prev: Sums::ZERO,
            d_cur: [0.0; MAX_LAG + 1],
            d_prev: [0.0; MAX_LAG + 1],
            hist: [0.0; 2 * MAX_LAG],
            hist_pos: 0,
        }
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        self.factor = (sample_rate / ANALYSIS_MAX_HZ).ceil().max(1.0) as u32;
        self.analysis_hz = sample_rate / self.factor as f32;
        self.lag_lo = ((self.analysis_hz / PITCH_HI_HZ).floor() as usize).max(2);
        self.lag_hi = ((self.analysis_hz / PITCH_LO_HZ).ceil() as usize).min(MAX_LAG);
        let cutoff = 0.4 * self.analysis_hz;
        self.aa = [Svf::new(hz(cutoff), 0.541_196_1), Svf::new(hz(cutoff), 1.306_563)];
        for f in &mut self.aa {
            f.prepare(sample_rate);
        }
        self.reset();
    }

    pub fn reset(&mut self) {
        for f in &mut self.aa {
            f.reset();
        }
        self.phase = 0;
        self.last = 0.0;
        self.cur = Sums::ZERO;
        self.prev = Sums::ZERO;
        self.d_cur.fill(0.0);
        self.d_prev.fill(0.0);
        self.hist.fill(0.0);
        self.hist_pos = 0;
    }

    /// One mono sample into the segment in progress.
    #[inline]
    pub fn push(&mut self, x: f32) {
        let dx = x - self.last;
        self.last = x;
        self.cur.energy += x * x;
        self.cur.diff += dx * dx;
        self.cur.n += 1;

        let y = self.aa[0].taps(x).lp;
        let y = self.aa[1].taps(y).lp;
        self.phase += 1;
        if self.phase < self.factor {
            return;
        }
        self.phase = 0;
        // d(τ) += (y − y[n−τ])² for every lag; the history is a ring
        // written twice (at p and p + MAX_LAG) so the lags read one
        // contiguous run.
        let p = self.hist_pos;
        let hi = self.lag_hi;
        let base = p + MAX_LAG;
        for tau in 1..=hi {
            let e = y - self.hist[base - tau];
            self.d_cur[tau] += e * e;
        }
        self.hist[p] = y;
        self.hist[p + MAX_LAG] = y;
        self.hist_pos = if p + 1 == MAX_LAG { 0 } else { p + 1 };
    }

    /// End the segment in progress. Returns the keys of the grain made
    /// of the previous segment and this one (meaningful from the second
    /// segment of a window on; the caller knows which).
    pub fn close_segment(&mut self) -> GrainKeys {
        let energy = self.prev.energy + self.cur.energy;
        let diff = self.prev.diff + self.cur.diff;
        let n = (self.prev.n + self.cur.n).max(1) as f32;
        let mut d = [0.0f32; MAX_LAG + 1];
        for tau in 1..=self.lag_hi {
            d[tau] = self.d_prev[tau] + self.d_cur[tau];
        }
        self.prev = self.cur;
        self.cur = Sums::ZERO;
        self.d_prev = self.d_cur;
        self.d_cur.fill(0.0);
        self.keys(energy, diff, n, &d)
    }

    /// Forget the previous segment: the next grain starts a new window.
    pub fn start_window(&mut self) {
        self.prev = Sums::ZERO;
        self.cur = Sums::ZERO;
        self.d_prev.fill(0.0);
        self.d_cur.fill(0.0);
    }

    fn keys(&self, energy: f32, diff: f32, n: f32, d: &[f32; MAX_LAG + 1]) -> GrainKeys {
        let power = energy / n;
        if power < SILENCE {
            return GrainKeys { keys: [0.0, 0.0, 0.0, 1.0], f0: 0.0 };
        }
        let loud = ((10.0 * power.log10() - LOUD_FLOOR_DB) / -LOUD_FLOOR_DB).clamp(0.0, 1.0);
        let ratio = (diff / energy).max(0.0);
        let f_rms = self.sample_rate / core::f32::consts::PI * (ratio.sqrt() * 0.5).min(1.0).asin();
        let bright = ((f_rms.max(BRIGHT_LO_HZ) / BRIGHT_LO_HZ).log2() / (BRIGHT_HI_HZ / BRIGHT_LO_HZ).log2()).clamp(0.0, 1.0);
        let (f0, aperiodicity) = self.yin(d);
        let pitch = if f0 > 0.0 {
            ((f0 / PITCH_LO_HZ).log2() / (PITCH_HI_HZ / PITCH_LO_HZ).log2()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        GrainKeys { keys: [loud, bright, pitch, aperiodicity.clamp(0.0, 1.0)], f0 }
    }

    /// YIN over a grain's d(τ): (f0 in Hz, aperiodicity).
    fn yin(&self, d: &[f32; MAX_LAG + 1]) -> (f32, f32) {
        let (lo, hi) = (self.lag_lo, self.lag_hi);
        let mut cmnd = [1.0f32; MAX_LAG + 1];
        let mut cum = 0.0f32;
        for tau in 1..=hi {
            cum += d[tau];
            cmnd[tau] = if cum > 0.0 { d[tau] * tau as f32 / cum } else { 1.0 };
        }
        // The first dip under the threshold, walked down to its floor;
        // else the deepest dip in range.
        let mut best = 0usize;
        let mut tau = lo;
        while tau <= hi {
            if cmnd[tau] < YIN_THRESHOLD {
                while tau < hi && cmnd[tau + 1] < cmnd[tau] {
                    tau += 1;
                }
                best = tau;
                break;
            }
            tau += 1;
        }
        if best == 0 {
            best = lo;
            for t in lo..=hi {
                if cmnd[t] < cmnd[best] {
                    best = t;
                }
            }
        }
        let a = cmnd[best];
        // Parabolic refinement of the period.
        let period = if best > lo && best < hi {
            let (y0, y1, y2) = (cmnd[best - 1], cmnd[best], cmnd[best + 1]);
            let den = y0 - 2.0 * y1 + y2;
            if den.abs() > 1e-12 {
                best as f32 + (0.5 * (y0 - y2) / den).clamp(-0.5, 0.5)
            } else {
                best as f32
            }
        } else {
            best as f32
        };
        (self.analysis_hz / period, a)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure(sr: f32, mut f: impl FnMut(usize) -> f32, seg: usize) -> GrainKeys {
        let mut a = Analyzer::new();
        a.prepare(sr);
        let mut k = GrainKeys::default();
        // Three segments: the keys of the grain made of the last two.
        for s in 0..3 {
            for i in 0..seg {
                a.push(f(s * seg + i));
            }
            k = a.close_segment();
        }
        k
    }

    #[test]
    fn a_tone_measures_its_own_pitch_and_brightness() {
        for (sr, hz) in [(48_000.0f32, 220.0f32), (44_100.0, 440.0), (96_000.0, 110.0)] {
            let k = measure(sr, |n| 0.5 * (core::f32::consts::TAU * hz * n as f32 / sr).sin(), (0.03 * sr) as usize);
            assert!((k.f0 / hz - 1.0).abs() < 0.01, "{sr} Hz: f0 {} for {hz}", k.f0);
            assert!(k.keys[3] < 0.05, "a sine is periodic: {}", k.keys[3]);
            // BRIGHT of a sine is its frequency on the log scale.
            let expect = (hz / BRIGHT_LO_HZ).log2() / (BRIGHT_HI_HZ / BRIGHT_LO_HZ).log2();
            assert!((k.keys[1] - expect).abs() < 0.01, "bright {} vs {expect}", k.keys[1]);
            // 0.5 amplitude = −9.03 dBFS RMS.
            assert!((k.keys[0] - (60.0 - 9.03) / 60.0).abs() < 0.005, "loud {}", k.keys[0]);
        }
    }

    #[test]
    fn noise_is_aperiodic_and_silence_is_zero() {
        let mut s = 0x1234_5678u32;
        let k = measure(48_000.0, |_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            s as f32 / u32::MAX as f32 - 0.5
        }, 1_440);
        assert!(k.keys[3] > 0.5, "noise aperiodicity {}", k.keys[3]);
        let z = measure(48_000.0, |_| 0.0, 1_440);
        assert_eq!(z.keys, [0.0, 0.0, 0.0, 1.0]);
    }
}
