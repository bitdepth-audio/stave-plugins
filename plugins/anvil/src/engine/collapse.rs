//! COLLAPSE — Frippertronics that fall apart, one pick at a time.
//! The dry guitar's onsets each claim a voice; the voice records the
//! head's output for TIME seconds, then loops it while it collapses
//! over LIFE (see `collapse/voice.rs`). Eight voices; a ninth pick
//! steals the quietest. Every recording is allocated in `prepare`.
//!
//! ```text
//! dry input ─▶ onset detector ─┐
//! head out ──▶ history ring ───┴▶ voices ×8 ─▶ (left, right) sum
//! ```

mod voice;

use voice::{CollapseVoice, PendingStart, VoiceCharacter, VoiceState, RELEASE_SECONDS};

use super::onset_detector::OnsetDetector;

pub const VOICE_COUNT: usize = 8;
/// The longest recording a voice holds (TIME's top).
pub const MAXIMUM_CAPTURE_SECONDS: f32 = 8.0;
/// How much of the head's past is kept for a voice's pre-roll: a
/// steal's release plus the pre-roll, with room.
const HISTORY_SECONDS: f32 = 0.040;
/// Recorded from before the onset, so the detector's own lag never
/// clips the pick's attack.
const PRE_ROLL_SECONDS: f32 = 0.003;
/// The voices' re-voicing interval (gain, filter, rate, drive).
const REFRESH_INTERVAL: u32 = 16;

/// Small stereo spread per slot (equal-power pan positions in −1..1)
/// and each slot's own wow.
const PAN_POSITIONS: [f32; VOICE_COUNT] = [-0.30, 0.30, -0.15, 0.15, -0.22, 0.22, -0.08, 0.08];
const WOW_HERTZ: [f32; VOICE_COUNT] = [0.37, 0.43, 0.51, 0.31, 0.47, 0.41, 0.34, 0.55];

pub struct Collapse {
    voices: [CollapseVoice; VOICE_COUNT],
    detector: OnsetDetector,
    history: Vec<f32>,
    history_write: usize,
    sample_rate: f32,
    refresh_countdown: u32,
    was_enabled: bool,
    onset_count: u64,
}

fn character(slot: usize) -> VoiceCharacter {
    let angle = (PAN_POSITIONS[slot] + 1.0) * core::f32::consts::FRAC_PI_4;
    VoiceCharacter {
        left_gain: angle.cos() * core::f32::consts::SQRT_2,
        right_gain: angle.sin() * core::f32::consts::SQRT_2,
        wow_hertz: WOW_HERTZ[slot],
        wow_phase: slot as f32 * 1.7,
    }
}

impl Collapse {
    /// Unallocated: [`prepare`](Self::prepare) sizes the recordings.
    pub fn new() -> Self {
        Self {
            voices: core::array::from_fn(|slot| CollapseVoice::new(character(slot))),
            detector: OnsetDetector::new(),
            history: Vec::new(),
            history_write: 0,
            sample_rate: 48_000.0,
            refresh_countdown: 0,
            was_enabled: false,
            onset_count: 0,
        }
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(1.0);
        let capacity = (MAXIMUM_CAPTURE_SECONDS * self.sample_rate).ceil() as usize + 1;
        for voice in &mut self.voices {
            voice.prepare(self.sample_rate, capacity);
        }
        self.history.clear();
        self.history
            .resize(((HISTORY_SECONDS * self.sample_rate).ceil() as usize).max(4), 0.0);
        self.detector.prepare(self.sample_rate);
        self.onset_count = 0;
        self.reset();
    }

    pub fn reset(&mut self) {
        for voice in &mut self.voices {
            voice.reset();
        }
        self.detector.reset();
        self.history.fill(0.0);
        self.history_write = 0;
        self.refresh_countdown = 0;
        self.was_enabled = false;
    }

    /// Anything to do: on, or voices still sounding (switching off
    /// releases them).
    pub fn is_engaged(&self, enabled: bool) -> bool {
        enabled || self.voices.iter().any(CollapseVoice::is_active)
    }

