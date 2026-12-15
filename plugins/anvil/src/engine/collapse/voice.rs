//! One collapsing loop: it records the head for TIME seconds from its
//! pick, then plays that recording round and round while it dies —
//! quieter each pass (−60 dB at LIFE), darker (a one-pole closing to
//! 900 Hz), slower (the tape sagging a semitone, with a slow wow) and
//! dirtier (a saturation that grows). Every voice keeps its own clock,
//! so each pick decays on its own life.

/// The loop seam's crossfade.
pub const SEAM_SECONDS: f32 = 0.010;
/// How long a voice takes to go quiet once it ends (or is stolen).
pub const RELEASE_SECONDS: f32 = 0.020;
/// Where the closing lowpass ends at the end of a life.
const CLOSED_CUTOFF_HZ: f32 = 900.0;
/// The tape's sag over a life, semitones.
const SAG_SEMITONES: f32 = 1.0;
/// The wow's depth, cents.
const WOW_CENTS: f32 = 4.0;
/// The level a voice reaches at LIFE.
const LIFE_END_DB: f32 = -60.0;
/// A voice whose output would sit below this (dBFS) is over.
const SILENT_LEVEL: f32 = 2.511_886_4e-4; // −72 dBFS
/// The saturation's drive at the end of a life (1 = clean).
const END_DRIVE: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceState {
    Idle,
    Capturing,
    Looping,
    Releasing,
}

/// The per-voice character, fixed by its slot: where it sits in the
/// stereo field and how its wow moves.
#[derive(Clone, Copy, Debug)]
pub struct VoiceCharacter {
    pub left_gain: f32,
    pub right_gain: f32,
    pub wow_hertz: f32,
    pub wow_phase: f32,
}

#[derive(Clone, Debug)]
pub struct CollapseVoice {
    buffer: Vec<f32>,
    pub state: VoiceState,
    character: VoiceCharacter,
    sample_rate: f32,
    /// The recording's length, and the loop's (the recording less one seam).
    capture_length: usize,
    loop_length: usize,
    seam_length: usize,
    write_index: usize,
    read_position: f32,
    /// Samples since the pick.
    age: u32,
    life_samples: u32,
    life_seconds: f32,
    captured_energy: f32,
    /// The control-rate state (refreshed every [`refresh`](Self::refresh)).
    gain: f32,
    lowpass_coefficient: f32,
    read_rate: f32,
    drive: f32,
    saturation_amount: f32,
    lowpass_state: f32,
    release_gain: f32,
    release_step: f32,
    /// A steal waiting for this voice's release to finish.
    pub pending_start: Option<PendingStart>,
}

#[derive(Clone, Copy, Debug)]
pub struct PendingStart {
    pub capture_seconds: f32,
    pub life_seconds: f32,
    /// Samples since the onset that claimed this voice.
    pub waited: usize,
}

/// The cheap soft clip: unity slope at zero, ±1 from |v| = 3.
#[inline]
fn soft_clip(value: f32) -> f32 {
    let value = value.clamp(-3.0, 3.0);
    value * (27.0 + value * value) / (27.0 + 9.0 * value * value)
}

impl CollapseVoice {
    pub fn new(character: VoiceCharacter) -> Self {
        Self {
            buffer: Vec::new(),
            state: VoiceState::Idle,
            character,
            sample_rate: 48_000.0,
            capture_length: 0,
            loop_length: 0,
            seam_length: 0,
            write_index: 0,
            read_position: 0.0,
            age: 0,
            life_samples: 0,
            life_seconds: 1.0,
            captured_energy: 0.0,
            gain: 0.0,
            lowpass_coefficient: 1.0,
            read_rate: 1.0,
            drive: 1.0,
            saturation_amount: 0.0,
            lowpass_state: 0.0,
            release_gain: 1.0,
            release_step: 0.0,
            pending_start: None,
        }
    }

    /// Allocate the recording (`capacity` samples). Never called from `process`.
    pub fn prepare(&mut self, sample_rate: f32, capacity: usize) {
        self.sample_rate = sample_rate;
        self.buffer.clear();
        self.buffer.resize(capacity, 0.0);
        self.seam_length = ((SEAM_SECONDS * sample_rate).round() as usize).max(1);
        self.release_step = 1.0 / (RELEASE_SECONDS * sample_rate).max(1.0);
        self.reset();
    }

    pub fn reset(&mut self) {
        self.state = VoiceState::Idle;
        self.pending_start = None;
        self.lowpass_state = 0.0;
        self.release_gain = 1.0;
    }

    pub fn is_active(&self) -> bool {
        self.state != VoiceState::Idle
    }

    /// The level this voice plays at now (what a steal compares).
    pub fn level(&self) -> f32 {
        let captured_rms = match self.state {
            VoiceState::Idle => return 0.0,
            VoiceState::Capturing => {
                (self.captured_energy / self.write_index.max(1) as f32).sqrt()
            }
            _ => (self.captured_energy / self.capture_length.max(1) as f32).sqrt(),
        };
        captured_rms * self.gain * self.release_gain
    }

