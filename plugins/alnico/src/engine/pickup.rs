//! The magnetic pickup and the circuit it drives.
//!
//! # Sensing
//! A pole piece magnetises the string above it; the string moving
//! towards and away changes the flux through the coil, and the coil's
//! voltage is the flux's rate of change. The flux falls with distance
//! roughly as the inverse square of the gap (Horton & Moore, "Modeling
//! the magnetic pickup of an electric guitar", Am. J. Phys. 2009), so
//! for a string displaced `y` towards a pole at rest distance `h`,
//! `Φ(y) ∝ 1/(1 − y/h)² − 1` — linear for small motion, and asymmetric
//! (even harmonics) as the string swings close. The voltage is the
//! first difference of `Φ` at the coil.
//!
//! # Circuit
//! The coil is a source in series with its inductance `L` and
//! resistance `R`, loaded by its own capacitance and the cable's `C`,
//! the volume pot and the DI's input (`G`), and the tone pot `R_t` in
//! series with the tone cap `C_t`:
//!
//! ```text
//! H(s) = (1 + sτ) / D(s),  τ = R_t C_t
//! D(s) = (1 + RG) + s(τ + RC + LG + RGτ + RC_t) + s²(LC + τ(RC + LG) + LC_t) + s³ LCτ
//! ```
//!
//! the passive guitar's third-order lowpass with its resonant peak
//! (2–5 kHz: single coils high and sharp, humbuckers lower, a longer
//! cable lower still, the tone pot pulling it down and flat). Discretised
//! by the bilinear transform, prewarped at the resonance.

/// The DI box's input impedance, Ω.
const DI_INPUT: f64 = 1.0e6;
/// Cable capacitance, F per metre.
const CABLE_PER_M: f64 = 100e-12;

/// The circuit's components.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Circuit {
    pub inductance: f64,
    pub resistance: f64,
    /// Coil + cable, F.
    pub capacitance: f64,
    /// Volume pot ∥ DI input, as a conductance (S).
    pub load: f64,
    /// Tone pot setting (Ω) and cap (F).
    pub tone_r: f64,
    pub tone_c: f64,
}

impl Circuit {
    /// `coil` with `cable_m` metres of cable, the tone pot at `tone`
    /// (0..=10, audio taper).
    pub fn new(coil: &super::fretboard::CoilSpec, cable_m: f64, tone: f64) -> Self {
        let t = (tone / 10.0).clamp(0.0, 1.0);
        // Audio taper: 10 % of the track at half rotation.
        let tone_r = coil.pot * ((10f64.powf(2.0 * t) - 1.0) / 99.0) + 150.0;
        Self {
            inductance: coil.inductance,
            resistance: coil.resistance,
            capacitance: coil.capacitance + cable_m * CABLE_PER_M,
            load: 1.0 / coil.pot + 1.0 / DI_INPUT,
            tone_r,
            tone_c: coil.tone_cap,
        }
    }

    /// The analog transfer function `(num, den)`, ascending powers of s.
    pub fn analog(&self) -> ([f64; 4], [f64; 4]) {
        let (l, r, c, g) = (self.inductance, self.resistance, self.capacitance, self.load);
        let ct = self.tone_c;
        let tau = self.tone_r * ct;
        let num = [1.0, tau, 0.0, 0.0];
        let den = [
            1.0 + r * g,
            tau + r * c + l * g + r * g * tau + r * ct,
            l * c + tau * (r * c + l * g) + l * ct,
            l * c * tau,
        ];
        (num, den)
    }

    /// The unloaded resonance, Hz.
    pub fn resonance(&self) -> f64 {
        1.0 / (core::f64::consts::TAU * (self.inductance * self.capacitance).sqrt())
    }

    /// The analog magnitude at `hz` (the laws' reference).
    pub fn magnitude(&self, hz: f64) -> f64 {
        let (n, d) = self.analog();
        let w = core::f64::consts::TAU * hz;
        let eval = |p: &[f64; 4]| {
            // p0 + p1 jw + p2 (jw)² + p3 (jw)³
            let re = p[0] - p[2] * w * w;
            let im = p[1] * w - p[3] * w * w * w;
            (re * re + im * im).sqrt()
        };
        eval(&n) / eval(&d)
    }
}

/// The circuit as a digital filter that can move while it plays: the
/// cubic denominator factored into its real pole and a resonant pair,
/// run as a topology-preserving one-pole and state-variable filter
/// (Zavalishin, *The Art of VA Filter Design*), each prewarped at its
/// own corner. Retuning it mid-note (tone, cable) changes coefficients
/// without disturbing its states, so it glides instead of clicking.
#[derive(Clone, Debug, Default)]
pub struct CircuitFilter {
    /// One-pole: `g/(1 + g)`, bypassed past Nyquist.
    g1: f64,
    one_pole: bool,
    s1: f64,
    /// SVF: `g`, `2ζ`, and the LP/BP mix of the numerator.
    g: f64,
    k: f64,
    lp: f64,
    bp: f64,
    ic1: f64,
    ic2: f64,
}

