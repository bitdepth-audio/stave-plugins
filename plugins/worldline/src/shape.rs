//! `Shape` and `Trace` — the worldline. A shape is what is drawn: for
//! each of sixteen steps a SPEED (how fast the playhead moves through
//! the recording during the step) and a JUMP (how far it leaps as the
//! step begins). A trace is the line that makes: how far behind NOW the
//! playhead sits at every moment of the cycle. The engine plays the
//! trace and the face draws it, from this one definition.
//!
//! ```text
//!   depth (steps behind NOW)
//!     │            ╱│        speed < 1: the line climbs (the playhead
//!     │   ╱╲      ╱ │        falls behind); 0 climbs as fast as time
//!     │  ╱  ╲____╱  │        (frozen); negative, faster (backwards);
//!   0 ●─╯           ●─ NOW   above 1 it falls back towards NOW
//!     └──────────────── phase of the cycle →
//! ```
//!
//! Every cycle starts at NOW. The playhead cannot pass NOW (the future
//! is not recorded) nor fall further back than one whole cycle. GLIDE
//! eases each step's speed in from the last one's over that fraction
//! of the step, so a staircase of speeds becomes a tape slowing down.

/// Steps in a cycle.
pub const STEPS: usize = 16;
/// The deepest the playhead goes: a whole cycle back, in steps.
pub const MAX_DEPTH: f64 = STEPS as f64;

/// What is drawn.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Shape {
    /// The playhead's speed through the recording during each step
    /// (1 = as recorded, 0 = frozen, negative = backwards).
    pub speeds: [f64; STEPS],
    /// The leap as each step begins, in steps (positive = further back).
    pub jumps: [f64; STEPS],
    /// The fraction of a step over which its speed eases in.
    pub glide: f64,
}

/// Depth gained over the first `x` of a step whose speed eases from
/// `from` to `to` over `glide` of it.
fn gained(from: f64, to: f64, glide: f64, x: f64) -> f64 {
    if x < glide {
        x - (from * x + (to - from) * x * x / (2.0 * glide))
    } else {
        glide * (1.0 - 0.5 * (from + to)) + (1.0 - to) * (x - glide)
    }
}

impl Shape {
    /// Speeds moved onto quarters, jumps onto half steps.
    pub fn snapped(mut self) -> Self {
        for s in &mut self.speeds {
            *s = (*s * 4.0).round() / 4.0;
        }
        for j in &mut self.jumps {
            *j = (*j * 2.0).round() / 2.0;
        }
        self
    }

    /// The line this shape makes.
    pub fn trace(&self) -> Trace {
        let glide = self.glide.clamp(0.0, 1.0);
        let mut starts = [0.0; STEPS];
        let mut depth = 0.0f64;
        for k in 0..STEPS {
            depth = (depth + self.jumps[k]).clamp(0.0, MAX_DEPTH);
            starts[k] = depth;
            depth = (depth + gained(self.entry(k), self.speeds[k], glide, 1.0)).clamp(0.0, MAX_DEPTH);
        }
        Trace { shape: Shape { glide, ..*self }, starts, end: depth }
    }

    /// The speed step `k` eases in from: the step before's (a cycle
    /// starts at its own).
    fn entry(&self, k: usize) -> f64 {
        self.speeds[k.saturating_sub(1)]
    }
}

/// The line: the playhead's depth through the cycle.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Trace {
    shape: Shape,
    starts: [f64; STEPS],
    end: f64,
}

impl Trace {
    fn locate(phase: f64) -> (usize, f64) {
        let at = phase.clamp(0.0, 1.0) * STEPS as f64;
        let k = (at as usize).min(STEPS - 1);
        (k, at - k as f64)
    }

    /// The depth, in steps, at `phase` (0..1) of the cycle.
    pub fn depth(&self, phase: f64) -> f64 {
        let (k, x) = Self::locate(phase);
        let s = &self.shape;
        (self.starts[k] + gained(s.entry(k), s.speeds[k], s.glide, x)).clamp(0.0, MAX_DEPTH)
    }

    /// The playhead's speed through the recording at `phase`: the
    /// step's, eased in; 1 while the playhead is held at NOW or at the
    /// far end of the recording.
    pub fn speed(&self, phase: f64) -> f64 {
        let (k, x) = Self::locate(phase);
        let s = &self.shape;
        let (from, to) = (s.entry(k), s.speeds[k]);
        let speed = if x < s.glide { from + (to - from) * x / s.glide } else { to };
        let depth = self.depth(phase);
        let held = (depth <= 0.0 && speed > 1.0) || (depth >= MAX_DEPTH && speed < 1.0);
        if held {
            1.0
        } else {
            speed
        }
    }

    /// The depth step `k` begins at, after its jump.
    pub fn start(&self, k: usize) -> f64 {
        self.starts[k]
    }

    /// The depth the cycle ends at, before the next one starts at NOW.
    pub fn end(&self) -> f64 {
        self.end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(speed: f64) -> Shape {
        Shape { speeds: [speed; STEPS], jumps: [0.0; STEPS], glide: 0.0 }
    }

    #[test]
    fn a_constant_speed_is_a_straight_line() {
        let half = flat(0.5).trace();
        assert!((half.depth(0.5) - 4.0).abs() < 1e-12);
        assert_eq!(half.end(), 8.0);
        assert_eq!(flat(1.0).trace().end(), 0.0, "as recorded: the playhead stays at NOW");
        assert_eq!(flat(0.0).trace().end(), MAX_DEPTH, "frozen: depth grows as fast as time");
    }

    #[test]
    fn the_playhead_cannot_pass_now_or_the_far_end() {
        let fast = flat(2.0).trace();
        assert_eq!(fast.depth(0.7), 0.0);
        assert_eq!(fast.speed(0.7), 1.0, "held at NOW it plays as recorded");
        let back = flat(-2.0).trace();
        assert_eq!(back.depth(0.9), MAX_DEPTH);
        assert_eq!(back.speed(0.9), 1.0);
    }

    #[test]
    fn a_jump_moves_the_step_and_everything_after() {
        let mut s = flat(1.0);
        s.jumps[4] = 2.0;
        s.jumps[8] = -8.0;
        let t = s.trace();
        assert_eq!((t.start(3), t.start(4), t.start(7), t.start(8)), (0.0, 2.0, 2.0, 0.0));
    }

    #[test]
    fn glide_eases_the_speed_and_the_line_stays_whole() {
        let mut s = flat(1.0);
        s.speeds[1] = 0.0;
        s.glide = 1.0;
        let t = s.trace();
        // Step 1 eases 1 → 0 across the whole step: half a step gained.
        assert!((t.start(2) - 0.5).abs() < 1e-12);
        assert!((t.speed(1.5 / 16.0) - 0.5).abs() < 1e-12);
        // The eased and the held parts of a step meet.
        s.glide = 0.4;
        let t = s.trace();
        let (a, b) = (t.depth((1.4 - 1e-9) / 16.0), t.depth((1.4 + 1e-9) / 16.0));
        assert!((a - b).abs() < 1e-6);
    }

    #[test]
    fn snapping_lands_on_the_grid() {
        let mut s = flat(0.6);
        s.jumps[2] = 1.3;
        let s = s.snapped();
        assert_eq!((s.speeds[0], s.jumps[2]), (0.5, 1.5));
    }
}
