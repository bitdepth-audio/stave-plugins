//! `Photocell` — AMPLITUDE's OPTICAL character: the wave lights a lamp,
//! and a light-dependent resistor across the signal pulls the level
//! down. The cell's resistance falls fast when lit and climbs back
//! slowly in the dark, and a shunt's attenuation saturates, so the dip
//! arrives quickly, sits wide, and swells back (the blackface pulse).
//!
//! ```text
//!   light = 1 − wave ─► cell (ATTACK_S lit, RELEASE_S dark) ─► dip = law(cell)
//! ```

/// How fast the cell answers the lamp coming on, and going off (s).
const ATTACK_S: f64 = 0.006;
const RELEASE_S: f64 = 0.035;
/// The shunt divider's spread: dip = (1 − 1/(1 + K·cell)) normalised.
const K: f64 = 6.0;

#[derive(Clone, Copy)]
pub(super) struct Photocell {
    cell: f64,
    attack: f64,
    release: f64,
}

impl Photocell {
    pub(super) fn new() -> Self {
        Self { cell: 0.0, attack: 1.0, release: 1.0 }
    }

    pub(super) fn prepare(&mut self, sample_rate: f64) {
        self.attack = 1.0 - (-1.0 / (ATTACK_S * sample_rate)).exp();
        self.release = 1.0 - (-1.0 / (RELEASE_S * sample_rate)).exp();
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        self.cell = 0.0;
    }

    /// The wave (1 full .. 0 dip) through the lamp and the cell.
    #[inline]
    pub(super) fn tick(&mut self, wave: f64) -> f64 {
        let light = 1.0 - wave;
        let k = if light > self.cell { self.attack } else { self.release };
        self.cell += (light - self.cell) * k;
        let dip = (1.0 - 1.0 / (1.0 + K * self.cell)) / (1.0 - 1.0 / (1.0 + K));
        1.0 - dip
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cell_drops_fast_and_recovers_slowly() {
        let mut p = Photocell::new();
        p.prepare(48_000.0);
        // 10 ms of light, then 10 ms of dark.
        let mut v = 1.0;
        for _ in 0..480 {
            v = p.tick(0.0);
        }
        assert!(v < 0.25, "lit: {v}");
        for _ in 0..480 {
            v = p.tick(1.0);
        }
        assert!(v < 0.6, "it came back too fast: {v}");
    }
}
