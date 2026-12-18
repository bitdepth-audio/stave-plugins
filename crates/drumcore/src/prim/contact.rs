//! A stick or beater meeting a surface: a half-sine force pulse whose
//! length and height follow Hertz's contact law. For an elastic sphere
//! on a flat body the contact time goes as `v^(−1/5)` and the peak force
//! as `v^(6/5)` (Hertz 1882; Goldsmith, *Impact*, 1960): a harder hit
//! is shorter as well as louder, so its spectrum reaches higher. That,
//! not a filter on the output, is where velocity's brightness comes from.
//!
//! The pulse's area is its force: a mode far below `1/τ` receives the
//! whole of it, one above `1.5/τ` (the first null) receives a sidelobe.

/// Strike speed for a velocity: the player's dynamic curve (soft notes
/// are much quieter than linear: `velocity^1.5`).
pub fn speed(velocity: f32) -> f32 {
    velocity.clamp(0.0, 1.0).powf(1.5)
}

/// Hertzian contact time: `tau` at full speed, longer when softer.
pub fn contact_time(tau: f32, speed: f32) -> f32 {
    tau * speed.max(1e-3).powf(-0.2)
}

/// Hertzian impulse (the pulse's area): `speed^(6/5)` times the contact
/// time's growth, i.e. momentum `∝ speed`. Returned as a force scale
/// the bodies multiply into their drive.
pub fn impulse(speed: f32) -> f32 {
    speed.max(0.0)
}

#[derive(Copy, Clone, Debug, Default)]
pub struct Contact {
    phase: f32,
    step: f32,
    amp: f32,
    active: bool,
}

impl Contact {
    /// Start a contact of `duration` seconds carrying `area` of impulse.
    /// A contact still pressing adds into the new one's height (a flam
    /// inside a millisecond is one wider push).
    pub fn strike(&mut self, duration: f32, area: f32, sample_rate: f32) {
        let n = (duration * sample_rate).max(1.0);
        let carried = if self.active { self.amp * self.phase.sin() } else { 0.0 };
        self.step = core::f32::consts::PI / n;
        self.amp = area * core::f32::consts::PI / (2.0 * n) + carried * 0.5;
        self.phase = 0.5 * self.step;
        self.active = true;
    }

    pub fn active(&self) -> bool {
        self.active
    }

    #[inline]
    pub fn tick(&mut self) -> f32 {
        if !self.active {
            return 0.0;
        }
        let y = self.amp * self.phase.sin();
        self.phase += self.step;
        if self.phase >= core::f32::consts::PI {
            self.active = false;
        }
        y
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pulse_carries_its_area_over_its_duration() {
        let mut c = Contact::default();
        c.strike(0.002, 0.7, 48_000.0);
        let mut sum = 0.0;
        let mut n = 0;
        while c.active() {
            sum += c.tick();
            n += 1;
        }
        assert!((sum - 0.7).abs() < 0.01, "{sum}");
        assert!((95..=97).contains(&n), "{n}");
    }

    #[test]
    fn harder_is_shorter() {
        assert!(contact_time(1e-3, 1.0) < contact_time(1e-3, 0.2));
        let ratio = contact_time(1e-3, 0.03) / contact_time(1e-3, 1.0);
        assert!((1.9..2.1).contains(&ratio), "v^-1/5 over 30x: {ratio}");
    }
}
