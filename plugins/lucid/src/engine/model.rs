//! `Model` — the ear, and the curve it asks for. Once an analysis:
//!
//! 1. **Listening level.** The band powers are set to a fixed listening
//!    level ([`LISTEN_PHON`] for the whole, weighted by the 60-phon
//!    equal-loudness contour), the way an engineer sets the monitors: the
//!    judgement is of the spectrum's shape, not of how loud the file is,
//!    so a fade or a trim does not change it.
//! 2. **Loudness.** Each band's level becomes its loudness level (phon)
//!    through the ISO 226:2003 contours at that level (not one fixed
//!    weighting): a change at 40 Hz counts for more phon than the same dB
//!    at 1 kHz, as it sounds.
//! 3. **Masking.** Each band's excitation spreads over the others along
//!    the Bark axis with Terhardt's slopes: 27 dB/Bark toward the lows,
//!    and toward the highs 24 + 230/f − 0.2·L dB/Bark, shallower the
//!    louder the masker. A band's *audibility* is how far it stands
//!    above the masking the others lay over it.
//! 4. **Reference.** All of it is measured against pink noise put
//!    through the same steps (calibrated per sample rate on the
//!    analysis's own bins): pink noise is "balanced", so it asks for
//!    nothing.
//!
//! Then the curve: RECOVER raises bands less audible than in the
//! balanced reference (masked), TAME lowers bands standing above their
//! neighbourhood (a Gaussian σ 3 bands, itself left out) — both also lean on the
//! broad tonal balance (a Gaussian ~16 bands wide, against pink) — BIAS
//! moves the line between the two, BRIGHTEN tilts, the focus range eases
//! it to 0 outside, it is held to ±[`LIMIT_DB`] and smoothed across
//! bands. A band so far below the reference that nothing is there to
//! recover (an empty top octave above a lossy file's cutoff) is left
//! alone, and RECOVER does not lift the deep sub-bass or the top of the
//! air at all or fully (pink noise is no guide there). Below [`GATE_DB`] the model does not listen and the curve
//! holds.

use crate::bands::{bark, centre, Contour, BANDS};

/// The listening level the spectrum is judged at (phon, whole).
const LISTEN_PHON: f64 = 80.0;
/// Below this weighted level (dBFS) the model stops listening; it
/// starts again [`GATE_HYSTERESIS`] dB above.
pub(crate) const GATE_DB: f64 = -60.0;
const GATE_HYSTERESIS: f64 = 3.0;
/// The curve's limit (dB).
pub(crate) const LIMIT_DB: f32 = 12.0;
/// Deviations smaller than this are left alone (dB).
const DEAD_DB: f64 = 1.0;
/// How far BIAS moves the line between recover and tame at full (dB).
const BIAS_DB: f64 = 3.0;
/// The broad tonal balance's share in both decisions.
const BROAD: f64 = 0.35;
/// At 100%, how many dB a dB of deviation moves the curve (above 1:
/// the deviations are measured on a smoothed spectrum, so they read
/// narrow features short).
const STRENGTH: f64 = 1.5;
/// Recovery fades out as a band falls this far (phon) under where the
/// balanced reference puts it: content that far under is absent (a
/// lossy file's empty top, the space around a lone note), and lifting it
/// lifts only noise.
const ABSENT: (f64, f64) = (15.0, 30.0);
/// The neighbourhood and the tonal balance, in bands (Gaussian σ).
const LOCAL_SIGMA: f64 = 3.0;
const BROAD_SIGMA: f64 = 8.0;
/// BRIGHTEN's tilt at full: `TILT_DB · tanh(TILT_RATE · octaves from 1 kHz)`.
const TILT_DB: f64 = 4.0;
const TILT_RATE: f64 = 0.18;
/// The threshold in quiet in the excitation domain (phon).
const QUIET_PHON: f64 = 3.0;

