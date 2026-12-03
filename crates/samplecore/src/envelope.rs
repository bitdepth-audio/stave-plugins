//! The amp and filter envelope of a melodic zone: delay, attack, hold,
//! decay, sustain, release (SFZ's `ampeg_*`/`fileg_*`). Attack is
//! linear; decay and release are exponential, reaching −60 dB of their
//! span (decay) or −80 dB (release, where the voice ends) in their
//! time.

/// Silence: where a release ends (−80 dB).
pub const SILENT: f32 = 1e-4;

/// The shortest release, seconds: an authored 0 would click.
pub const MIN_RELEASE_S: f32 = 0.001;

/// An envelope as authored (seconds; sustain 0..=1 linear).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Ahdsr {
    pub delay: f32,
    pub attack: f32,
    pub hold: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
}

impl Ahdsr {
    /// SFZ's defaults: instant attack, full sustain, no release.
    pub const SFZ: Self = Self { delay: 0.0, attack: 0.0, hold: 0.0, decay: 0.0, sustain: 1.0, release: 0.0 };

    /// The envelope with its times scaled and its sustain moved (the
    /// instrument-wide macros).
    pub fn shaped(self, attack: f32, decay: f32, release: f32, sustain_db: f32) -> Self {
        Self {
            attack: self.attack * attack,
            decay: self.decay * decay,
            release: self.release * release,
            sustain: (self.sustain * 10f32.powf(sustain_db / 20.0)).clamp(0.0, 1.0),
            ..self
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Stage {
    Delay,
    Attack,
    Hold,
    Decay,
    Sustain,
    Release,
    Done,
}

/// A running envelope: [`tick`](Self::tick) per frame.
#[derive(Copy, Clone, Debug)]
pub struct Envelope {
    stage: Stage,
    level: f32,
    /// Frames left in a timed stage (delay, attack, hold).
    left: u32,
    attack_step: f32,
    hold: u32,
    decay_mul: f32,
    sustain: f32,
    release_mul: f32,
}

impl Envelope {
    /// Idle (level 0, done).
    pub const IDLE: Self = Self {
        stage: Stage::Done,
        level: 0.0,
        left: 0,
        attack_step: 0.0,
        hold: 0,
        decay_mul: 0.0,
        sustain: 1.0,
        release_mul: 0.0,
    };

    /// Start `spec` at `rate` frames a second.
    pub fn start(spec: &Ahdsr, rate: f32) -> Self {
        let frames = |s: f32| (s.max(0.0) * rate).round() as u32;
        let attack = frames(spec.attack);
        let release = spec.release.max(MIN_RELEASE_S);
        let mut e = Self {
            stage: Stage::Delay,
            level: 0.0,
            left: frames(spec.delay),
            attack_step: if attack == 0 { 1.0 } else { 1.0 / attack as f32 },
            hold: frames(spec.hold),
            decay_mul: if spec.decay <= 0.0 { 0.0 } else { (1e-3f32.ln() / (spec.decay * rate)).exp() },
            sustain: spec.sustain.clamp(0.0, 1.0),
            release_mul: (SILENT.ln() / (release * rate)).exp(),
        };
        if e.left == 0 {
            e.enter_attack();
        }
        e
    }

    fn enter_attack(&mut self) {
        self.stage = Stage::Attack;
        if self.attack_step >= 1.0 {
            self.level = 1.0;
            self.enter_hold();
        }
    }

    fn enter_hold(&mut self) {
        self.stage = Stage::Hold;
        self.left = self.hold;
        if self.left == 0 {
            self.stage = Stage::Decay;
        }
    }

    /// The level now, then one frame on.
    #[inline]
    pub fn tick(&mut self) -> f32 {
        let out = self.level;
        match self.stage {
            Stage::Delay => {
                self.left -= 1;
                if self.left == 0 {
                    self.enter_attack();
                }
            }
            Stage::Attack => {
                self.level += self.attack_step;
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.enter_hold();
                }
            }
            Stage::Hold => {
                self.left -= 1;
                if self.left == 0 {
                    self.stage = Stage::Decay;
                }
            }
            Stage::Decay => {
                self.level = self.sustain + (self.level - self.sustain) * self.decay_mul;
                if (self.level - self.sustain).abs() < 1e-5 {
                    self.level = self.sustain;
                    self.stage = Stage::Sustain;
                }
            }
            Stage::Sustain => {}
            Stage::Release => {
                self.level *= self.release_mul;
                if self.level < SILENT {
                    self.level = 0.0;
                    self.stage = Stage::Done;
                }
            }
            Stage::Done => {}
        }
        out
    }

    /// Note-off: release from wherever the envelope is.
    pub fn release(&mut self) {
        if self.stage != Stage::Done {
            self.stage = if self.level < SILENT { Stage::Done } else { Stage::Release };
        }
    }

    /// Finished: the release has reached silence.
    pub fn done(&self) -> bool {
        self.stage == Stage::Done
    }

    pub fn releasing(&self) -> bool {
        self.stage == Stage::Release
    }

    pub fn level(&self) -> f32 {
        self.level
    }
}
