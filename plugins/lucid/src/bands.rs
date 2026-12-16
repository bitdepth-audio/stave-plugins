//! The band layout and the bell that realizes each band — shared by the
//! engine (analysis, model, filters) and the face (the drawn curve).
//!
//! [`BANDS`] bands evenly spaced on the ERB-rate scale (Glasberg & Moore
//! 1990) from 20 Hz to 20 kHz: 20 Hz – 20 kHz is 40.9 ERB, so a band is
//! about one auditory filter wide. Each band's bell is a TPT
//! state-variable peaking filter (the RBJ cookbook response, symmetric
//! in dB for boost and cut) at the band centre, its bandwidth
//! [`OVERLAP`] times the local band spacing: wide enough that the
//! cascade's sum is smooth between centres (the least-squares design in
//! `engine/solver.rs` then makes it track the target).

use core::f64::consts::PI;

/// The bands.
pub const BANDS: usize = 40;
pub const LOW_HZ: f64 = 20.0;
pub const HIGH_HZ: f64 = 20_000.0;
/// A bell's bandwidth as a multiple of the band spacing. Measured (the
/// solver's design over random smooth ±12 dB targets, 48 kHz): ×1.5
/// leaves 3.6 dB of ripple between centres, ×2 1.8 dB, ×3 0.5 dB.
pub const OVERLAP: f64 = 3.0;

/// ERB-rate (ERB number) of `hz`.
pub fn erb_rate(hz: f64) -> f64 {
    21.4 * (1.0 + 0.00437 * hz).log10()
}

/// The frequency at ERB number `e`.
pub fn erb_hz(e: f64) -> f64 {
    (10f64.powf(e / 21.4) - 1.0) / 0.00437
}

/// The band spacing in ERB.
fn step() -> f64 {
    (erb_rate(HIGH_HZ) - erb_rate(LOW_HZ)) / BANDS as f64
}

/// Band `k`'s centre.
pub fn centre(k: usize) -> f64 {
    erb_hz(erb_rate(LOW_HZ) + (k as f64 + 0.5) * step())
}

/// The lower edge of band `k` (`edge(BANDS)` is the top edge).
pub fn edge(k: usize) -> f64 {
    erb_hz(erb_rate(LOW_HZ) + k as f64 * step())
}

/// Band `k`'s bell Q.
pub fn q(k: usize) -> f64 {
    let oct = |a: usize, b: usize| (centre(b) / centre(a)).log2();
    let spacing = match k {
        0 => oct(0, 1),
        k if k == BANDS - 1 => oct(BANDS - 2, BANDS - 1),
        k => 0.5 * oct(k - 1, k + 1),
    };
    let bw = OVERLAP * spacing;
    let r = 2f64.powf(bw);
    r.sqrt() / (r - 1.0)
}

/// Bark (Traunmüller 1990) of `hz`: the masking model's axis.
pub fn bark(hz: f64) -> f64 {
    26.81 * hz / (1_960.0 + hz) - 0.53
}

/// One TPT SVF stage: `g` the warped centre, `k` the damping, and the
/// mix of input `v0`, band-pass `v1` and low-pass `v2`.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Stage {
    pub g: f64,
    pub k: f64,
    pub m0: f64,
    pub m1: f64,
    pub m2: f64,
}

impl Stage {
    /// A peaking bell at `freq` with `gain` dB and `q`.
    pub fn bell(freq: f64, gain: f64, q: f64, sr: f64) -> Stage {
        let a = 10f64.powf(gain / 40.0);
        let k = 1.0 / (q * a);
        Stage { g: (PI * freq.clamp(1.0, 0.49 * sr) / sr).tan(), k, m0: 1.0, m1: k * (a * a - 1.0), m2: 0.0 }
    }

    /// The stage's gain (dB) at `freq`.
    pub fn db(&self, freq: f64, sr: f64) -> f64 {
        let t = (PI * freq.min(0.4999 * sr) / sr).tan() / self.g;
        let re_den = 1.0 - t * t;
        let im_den = t * self.k;
        let re_num = self.m0 * re_den + self.m2;
        let im_num = t * (self.m0 * self.k + self.m1);
        10.0 * ((re_num * re_num + im_num * im_num) / (re_den * re_den + im_den * im_den)).max(1e-30).log10()
    }
}

/// The whole cascade's gain (dB) at `freq` with band gains `gains`.
pub fn response(gains: &[f32], freq: f64, sr: f64) -> f64 {
    gains.iter().enumerate().map(|(k, g)| if *g == 0.0 { 0.0 } else { Stage::bell(centre(k), f64::from(*g), q(k), sr).db(freq, sr) }).sum()
}

// ------------------------------------------------- equal loudness