/// What the knobs say.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Settings {
    pub recover: f64,
    pub tame: f64,
    pub bias: f64,
    pub brighten: f64,
    pub low: f64,
    pub high: f64,
}

/// What the ear makes of one spectrum.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Percept {
    /// Loudness level at the listening level (phon).
    phon: [f64; BANDS],
    /// Audibility above the others' masking (dB).
    audible: [f64; BANDS],
    /// Loudness level above the neighbourhood (phon).
    local: [f64; BANDS],
    /// The broad tonal balance (phon).
    broad: [f64; BANDS],
}

pub(crate) struct Model {
    contour: [Contour; BANDS],
    /// The 60-phon contour as a weighting (dB, 0 at 1 kHz).
    weight: [f64; BANDS],
    bark: [f64; BANDS],
    hz: [f64; BANDS],
    local: Box<[[f64; BANDS]; BANDS]>,
    broad: Box<[[f64; BANDS]; BANDS]>,
    /// The tonal-balance mean's weights (the bands 50 Hz – 12 kHz).
    mean: [f64; BANDS],
    /// How far RECOVER may lift each band (see [`lift`]).
    lift: [f64; BANDS],
    reference: Percept,
    curve: [f32; BANDS],
    gated: bool,
    level: f64,
}

/// Row `k`: Gaussian weights of width `sigma` (bands) about band `k`,
/// summing to 1; `notched` leaves band `k` itself out.
fn gaussian(sigma: f64, notched: bool) -> Box<[[f64; BANDS]; BANDS]> {
    let mut m = Box::new([[0.0; BANDS]; BANDS]);
    for (k, row) in m.iter_mut().enumerate() {
        for (j, w) in row.iter_mut().enumerate() {
            let d = (k as f64 - j as f64) / sigma;
            *w = if notched && j == k { 0.0 } else { (-0.5 * d * d).exp() };
        }
        let s: f64 = row.iter().sum();
        row.iter_mut().for_each(|w| *w /= s);
    }
    m
}

/// The level (dB) of a power.
fn db(p: f64) -> f64 {
    10.0 * p.max(1e-30).log10()
}

impl Model {
    pub(crate) fn new() -> Model {
        let contour: [Contour; BANDS] = core::array::from_fn(|k| Contour::at(centre(k)));
        let hz = core::array::from_fn(centre);
        Model {
            weight: core::array::from_fn(|k| 60.0 - contour[k].spl(60.0)),
            contour,
            bark: core::array::from_fn(|k| bark(centre(k))),
            hz,
            local: gaussian(LOCAL_SIGMA, true),
            broad: gaussian(BROAD_SIGMA, false),
            mean: core::array::from_fn(|k| if (50.0..=12_000.0).contains(&hz[k]) { 1.0 } else { 0.0 }),
            lift: core::array::from_fn(|k| lift(hz[k])),
            reference: Percept { phon: [0.0; BANDS], audible: [0.0; BANDS], local: [0.0; BANDS], broad: [0.0; BANDS] },
            curve: [0.0; BANDS],
            gated: true,
            level: -200.0,
        }
    }

    /// Take `pink` (band powers of pink noise) as the balanced reference.
    pub(crate) fn calibrate(&mut self, pink: &[f64; BANDS]) {
        self.reference = self.perceive(pink).0;
        self.reset();
    }

    pub(crate) fn reset(&mut self) {
        self.curve = [0.0; BANDS];
        self.gated = true;
        self.level = -200.0;
    }

    /// The weighted level (dBFS) of band powers.
    fn weighted(&self, power: &[f64; BANDS]) -> f64 {
        db(power.iter().zip(&self.weight).map(|(p, w)| p * 10f64.powf(w / 10.0)).sum())
    }