    pub fn active_voice_count(&self) -> usize {
        self.voices.iter().filter(|voice| voice.is_active()).count()
    }

    pub fn onset_count(&self) -> u64 {
        self.onset_count
    }

    /// `length` history samples, oldest first, ending `skip` samples
    /// before the newest.
    fn history_tail(history: &[f32], write: usize, length: usize, skip: usize) -> impl Iterator<Item = f32> + '_ {
        let size = history.len();
        let length = length.min(size - skip);
        let end = write + size - skip;
        (0..length).map(move |offset| history[(end + size - length + offset) % size])
    }

    /// `waited` = frames since the onset already in the history and not
    /// recorded by the voice: 0 for a free voice (it records this frame
    /// itself), the release's length for a steal.
    fn start_voice(&mut self, slot: usize, capture_seconds: f32, life_seconds: f32, waited: usize) {
        let pre_roll = (PRE_ROLL_SECONDS * self.sample_rate).round() as usize + waited;
        let skip = usize::from(waited == 0);
        let (history, write) = (&self.history, self.history_write);
        let length = pre_roll.min(history.len() - skip);
        self.voices[slot].start(
            capture_seconds,
            life_seconds,
            Self::history_tail(history, write, length, skip),
            length,
        );
    }

    fn on_onset(&mut self, capture_seconds: f32, life_seconds: f32) {
        self.onset_count += 1;
        if let Some(slot) = self.voices.iter().position(|voice| voice.state == VoiceState::Idle) {
            self.start_voice(slot, capture_seconds, life_seconds, 0);
            return;
        }
        // Steal the quietest: it releases, then records (its pre-roll
        // reaches back over the release, so the pick is not lost).
        let slot = (0..VOICE_COUNT)
            .filter(|slot| self.voices[*slot].pending_start.is_none())
            .min_by(|a, b| self.voices[*a].level().total_cmp(&self.voices[*b].level()));
        if let Some(slot) = slot {
            let voice = &mut self.voices[slot];
            voice.release();
            voice.pending_start = Some(PendingStart { capture_seconds, life_seconds, waited: 0 });
        }
    }

    /// One frame: the dry input (for onsets) and the head's output
    /// (what is recorded). Returns the voices' (left, right) sum.
    #[inline]
    pub fn process_frame(
        &mut self,
        dry_sample: f32,
        head_sample: f32,
        enabled: bool,
        capture_seconds: f32,
        life_seconds: f32,
    ) -> (f32, f32) {
        if enabled != self.was_enabled {
            self.was_enabled = enabled;
            if enabled {
                self.detector.reset();
            } else {
                for voice in &mut self.voices {
                    voice.release();
                    voice.pending_start = None;
                }
            }
        }
        let history_length = self.history.len();
        self.history[self.history_write] = head_sample;
        self.history_write = (self.history_write + 1) % history_length;

        if enabled && self.detector.process_sample(dry_sample) {
            self.on_onset(capture_seconds, life_seconds);
        }
        let refresh = self.refresh_countdown == 0;
        self.refresh_countdown = if refresh { REFRESH_INTERVAL - 1 } else { self.refresh_countdown - 1 };

        let (mut left, mut right) = (0.0f32, 0.0f32);
        for slot in 0..VOICE_COUNT {
            let voice = &mut self.voices[slot];
            if refresh && voice.is_active() {
                voice.refresh();
            }
            let (voice_left, voice_right) = voice.process_sample(head_sample);
            left += voice_left;
            right += voice_right;
            if let Some(mut pending) = voice.pending_start {
                pending.waited += 1;
                voice.pending_start = Some(pending);
                if voice.state == VoiceState::Idle {
                    self.start_voice(slot, pending.capture_seconds, pending.life_seconds, pending.waited);
                }
            }
        }
        (left, right)
    }
}

/// The longest a steal waits (for the history ring to cover it).
const _: () = assert!(PRE_ROLL_SECONDS + RELEASE_SECONDS < HISTORY_SECONDS);