/// ISO 226:2003's parameter table: frequency, αf, Lu, Tf.
const ISO226: [(f64, f64, f64, f64); 29] = [
    (20.0, 0.532, -31.6, 78.5),
    (25.0, 0.506, -27.2, 68.7),
    (31.5, 0.480, -23.0, 59.5),
    (40.0, 0.455, -19.1, 51.1),
    (50.0, 0.432, -15.9, 44.0),
    (63.0, 0.409, -13.0, 37.5),
    (80.0, 0.387, -10.3, 31.5),
    (100.0, 0.367, -8.1, 26.5),
    (125.0, 0.349, -6.2, 22.1),
    (160.0, 0.330, -4.5, 17.9),
    (200.0, 0.315, -3.1, 14.4),
    (250.0, 0.301, -2.0, 11.4),
    (315.0, 0.288, -1.1, 8.6),
    (400.0, 0.276, -0.4, 6.2),
    (500.0, 0.267, 0.0, 4.4),
    (630.0, 0.259, 0.3, 3.0),
    (800.0, 0.253, 0.5, 2.2),
    (1_000.0, 0.250, 0.0, 2.4),
    (1_250.0, 0.246, -2.7, 3.5),
    (1_600.0, 0.244, -4.1, 1.7),
    (2_000.0, 0.243, -1.0, -1.3),
    (2_500.0, 0.243, 1.7, -4.2),
    (3_150.0, 0.243, 2.5, -6.0),
    (4_000.0, 0.242, 1.2, -5.4),
    (5_000.0, 0.242, -2.1, -1.5),
    (6_300.0, 0.245, -7.1, 6.0),
    (8_000.0, 0.254, -11.2, 12.6),
    (10_000.0, 0.271, -10.7, 13.9),
    (12_500.0, 0.301, -3.1, 12.3),
];

/// ISO 226's parameters at `hz`, interpolated in log frequency (held
/// beyond the table's 20 Hz – 12.5 kHz).
#[derive(Copy, Clone, Debug)]
pub struct Contour {
    af: f64,
    lu: f64,
    tf: f64,
}

impl Contour {
    pub fn at(hz: f64) -> Contour {
        let t = &ISO226;
        let i = t.iter().position(|e| e.0 >= hz).unwrap_or(t.len() - 1).max(1);
        let (a, b) = (t[i - 1], t[i]);
        let w = ((hz / a.0).ln() / (b.0 / a.0).ln()).clamp(0.0, 1.0);
        let mix = |x: f64, y: f64| x + w * (y - x);
        Contour { af: mix(a.1, b.1), lu: mix(a.2, b.2), tf: mix(a.3, b.3) }
    }

    /// The SPL (dB) of a tone `phon` loud.
    pub fn spl(&self, phon: f64) -> f64 {
        let af = 4.47e-3 * (10f64.powf(0.025 * phon) - 1.15) + (0.4 * 10f64.powf((self.tf + self.lu) / 10.0 - 9.0)).powf(self.af);
        10.0 / self.af * af.max(1e-12).log10() - self.lu + 94.0
    }

    /// The loudness level (phon) of a tone at `spl` dB.
    pub fn phon(&self, spl: f64) -> f64 {
        let bf = (0.4 * 10f64.powf((spl + self.lu) / 10.0 - 9.0)).powf(self.af) - (0.4 * 10f64.powf((self.tf + self.lu) / 10.0 - 9.0)).powf(self.af)
            + 0.005_135;
        40.0 * bf.max(1e-4).log10() + 94.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bands_span_the_range_about_one_erb_apart() {
        assert!((edge(0) - LOW_HZ).abs() < 1e-9 && (edge(BANDS) - HIGH_HZ).abs() < 1e-6);
        assert!((step() - 1.02).abs() < 0.03, "{}", step());
        assert!((0..BANDS - 1).all(|k| centre(k + 1) > centre(k)));
    }

    #[test]
    fn a_bell_reaches_its_gain_and_cut_mirrors_boost() {
        let sr = 48_000.0;
        let up = Stage::bell(1_000.0, 6.0, 2.0, sr);
        let down = Stage::bell(1_000.0, -6.0, 2.0, sr);
        assert!((up.db(1_000.0, sr) - 6.0).abs() < 1e-9);
        for f in [300.0, 900.0, 1_300.0, 5_000.0] {
            assert!((up.db(f, sr) + down.db(f, sr)).abs() < 1e-9);
        }
    }

    #[test]
    fn iso_226_round_trips_and_reads_60_phon_at_1k_as_60_db() {
        let c = Contour::at(1_000.0);
        assert!((c.spl(60.0) - 60.0).abs() < 0.2, "{}", c.spl(60.0));
        for hz in [30.0, 100.0, 1_000.0, 3_000.0, 10_000.0] {
            let c = Contour::at(hz);
            for phon in [30.0, 60.0, 90.0] {
                assert!((c.phon(c.spl(phon)) - phon).abs() < 0.5, "{hz} Hz {phon} phon: {}", c.phon(c.spl(phon)));
            }
        }
        // Low notes need far more level to sound as loud.
        assert!(Contour::at(40.0).spl(60.0) > 85.0);
    }
}