    /// What the ear makes of `power`, and its weighted level (dBFS).
    pub(crate) fn perceive(&self, power: &[f64; BANDS]) -> (Percept, f64) {
        let level = self.weighted(power);
        let offset = LISTEN_PHON - level;
        let phon: [f64; BANDS] = core::array::from_fn(|k| self.contour[k].phon(db(power[k]) + offset));
        let excitation: [f64; BANDS] = core::array::from_fn(|k| 10f64.powf(phon[k] / 10.0));
        let quiet = 10f64.powf(QUIET_PHON / 10.0);
        let audible = core::array::from_fn(|k| {
            let mut masking = quiet;
            for j in 0..BANDS {
                if j == k {
                    continue;
                }
                let dz = self.bark[k] - self.bark[j];
                let fall = if dz > 0.0 { (24.0 + 230.0 / self.hz[j] - 0.2 * phon[j]).max(5.0) * dz } else { -27.0 * dz };
                masking += excitation[j] * 10f64.powf(-fall / 10.0);
            }
            phon[k] - db(masking)
        });
        let smooth = |m: &[[f64; BANDS]; BANDS], k: usize| m[k].iter().zip(&phon).map(|(w, p)| w * p).sum::<f64>();
        let local = core::array::from_fn(|k| phon[k] - smooth(&self.local, k));
        let broad = core::array::from_fn(|k| smooth(&self.broad, k));
        (Percept { phon, audible, local, broad }, level)
    }

    /// The model hears nothing now (under the gate).
    pub(crate) fn gated(&self) -> bool {
        self.gated
    }

    /// The last analysis's weighted level (dBFS).
    pub(crate) fn level(&self) -> f64 {
        self.level
    }

    /// The curve (dB at the band centres) for `power`; held while gated.
    pub(crate) fn listen(&mut self, power: &[f64; BANDS], s: &Settings) -> &[f32; BANDS] {
        let level = self.weighted(power);
        self.level = level;
        let open = if self.gated { GATE_DB + GATE_HYSTERESIS } else { GATE_DB };
        self.gated = level < open;
        if !self.gated {
            self.curve = self.shape(power, s);
        }
        &self.curve
    }

    /// The curve for `power` (no gate).
    pub(crate) fn shape(&self, power: &[f64; BANDS], s: &Settings) -> [f32; BANDS] {
        if s.recover == 0.0 && s.tame == 0.0 && s.brighten == 0.0 {
            return [0.0; BANDS];
        }
        let (p, _) = self.perceive(power);
        let r = &self.reference;
        let broad: [f64; BANDS] = core::array::from_fn(|k| p.broad[k] - r.broad[k]);
        let wsum: f64 = self.mean.iter().sum();
        let mean = broad.iter().zip(&self.mean).map(|(b, w)| b * w).sum::<f64>() / wsum;
        let bias = s.bias * BIAS_DB;
        let mut raw = [0.0f64; BANDS];
        for k in 0..BANDS {
            let balance = BROAD * (broad[k] - mean);
            let masked = r.audible[k] - p.audible[k];
            let under = r.phon[k] - p.phon[k];
            let present = (1.0 - (under - ABSENT.0) / (ABSENT.1 - ABSENT.0)).clamp(0.0, 1.0);
            // Masking and dominance are local; the tonal balance adds on
            // its own side, so neither cancels the other.
            let need_up = ((masked - bias - DEAD_DB).max(0.0) + (-balance - DEAD_DB).max(0.0)) * present * self.lift[k];
            // The balance does not calm what is absent either: it would
            // only move noise.
            let need_down = (p.local[k] - r.local[k] + bias - DEAD_DB).max(0.0) + (balance - DEAD_DB).max(0.0) * present;
            let tilt = TILT_DB * (TILT_RATE * (self.hz[k] / 1_000.0).log2()).tanh();
            let g = STRENGTH * (s.recover * need_up - s.tame * need_down) + s.brighten * tilt;
            raw[k] = (g * focus(self.hz[k], s.low, s.high)).clamp(-f64::from(LIMIT_DB), f64::from(LIMIT_DB));
        }
        // Smooth across bands with [1 2 1]/4: the curve is never jagged
        // (and the bells, three bands wide, realize it smoother still).
        let prev = raw;
        for k in 0..BANDS {
            let (a, b) = (prev[k.saturating_sub(1)], prev[(k + 1).min(BANDS - 1)]);
            raw[k] = 0.25 * a + 0.5 * prev[k] + 0.25 * b;
        }
        core::array::from_fn(|k| raw[k] as f32)
    }
}

