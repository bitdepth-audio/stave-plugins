//! A one-pole attack/release follower: rises toward its input with the
//! attack time, falls with the release time.

#[derive(Copy, Clone, Debug, Default)]
pub struct Follower {
    attack: f32,
    release: f32,
    value: f32,
}

/// The one-pole coefficient for a time constant of `seconds`.
pub fn coef(seconds: f32, sample_rate: f32) -> f32 {
    1.0 - (-1.0 / (seconds.max(1e-6) * sample_rate)).exp()
}

impl Follower {
    pub fn set(&mut self, attack_s: f32, release_s: f32, sample_rate: f32) {
        self.attack = coef(attack_s, sample_rate);
        self.release = coef(release_s, sample_rate);
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let c = if x > self.value { self.attack } else { self.release };
        self.value += c * (x - self.value);
        self.value
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn reset(&mut self) {
        self.value = 0.0;
    }

    /// Snap a value below `floor` to zero (no denormals).
    pub fn settle(&mut self, floor: f32) {
        if self.value.abs() < floor {
            self.value = 0.0;
        }
    }
}
