//! Every string's stiffness allpass coefficient, fitted before the
//! audio runs.
//!
//! The fit ([`fit_dispersion`]) is iterative, tens of microseconds per
//! fret: too slow to run when a note lands. So `prepare` fills one
//! table for every build, every tuning (0 to 7 semitones down) and
//! every fret at the sample rate, and the audio thread only reads it.
//! A slide reads between frets (the coefficient is smooth along the
//! neck). The table depends only on the sample rate, so instances
//! share one per rate.

use std::sync::{Arc, Mutex};

use super::fretboard::{Build, BASS4, BASS5, GUITAR, MAX_STRINGS};
use super::string::fit_dispersion;

/// The builds in the `instrument` param's order (as `build_of`).
const BUILDS: [&Build; 3] = [&GUITAR, &BASS4, &BASS5];
/// Semitones down from standard a string can be tuned (a whole-step
/// drop below the lowest tuning).
pub(super) const DROPS: usize = 8;
/// Frets fitted per string.
pub(super) const FRET_SLOTS: usize = 25;

/// The coefficients at one sample rate.
pub(super) struct Stiffness {
    a: [[[[f32; FRET_SLOTS]; DROPS]; MAX_STRINGS]; BUILDS.len()],
}

impl Stiffness {
    fn fit(fs: f64) -> Self {
        let mut a = [[[[0.0; FRET_SLOTS]; DROPS]; MAX_STRINGS]; BUILDS.len()];
        for (b, build) in BUILDS.iter().enumerate() {
            for (s, spec) in build.strings.iter().enumerate() {
                for (drop, row) in a[b][s].iter_mut().enumerate() {
                    for (fret, slot) in row.iter_mut().enumerate() {
                        let key = f64::from(spec.open_key) - drop as f64 + fret as f64;
                        let hz = 440.0 * ((key - 69.0) / 12.0).exp2();
                        let stiff = spec.b_open * (fret as f64 / 6.0).exp2();
                        *slot = fit_dispersion(hz, fs, stiff);
                    }
                }
            }
        }
        Self { a }
    }

    /// The table for `fs`, fitted on first use (not real-time: call it
    /// from `prepare`).
    pub(super) fn at(fs: f64) -> Arc<Self> {
        static TABLES: Mutex<Vec<(u64, Arc<Stiffness>)>> = Mutex::new(Vec::new());
        let mut tables = TABLES.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, t)) = tables.iter().find(|(bits, _)| *bits == fs.to_bits()) {
            return t.clone();
        }
        let t = Arc::new(Self::fit(fs));
        tables.push((fs.to_bits(), t.clone()));
        t
    }

    /// String `s` of build `build` (the `instrument` index), tuned
    /// `drop` semitones down, stopped at `fret` (fractional while a
    /// slide passes between frets).
    pub(super) fn coefficient(&self, build: usize, s: usize, drop: i16, fret: f32) -> f32 {
        let row = &self.a[build.min(BUILDS.len() - 1)][s][(drop.max(0) as usize).min(DROPS - 1)];
        let f = fret.clamp(0.0, (FRET_SLOTS - 1) as f32);
        let i = (f as usize).min(FRET_SLOTS - 2);
        let t = f - i as f32;
        row[i] + t * (row[i + 1] - row[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At a fret the table holds the fit itself, so a note played
    /// there sounds as it did when the fit ran per note.
    #[test]
    fn a_fret_reads_the_fit() {
        let t = Stiffness::at(48_000.0);
        let spec = &GUITAR.strings[0];
        for fret in [0i16, 5, 12, 24] {
            let hz = 440.0 * (f64::from(spec.open_key + fret - 69) / 12.0).exp2();
            let want = fit_dispersion(hz, 48_000.0, spec.b_open * (f64::from(fret) / 6.0).exp2());
            assert_eq!(t.coefficient(0, 0, 0, f32::from(fret)), want, "fret {fret}");
        }
        assert!(Arc::ptr_eq(&t, &Stiffness::at(48_000.0)), "one table per rate");
    }

    /// Between frets the coefficient moves monotonically from one to
    /// the next.
    #[test]
    fn a_slide_reads_between_frets() {
        let t = Stiffness::at(48_000.0);
        let (lo, hi) = (t.coefficient(0, 0, 0, 3.0), t.coefficient(0, 0, 0, 4.0));
        let mid = t.coefficient(0, 0, 0, 3.5);
        assert!((mid - lo) * (hi - mid) >= 0.0, "{lo} {mid} {hi}");
    }
}