/// How far RECOVER may lift at `hz`: nothing at 30 Hz rising to all
/// by 90 Hz, and easing to 40% from 10 to 20 kHz. Pink noise holds far
/// more sub-bass and air than any master; measured against it, every
/// real mix "lacks" both, and lifting them is mud and hiss, not
/// clarity. Calming them stays at full strength.
fn lift(hz: f64) -> f64 {
    let ramp = |x: f64| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let low = ramp((hz / 30.0).log2() / 3f64.log2());
    let high = 1.0 - 0.6 * ramp((hz / 10_000.0).log2());
    low * high
}

/// The focus weight at `hz`: 1 inside `low..=high`, easing to 0 over
/// two thirds of an octave outside.
pub(crate) fn focus(hz: f64, low: f64, high: f64) -> f64 {
    let out = if hz < low { (low / hz).log2() } else if hz > high { (hz / high).log2() } else { 0.0 };
    let x = (out / (2.0 / 3.0)).min(1.0);
    0.5 + 0.5 * (core::f64::consts::PI * x).cos()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings { recover: 1.0, tame: 1.0, bias: 0.0, brighten: 0.0, low: 20.0, high: 20_000.0 }
    }

    /// Pink band powers (power ∝ the band's log width).
    fn pink() -> [f64; BANDS] {
        core::array::from_fn(|k| (crate::bands::edge(k + 1) / crate::bands::edge(k)).ln())
    }

    fn model() -> Model {
        let mut m = Model::new();
        m.calibrate(&pink());
        m
    }

    #[test]
    fn pink_asks_for_nothing_at_any_level() {
        let m = model();
        for scale in [1e-6, 1e-3, 1.0] {
            let p: [f64; BANDS] = core::array::from_fn(|k| pink()[k] * scale);
            assert!(m.shape(&p, &settings()).iter().all(|g| g.abs() < 1e-6));
        }
    }

    #[test]
    fn a_dip_is_recovered_and_a_peak_tamed() {
        let m = model();
        let mut dip = pink();
        dip[20] *= 0.01;
        let g = m.shape(&dip, &Settings { tame: 0.0, ..settings() });
        assert!(g[20] > 2.0, "a −20 dB dip got {:+.2} dB", g[20]);
        let mut peak = pink();
        peak[20] *= 10.0;
        let g = m.shape(&peak, &Settings { recover: 0.0, ..settings() });
        assert!(g[20] < -2.0, "a +10 dB peak got {:+.2} dB", g[20]);
    }

    #[test]
    fn the_curve_is_held_within_the_limit() {
        let m = model();
        let wild: [f64; BANDS] = core::array::from_fn(|k| pink()[k] * if k % 7 < 3 { 1e4 } else { 1e-4 });
        for g in m.shape(&wild, &settings()) {
            assert!(g.abs() <= LIMIT_DB);
        }
    }

    #[test]
    fn focus_is_one_inside_and_zero_well_outside() {
        assert_eq!(focus(1_000.0, 100.0, 5_000.0), 1.0);
        assert!(focus(50.0, 100.0, 5_000.0) < 1e-9);
        assert!(focus(12_000.0, 100.0, 5_000.0) < 1e-9);
        assert!((focus(100.0 * 2f64.powf(-1.0 / 3.0), 100.0, 5_000.0) - 0.5).abs() < 1e-9);
    }
}