impl CircuitFilter {
    /// Design from `circuit` at `fs`.
    pub fn design(&mut self, circuit: &Circuit, fs: f64) {
        let (num, den) = circuit.analog();
        let [a0, a1, a2, a3] = den;
        let tau = num[1];
        let nyq = core::f64::consts::PI * fs * 0.98;
        // The real root −r of a3 s³ + a2 s² + a1 s + a0. The cubic can
        // change from one real pole and a complex pair to three real
        // poles as the tone moves. Unbracketed Newton can jump between
        // roots there (or fail to converge) and produce an unstable
        // factorisation. Bisection over the Cauchy bound stays finite
        // and selects the outer real root in either case.
        let poly = |s: f64| ((a3 * s + a2) * s + a1) * s + a0;
        let mut lo = -(1.0 + a0.abs().max(a1.abs()).max(a2.abs()) / a3.max(1e-300));
        let mut hi = 0.0;
        for _ in 0..128 {
            let mid = lo + (hi - lo) * 0.5;
            if poly(mid) > 0.0 {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        let r = -(lo + (hi - lo) * 0.5);
        // D = a3 (s + r)(s² + q1 s + q0)
        let q1 = a2 / a3 - r;
        let q0 = a0 / (a3 * r);
        let w0 = q0.sqrt();
        // H = [r/(s + r)] · (1/(a3 r)) · (LP/q0 + τ·BP/w0)
        let scale = 1.0 / (a3 * r);
        self.lp = scale / q0;
        self.bp = scale * tau / w0;
        self.k = q1 / w0;
        self.g = (w0.min(nyq) / (2.0 * fs)).tan();
        self.one_pole = r < nyq;
        let g1 = (r.min(nyq) / (2.0 * fs)).tan();
        self.g1 = g1 / (1.0 + g1);
    }

    pub fn reset(&mut self) {
        self.s1 = 0.0;
        self.ic1 = 0.0;
        self.ic2 = 0.0;
    }

    /// Whether the state has rung down to nothing.
    pub fn quiet(&self) -> bool {
        self.s1.abs() < 1e-12 && self.ic1.abs() < 1e-12 && self.ic2.abs() < 1e-12
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let mut x = f64::from(x);
        if self.one_pole {
            let v = (x - self.s1) * self.g1;
            let y = v + self.s1;
            self.s1 = y + v;
            x = y;
        }
        let (g, k) = (self.g, self.k);
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = x - self.ic2;
        let v1 = a1 * self.ic1 + a2 * v3;
        let v2 = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        (self.lp * v2 + self.bp * v1) as f32
    }
}

/// The flux a coil sees from a string displaced `y` (in units of the
/// pole gap scaled by `reach`), normalised to unit small-signal slope.
#[inline]
pub fn flux(y: f32, reach: f32) -> f32 {
    if reach <= 0.0 {
        return y;
    }
    // 1/(1 − u)² − 1 = u(2 − u)/(1 − u)²: no cancellation near zero.
    let u = (reach * y).clamp(-0.9, 0.7);
    let d = 1.0 - u;
    u * (2.0 - u) / (d * d) / (2.0 * reach)
}

#[cfg(test)]
mod tests {
    use super::super::fretboard::{GUITAR, BASS4};
    use super::*;

    fn peak(c: &Circuit) -> (f64, f64) {
        let mut best = (0.0, 0.0);
        let mut f = 500.0;
        while f < 15_000.0 {
            let m = c.magnitude(f) / c.magnitude(100.0);
            if m > best.1 {
                best = (f, m);
            }
            f *= 1.01;
        }
        (best.0, 20.0 * best.1.log10())
    }

    /// The circuit's resonance sits where guitar pickups' do (measured
    /// loaded resonances: single coils ~3–5 kHz, humbuckers ~2–3.5 kHz
    /// on a few metres of cable), and more cable lowers it.
    #[test]
    fn the_resonances_sit_where_pickups_put_them() {
        let sc = peak(&Circuit::new(&GUITAR.single, 3.0, 10.0));
        let hb = peak(&Circuit::new(&GUITAR.humbucker, 3.0, 10.0));
        let long = peak(&Circuit::new(&GUITAR.single, 10.0, 10.0));
        let dark = peak(&Circuit::new(&GUITAR.single, 3.0, 2.0));
        let bass = peak(&Circuit::new(&BASS4.single, 3.0, 10.0));
        assert!((3_000.0..5_500.0).contains(&sc.0) && sc.1 > 3.0, "single coil {sc:?}");
        assert!((1_800.0..3_800.0).contains(&hb.0) && hb.1 > 2.0, "humbucker {hb:?}");
        assert!(long.0 < sc.0 * 0.8, "10 m of cable lowers the peak: {long:?} vs {sc:?}");
        assert!(dark.1 < sc.1 - 3.0 || dark.0 < sc.0 * 0.6, "the tone pot pulls the peak down: {dark:?}");
        assert!((2_000.0..5_000.0).contains(&bass.0), "bass single {bass:?}");
    }

    #[test]
    fn the_digital_filter_matches_the_circuit() {
        let c = Circuit::new(&GUITAR.humbucker, 3.0, 10.0);
        let fs = 48_000.0;
        let mut f = CircuitFilter::default();
        f.design(&c, fs);
        for hz in [100.0, 1_000.0, c.resonance(), 6_000.0] {
            let n = 48_000;
            let (mut re, mut im) = (0.0f64, 0.0f64);
            f.reset();
            for i in 0..n {
                let ph = core::f64::consts::TAU * hz * i as f64 / fs;
                let y = f64::from(f.tick(ph.sin() as f32));
                if i >= n / 2 {
                    re += y * ph.sin();
                    im += y * ph.cos();
                }
            }
            let mag = 2.0 * (re * re + im * im).sqrt() / (n / 2) as f64;
            let want = c.magnitude(hz);
            let db = 20.0 * (mag / want).log10();
            assert!(db.abs() < 1.0, "{hz} Hz: digital {mag:.4} vs analog {want:.4}");
        }
    }

    #[test]
    fn the_flux_is_linear_small_and_even_large() {
        assert!((flux(1e-4, 0.2) / 1e-4 - 1.0).abs() < 1e-3);
        // Towards the pole grows faster than away: even harmonics.
        assert!(flux(1.0, 0.2) > -flux(-1.0, 0.2));
    }
}
