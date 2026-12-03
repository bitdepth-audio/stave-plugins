//! Velocity → layers. The source layers ARE the velocity response (they
//! are ordered by measured loudness when the set is built); a velocity
//! between two layers' centres crossfades them at equal power, and below
//! the softest layer's centre that layer fades toward silence.

/// Which layers sound for a velocity, and how loud each.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct LayerMix {
    pub lower: usize,
    pub upper: usize,
    pub lower_gain: f32,
    pub upper_gain: f32,
}

/// The layer pair for `velocity` (0..=1) over `layers` layers whose
/// centres sit at `(i + 1) / layers`.
pub fn layer_mix(layers: usize, velocity: f32) -> LayerMix {
    debug_assert!(layers > 0, "an articulation with no layers");
    let n = layers.max(1);
    let v = velocity.clamp(0.0, 1.0);
    let pos = v * n as f32 - 1.0;
    if pos <= 0.0 {
        // Below the softest centre: that layer alone, fading out as
        // velocity² (a 40 dB swing over the bottom layer's span).
        let g = (v * n as f32).powi(2);
        return LayerMix { lower: 0, upper: 0, lower_gain: g, upper_gain: 0.0 };
    }
    if pos >= (n - 1) as f32 {
        return LayerMix { lower: n - 1, upper: n - 1, lower_gain: 1.0, upper_gain: 0.0 };
    }
    let lower = pos.floor() as usize;
    let frac = pos - lower as f32;
    let (s, c) = (frac * core::f32::consts::FRAC_PI_2).sin_cos();
    LayerMix { lower, upper: lower + 1, lower_gain: c, upper_gain: s }
}

/// SFZ's velocity crossfade (`xfin_*`, `xfout_*`, `xf_velcurve`), over
/// velocity 0..=1: the gain rises across `fade_in`, holds at 1, and falls
/// across `fade_out`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct VelXfade {
    pub fade_in: (f32, f32),
    pub fade_out: (f32, f32),
    /// Equal power (`xf_velcurve=power`, the default) or linear gain.
    pub power: bool,
}

impl VelXfade {
    /// No crossfade: full gain at every velocity.
    pub const NONE: Self = Self { fade_in: (0.0, 0.0), fade_out: (1.0, 1.0), power: true };

    /// The gain at velocity `v`.
    pub fn gain(&self, v: f32) -> f32 {
        let (a, b) = self.fade_in;
        let rise = if v >= b {
            1.0
        } else if v <= a {
            0.0
        } else {
            (v - a) / (b - a)
        };
        let (c, d) = self.fade_out;
        let fall = if v <= c {
            1.0
        } else if v >= d {
            0.0
        } else {
            (d - v) / (d - c)
        };
        if self.power {
            (rise * core::f32::consts::FRAC_PI_2).sin() * (fall * core::f32::consts::FRAC_PI_2).sin()
        } else {
            rise * fall
        }
    }
}

/// How velocity sets a zone's amplitude: SFZ's `amp_velcurve_N` points
/// (or, without points, velocity²) blended toward flat by `track`
/// (`amp_veltrack`, −1..=1; negative plays the curve backwards).
#[derive(Clone, Debug, PartialEq)]
pub struct VelCurve {
    /// (velocity, amplitude) pairs, velocity ascending, both 0..=1;
    /// empty = velocity².
    pub points: Box<[(f32, f32)]>,
    pub track: f32,
}

impl Default for VelCurve {
    fn default() -> Self {
        Self { points: Box::new([]), track: 1.0 }
    }
}

impl VelCurve {
    /// Amplitude at velocity `v` (0..=1).
    pub fn gain(&self, v: f32) -> f32 {
        let v = v.clamp(0.0, 1.0);
        let v = if self.track < 0.0 { 1.0 - v } else { v };
        let curve = if self.points.is_empty() {
            v * v
        } else {
            let mut prev = (0.0, 0.0);
            let mut out = None;
            for &(pv, pa) in self.points.iter() {
                if v <= pv {
                    let span = pv - prev.0;
                    out = Some(if span <= 0.0 { pa } else { prev.1 + (pa - prev.1) * (v - prev.0) / span });
                    break;
                }
                prev = (pv, pa);
            }
            out.unwrap_or_else(|| {
                let span = 1.0 - prev.0;
                if span <= 0.0 {
                    prev.1
                } else {
                    prev.1 + (1.0 - prev.1) * (v - prev.0) / span
                }
            })
        };
        let t = self.track.abs().min(1.0);
        1.0 - t * (1.0 - curve)
    }
}
