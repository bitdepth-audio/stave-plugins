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

/// The circuit as a digital third-order filter (transposed direct form
/// II, f64).
#[derive(Clone, Debug, Default)]
pub struct CircuitFilter {
    b: [f64; 4],
    a: [f64; 4],
    s: [f64; 3],
}

impl CircuitFilter {
    /// Bilinear transform of `circuit` at `fs`, prewarped at its
    /// resonance.
    pub fn design(&mut self, circuit: &Circuit, fs: f64) {
        let (num, den) = circuit.analog();
        let f0 = circuit.resonance().min(0.45 * fs);
        let w0 = core::f64::consts::TAU * f0;
        let k = w0 / (w0 / (2.0 * fs)).tan();
        // s^m (1 + z⁻¹)³ → K^m (1 − z⁻¹)^m (1 + z⁻¹)^(3−m)
        let poly = |m: usize| -> [f64; 4] {
            let mut p = [1.0, 0.0, 0.0, 0.0];
            let mut len = 1;
            let mul = |p: &mut [f64; 4], len: &mut usize, sign: f64| {
                let mut q = [0.0; 4];
                for i in 0..*len {
                    q[i] += p[i];
                    q[i + 1] += sign * p[i];
                }
                *p = q;
                *len += 1;
            };
            for _ in 0..m {
                mul(&mut p, &mut len, -1.0);
            }
            for _ in m..3 {
                mul(&mut p, &mut len, 1.0);
            }
            let km = k.powi(m as i32);
            p.map(|x| x * km)
        };
        let mut b = [0.0; 4];
        let mut a = [0.0; 4];
        for m in 0..4 {
            let pm = poly(m);
            for i in 0..4 {
                b[i] += num[m] * pm[i];
                a[i] += den[m] * pm[i];
            }
        }
        let a0 = a[0];
        self.b = b.map(|x| x / a0);
        self.a = a.map(|x| x / a0);
    }

    pub fn reset(&mut self) {
        self.s = [0.0; 3];
    }

    /// Whether the state has rung down to nothing.
    pub fn quiet(&self) -> bool {
        self.s.iter().all(|x| x.abs() < 1e-12)
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let x = f64::from(x);
        let y = self.b[0] * x + self.s[0];
        self.s[0] = self.b[1] * x - self.a[1] * y + self.s[1];
        self.s[1] = self.b[2] * x - self.a[2] * y + self.s[2];
        self.s[2] = self.b[3] * x - self.a[3] * y;
        y as f32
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
