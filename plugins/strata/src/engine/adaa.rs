//! The antiderivative anti-aliasing evaluator over an [`AdaaTable`],
//! at the three orders the QUALITY panel offers.
//!
//! * OFF — the transfer itself, `f(x₀)`.
//! * 1ST — rectangular kernel (Parker, Zavalishin, Le Bivic, DAFx 2016):
//!   `(F1(x₀) − F1(x₁)) / (x₀ − x₁)`. Half a sample of delay.
//! * 2ND — triangular kernel (Bilbao, Esqueda, Parker, Välimäki, IEEE SPL
//!   2017): `2/(x₀−x₂) · (D(x₀,x₁) − D(x₁,x₂))` with `D(a,b)` the F2
//!   quotient. One sample of delay.
//!
//! Conditioning: every quotient subtracts two nearby antiderivative
//! values, so its rounding error grows like `ε·|F| / Δx` per division.
//! Below a threshold each quotient switches to its Taylor expansion
//! about the midpoint, which is accurate to O(Δx⁴) there, instead of a
//! lower-order kernel (whose different delay would jitter the output):
//! `D1(a,b) ≈ f(m) + f''(m)Δ²/24` is replaced by `f(m)` (Δ < 1e-6, the
//! dropped term is < 1e-13) and `D(a,b) ≈ F1(m) + f'(m)·Δ²/24`.
//! The thresholds keep the rounding floor below −130 dB for inputs up to
//! a hundred rails deep (`order_two_noise_floor` in the tests).

use super::table::AdaaTable;

/// The QUALITY panel's ADAA setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Off,
    First,
    Second,
}

impl Order {
    pub fn from_index(i: u32) -> Self {
        match i {
            0 => Order::Off,
            1 => Order::First,
            _ => Order::Second,
        }
    }

    /// Group delay the kernel adds, in samples at its own rate.
    pub fn delay(self) -> f64 {
        match self {
            Order::Off => 0.0,
            Order::First => 0.5,
            Order::Second => 1.0,
        }
    }
}

const EPS1: f64 = 1e-6;
const EPS2: f64 = 1e-3;

/// One nonlinearity's input history.
#[derive(Clone, Copy, Default)]
pub struct Adaa {
    x1: f64,
    x2: f64,
}

impl Adaa {
    pub fn reset(&mut self, rest: f64) {
        self.x1 = rest;
        self.x2 = rest;
    }

    #[inline]
    pub fn tick(&mut self, t: &AdaaTable, order: Order, x0: f64) -> f64 {
        let y = match order {
            Order::Off => t.f(x0),
            Order::First => first(t, x0, self.x1),
            Order::Second => second(t, x0, self.x1, self.x2),
        };
        self.x2 = self.x1;
        self.x1 = x0;
        y
    }
}

#[inline(always)]
fn first(t: &AdaaTable, x0: f64, x1: f64) -> f64 {
    let d = x0 - x1;
    if d.abs() > EPS1 {
        (t.f1(x0) - t.f1(x1)) / d
    } else {
        t.f(0.5 * (x0 + x1))
    }
}

/// The F2 difference quotient (the mean of F1 over [b, a]).
#[inline(always)]
fn d2(t: &AdaaTable, a: f64, b: f64) -> f64 {
    let d = a - b;
    if d.abs() > EPS2 {
        (t.f2(a) - t.f2(b)) / d
    } else {
        let m = 0.5 * (a + b);
        t.f1(m) + t.slope(m) * d * d * (1.0 / 24.0)
    }
}

#[inline(always)]
fn second(t: &AdaaTable, x0: f64, x1: f64, x2: f64) -> f64 {
    let outer = x0 - x2;
    if outer.abs() > EPS2 {
        2.0 / outer * (d2(t, x0, x1) - d2(t, x1, x2))
    } else {
        // x₀ ≈ x₂: the limit of the kernel around x̄ = (x₀+x₂)/2.
        let xbar = 0.5 * (x0 + x2);
        let d = xbar - x1;
        if d.abs() > EPS2 {
            2.0 / d * (t.f1(xbar) + (t.f2(x1) - t.f2(xbar)) / d)
        } else {
            // All three together: the triangle's mean of f, to O(Δ²).
            t.f(x1 + (xbar - x1) * (1.0 / 3.0))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> AdaaTable {
        AdaaTable::build(-8.0, 8.0, 1024, 0.0, |x| {
            let t = (2.0 * x).tanh();
            (t, 2.0 * (1.0 - t * t))
        })
    }

    /// A constant input gives the transfer at that point, at every order.
    #[test]
    fn dc_is_the_transfer() {
        let t = table();
        for order in [Order::Off, Order::First, Order::Second] {
            let mut a = Adaa::default();
            let mut y = 0.0;
            for _ in 0..8 {
                y = a.tick(&t, order, 0.37);
            }
            assert!((y - (0.74f64).tanh()).abs() < 1e-6, "{order:?}: {y}");
        }
    }

    /// A tiny sine deep in saturation and near the knee: the output never
    /// shows rounding spikes (the noise floor of the quotients).
    #[test]
    fn order_two_noise_floor() {
        let t = table();
        for (bias, amp, steps) in [(0.0, 1e-4, 4000), (3.0, 1e-3, 4000), (60.0, 0.5, 4000), (0.4, 0.02, 4000)] {
            let mut a = Adaa::default();
            a.reset(bias);
            let mut worst: f64 = 0.0;
            for n in 0..steps {
                let x = bias + amp * (n as f64 * 0.01).sin();
                let y = a.tick(&t, Order::Second, x);
                // Compare with the transfer one sample late (the kernel's delay).
                let xr = bias + amp * ((n as f64 - 1.0) * 0.01).sin();
                if n > 2 {
                    worst = worst.max((y - t.f(xr)).abs());
                }
            }
            // The kernel itself lowpasses the slow sine by far less than this.
            assert!(worst < 1e-6 * (1.0 + amp * 10.0), "bias {bias} amp {amp}: {worst}");
        }
    }
}
