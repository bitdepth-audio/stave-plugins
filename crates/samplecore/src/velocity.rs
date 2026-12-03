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
