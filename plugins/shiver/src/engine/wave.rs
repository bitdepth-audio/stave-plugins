//! The wave: where in its cycle the sound is, as a level from 1 (full)
//! to 0 (the bottom of the dip). Pure functions of the clock's position.
//!
//! ```text
//!   SHAPE  0 sine ─── 50% triangle ─── 100% square (edges ≥ EDGE_S)
//!   LEAN   moves the dip: −1 a quick drop and a slow swell back,
//!          +1 a slow fade and a quick snap back
//!   SWING  every second cycle starts late (100%: 2:1, a triplet shuffle)
//!   CHOP   a 16-step pattern of held levels, the same every 16 cycles
//! ```

/// The shortest edge any shape makes (seconds): a square's corners
/// are ramps this long, so no setting clicks.
pub const EDGE_S: f64 = 0.002;

/// CHOP's pattern: one level a cycle, sixteen cycles round. Fixed (a
/// random draw kept): the downbeat is full, the rest a mix of accents,
/// half-levels and holes, so it grooves instead of wandering.
pub const PATTERN: [f64; 16] = [1.0, 0.3, 0.75, 0.0, 0.9, 0.55, 0.0, 0.8, 1.0, 0.0, 0.6, 0.25, 0.95, 0.0, 0.7, 0.4];

/// The pattern's length in cycles: the clock wraps on a multiple of it.
pub const LOOP: f64 = 16.0;

/// `x` clamped to 0..1, eased (zero slope at both ends).
#[inline]
pub fn ease(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// SWING: the clock's position (cycles) to (the cycle it is in, the
/// phase within it 0..1, how many times faster than straight it runs).
/// Cycles pair up; the first of each pair takes `0.5 + swing/4` of the
/// two.
#[inline]
pub fn swung(pos: f64, swing: f64) -> (u32, f64, f64) {
    let pair = (pos * 0.5).floor();
    let into = pos - 2.0 * pair;
    let split = 2.0 * (0.5 + 0.25 * swing.clamp(0.0, 1.0));
    let (k, phase, speed) = if into < split { (0.0, into / split, 1.0 / split) } else { (1.0, (into - split) / (2.0 - split), 1.0 / (2.0 - split)) };
    ((2.0 * pair + k).rem_euclid(LOOP) as u32, phase.clamp(0.0, 1.0 - f64::EPSILON), speed)
}

/// The periodic wave at `phase` (0..1): 1 at the cycle's start, the dip
/// at the middle (moved by `lean`). `edge` is [`EDGE_S`] in cycles at
/// this phase's speed: a square's edge is never shorter.
#[inline]
pub fn periodic(phase: f64, shape: f64, lean: f64, edge: f64) -> f64 {
    // LEAN: the dip at `p` instead of the middle.
    let p = 0.5 + 0.45 * lean.clamp(-1.0, 1.0);
    let w = if phase < p { 0.5 * phase / p } else { 0.5 + 0.5 * (phase - p) / (1.0 - p) };
    let tri = (1.0 - 2.0 * w).abs();
    let shape = shape.clamp(0.0, 1.0);
    if shape <= 0.5 {
        let sine = 0.5 + 0.5 * (core::f64::consts::TAU * w).cos();
        sine + (tri - sine) * (2.0 * shape)
    } else {
        // A triangle steepened k times is a square with edges 1/k of a
        // half cycle; k stops where the faster edge would pass `edge`.
        let k_max = (p.min(1.0 - p) / edge.max(1e-9)).max(1.0);
        let k = 1.0 + (k_max - 1.0) * (2.0 * shape - 1.0);
        (0.5 + (tri - 0.5) * k).clamp(0.0, 1.0)
    }
}

/// CHOP at step `k` (0..16), `phase` into it: the step's level, glided
/// to from the last one over a share of the step (SHAPE 0 half the
/// step, SHAPE 100% just `edge`). LEAN above 0 shortens each gate (a
/// hole before the next step), down to 30% of the step.
#[inline]
pub fn chop(k: u32, phase: f64, shape: f64, lean: f64, edge: f64) -> f64 {
    let k = (k % 16) as usize;
    let level = PATTERN[k];
    let glide = (0.5 * (1.0 - shape.clamp(0.0, 1.0))).max(edge).min(0.5);
    let duty = 1.0 - 0.7 * lean.clamp(0.0, 1.0);
    let from = if duty < 1.0 { 0.0 } else { PATTERN[(k + 15) % 16] };
    let rise = from + (level - from) * ease(phase / glide);
    if duty < 1.0 {
        let fall = glide.min(0.5 * duty);
        let start = (duty - fall).max(fall);
        rise * (1.0 - ease((phase - start) / fall))
    } else {
        rise
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_starts_full_and_dips_in_the_middle() {
        for shape in [0.0, 0.25, 0.5, 0.75, 1.0] {
            assert!((periodic(0.0, shape, 0.0, 0.001) - 1.0).abs() < 1e-12, "shape {shape}");
            assert!(periodic(0.5, shape, 0.0, 0.001).abs() < 1e-12, "shape {shape}");
        }
    }

    #[test]
    fn lean_moves_the_dip() {
        assert!(periodic(0.05, 0.0, -1.0, 0.001) < 1e-9);
        assert!(periodic(0.95, 0.0, 1.0, 0.001) < 1e-9);
    }

    #[test]
    fn a_square_edge_is_never_shorter_than_edge() {
        // From 0.9 to 0.1 a square takes at least 80% of `edge`.
        let edge = 0.01;
        let n = 100_000;
        let mut inside = 0;
        for i in 0..n {
            let v = periodic(i as f64 / n as f64, 1.0, 0.0, edge);
            if v > 0.1 && v < 0.9 {
                inside += 1;
            }
        }
        // Two edges a cycle.
        assert!(inside as f64 / n as f64 >= 2.0 * 0.8 * edge * 0.99, "{inside}");
    }

    #[test]
    fn swing_lengthens_the_first_of_each_pair() {
        let (k, ph, _) = swung(0.75, 0.0);
        assert_eq!((k, ph), (0, 0.75));
        let (k, ph, _) = swung(1.2, 1.0);
        assert_eq!(k, 0);
        assert!((ph - 0.8).abs() < 1e-12);
        let (k, ph, _) = swung(1.75, 1.0);
        assert_eq!(k, 1);
        assert!((ph - 0.5).abs() < 1e-12);
    }

    #[test]
    fn chop_holds_each_step_and_joins_them() {
        for k in 0..16 {
            assert!((chop(k, 0.6, 1.0, 0.0, 0.01) - PATTERN[k as usize]).abs() < 1e-12);
            let end = chop(k, 1.0 - 1e-9, 0.3, 0.0, 0.01);
            let start = chop(k + 1, 0.0, 0.3, 0.0, 0.01);
            assert!((end - start).abs() < 1e-6, "step {k}: {end} then {start}");
        }
    }
}