    /// Start recording: `pre_roll` is the head's history up to now
    /// (oldest first), copied in so the pick's own attack is kept.
    pub fn start(&mut self, capture_seconds: f32, life_seconds: f32, pre_roll: impl Iterator<Item = f32>, pre_roll_length: usize) {
        let capacity = self.buffer.len();
        let minimum = 2 * self.seam_length + 2;
        self.capture_length = ((capture_seconds * self.sample_rate).round() as usize)
            .clamp(minimum.min(capacity), capacity);
        self.loop_length = self.capture_length.saturating_sub(self.seam_length).max(1);
        self.write_index = 0;
        self.captured_energy = 0.0;
        for sample in pre_roll.take(pre_roll_length.min(self.capture_length)) {
            self.buffer[self.write_index] = sample;
            self.captured_energy += sample * sample;
            self.write_index += 1;
        }
        self.age = self.write_index as u32;
        self.life_seconds = life_seconds;
        self.life_samples = (life_seconds * self.sample_rate) as u32;
        self.read_position = 0.0;
        self.lowpass_state = 0.0;
        self.release_gain = 1.0;
        self.pending_start = None;
        self.state = VoiceState::Capturing;
        self.refresh();
    }

    pub fn release(&mut self) {
        if self.state != VoiceState::Idle {
            self.state = VoiceState::Releasing;
        }
    }

    /// The control-rate update: where in its life the voice is.
    pub fn refresh(&mut self) {
        let life_fraction = (self.age as f32 / self.life_samples.max(1) as f32).min(1.0);
        self.gain = 10f32.powf(LIFE_END_DB / 20.0 * life_fraction);
        let open_cutoff_hz = self.sample_rate;
        let cutoff_hz = open_cutoff_hz * (CLOSED_CUTOFF_HZ / open_cutoff_hz).powf(life_fraction);
        self.lowpass_coefficient =
            1.0 - (-core::f32::consts::TAU * cutoff_hz / self.sample_rate).exp();
        let seconds = self.age as f32 / self.sample_rate;
        let wow = (core::f32::consts::TAU * self.character.wow_hertz * seconds
            + self.character.wow_phase)
            .sin()
            * WOW_CENTS
            / 1200.0;
        self.read_rate = (-(SAG_SEMITONES * life_fraction) / 12.0 + wow).exp2();
        self.drive = 1.0 + (END_DRIVE - 1.0) * life_fraction;
        self.saturation_amount = life_fraction;
        if self.state == VoiceState::Looping {
            let captured_rms =
                (self.captured_energy / self.capture_length.max(1) as f32).sqrt();
            if self.age >= self.life_samples || captured_rms * self.gain < SILENT_LEVEL {
                self.state = VoiceState::Releasing;
            }
        }
    }

    #[inline]
    fn read(&self, position: f32) -> f32 {
        let index = position as usize;
        let fraction = position - index as f32;
        let last = self.capture_length - 1;
        let first_sample = self.buffer[index.min(last)];
        let second_sample = self.buffer[(index + 1).min(last)];
        first_sample + fraction * (second_sample - first_sample)
    }

    /// One sample: `head_sample` is the head's output (recorded while
    /// capturing). Returns the voice's (left, right).
    #[inline]
    pub fn process_sample(&mut self, head_sample: f32) -> (f32, f32) {
        match self.state {
            VoiceState::Idle => return (0.0, 0.0),
            VoiceState::Capturing => {
                self.buffer[self.write_index] = head_sample;
                self.captured_energy += head_sample * head_sample;
                self.write_index += 1;
                self.age += 1;
                if self.write_index >= self.capture_length {
                    self.state = VoiceState::Looping;
                }
                return (0.0, 0.0);
            }
            VoiceState::Looping | VoiceState::Releasing => {}
        }
        let position = self.read_position;
        let seam = self.seam_length as f32;
        let looped = if position < seam {
            // The seam: the recording's tail (continuing the last pass)
            // fades into its head.
            let fade_in = position / seam;
            self.read(position + self.loop_length as f32) * (1.0 - fade_in)
                + self.read(position) * fade_in
        } else {
            self.read(position)
        };
        self.read_position += self.read_rate;
        if self.read_position >= self.loop_length as f32 {
            self.read_position -= self.loop_length as f32;
        }
        self.lowpass_state += self.lowpass_coefficient * (looped - self.lowpass_state);
        let filtered = self.lowpass_state;
        let saturated = filtered
            + self.saturation_amount * (soft_clip(self.drive * filtered) / self.drive - filtered);
        self.age = self.age.saturating_add(1);
        if self.state == VoiceState::Releasing {
            self.release_gain -= self.release_step;
            if self.release_gain <= 0.0 {
                self.release_gain = 0.0;
                self.state = VoiceState::Idle;
                self.lowpass_state = 0.0;
                return (0.0, 0.0);
            }
        }
        let output = saturated * self.gain * self.release_gain;
        (output * self.character.left_gain, output * self.character.right_gain)
    }

    #[cfg(test)]
    pub fn life_seconds(&self) -> f32 {
        self.life_seconds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn character() -> VoiceCharacter {
        VoiceCharacter { left_gain: 1.0, right_gain: 1.0, wow_hertz: 0.5, wow_phase: 0.0 }
    }

    #[test]
    fn a_voice_is_quiet_by_its_life_and_dies() {
        let mut voice = CollapseVoice::new(character());
        voice.prepare(48_000.0, 48_000 * 8);
        voice.start(0.5, 3.0, core::iter::empty(), 0);
        assert_eq!(voice.life_seconds(), 3.0);
        let mut last_loud = 0usize;
        for index in 0..48_000 * 4 {
            if index % 16 == 0 {
                voice.refresh();
            }
            let input = (core::f32::consts::TAU * 220.0 * index as f32 / 48_000.0).sin() * 0.5;
            let (left, _) = voice.process_sample(input);
            assert!(left.is_finite());
            if left.abs() > 1e-4 {
                last_loud = index;
            }
        }
        assert!(!voice.is_active());
        let last_loud_seconds = last_loud as f32 / 48_000.0;
        assert!((2.0..3.05).contains(&last_loud_seconds), "{last_loud_seconds}");
    }
}
