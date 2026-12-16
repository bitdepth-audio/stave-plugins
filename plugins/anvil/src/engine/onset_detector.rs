//! Pick onsets on the dry guitar: a fast peak follower against a slow
//! one. The slow follower is the adaptive threshold (a held chord
//! raises it, so only a new pick clears it); an absolute floor keeps
//! hum and noise from ever triggering, and a hold-off makes one pick
//! one onset. Fixed constants, no knob: the player picks, it hears.

/// Fast follower: catches the pick within a millisecond.
const FAST_ATTACK_SECONDS: f32 = 0.000_5;
const FAST_RELEASE_SECONDS: f32 = 0.015;
/// Slow follower: the level the pick has to jump above.
const SLOW_ATTACK_SECONDS: f32 = 0.040;
const SLOW_RELEASE_SECONDS: f32 = 0.150;
/// The fast follower must stand this far over the slow one (+6 dB).
const ONSET_RATIO: f32 = 2.0;
/// Nothing under −50 dBFS is a pick.
const ONSET_FLOOR: f32 = 0.003_162_3;
/// One onset per pick: a palm-muted sixteenth at 190 bpm is 79 ms.
const HOLD_OFF_SECONDS: f32 = 0.080;
/// Followers below this are zero (no subnormal tails in silence).
const FOLLOWER_FLUSH: f32 = 1e-20;

#[derive(Clone, Debug)]
pub struct OnsetDetector {
    fast_follower: f32,
    slow_follower: f32,
    fast_attack_coefficient: f32,
    fast_release_coefficient: f32,
    slow_attack_coefficient: f32,
    slow_release_coefficient: f32,
    hold_off_samples: u32,
    hold_off_remaining: u32,
}

fn one_pole_coefficient(time_constant_seconds: f32, sample_rate: f32) -> f32 {
    1.0 - (-1.0 / (time_constant_seconds * sample_rate)).exp()
}

impl OnsetDetector {
    pub fn new() -> Self {
        let mut detector = Self {
            fast_follower: 0.0,
            slow_follower: 0.0,
            fast_attack_coefficient: 0.0,
            fast_release_coefficient: 0.0,
            slow_attack_coefficient: 0.0,
            slow_release_coefficient: 0.0,
            hold_off_samples: 0,
            hold_off_remaining: 0,
        };
        detector.prepare(48_000.0);
        detector
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        let sample_rate = sample_rate.max(1.0);
        self.fast_attack_coefficient = one_pole_coefficient(FAST_ATTACK_SECONDS, sample_rate);
        self.fast_release_coefficient = one_pole_coefficient(FAST_RELEASE_SECONDS, sample_rate);
        self.slow_attack_coefficient = one_pole_coefficient(SLOW_ATTACK_SECONDS, sample_rate);
        self.slow_release_coefficient = one_pole_coefficient(SLOW_RELEASE_SECONDS, sample_rate);
        self.hold_off_samples = (HOLD_OFF_SECONDS * sample_rate).round() as u32;
        self.reset();
    }

    pub fn reset(&mut self) {
        self.fast_follower = 0.0;
        self.slow_follower = 0.0;
        self.hold_off_remaining = 0;
    }

    /// One dry sample in; true on the sample a pick is recognised.
    #[inline]
    pub fn process_sample(&mut self, input_sample: f32) -> bool {
        let magnitude = input_sample.abs();
        let follow = |follower: &mut f32, attack: f32, release: f32| {
            let coefficient = if magnitude > *follower { attack } else { release };
            *follower += coefficient * (magnitude - *follower);
            if *follower < FOLLOWER_FLUSH {
                *follower = 0.0;
            }
        };
        follow(
            &mut self.fast_follower,
            self.fast_attack_coefficient,
            self.fast_release_coefficient,
        );
        follow(
            &mut self.slow_follower,
            self.slow_attack_coefficient,
            self.slow_release_coefficient,
        );
        if self.hold_off_remaining > 0 {
            self.hold_off_remaining -= 1;
            return false;
        }
        let onset = self.fast_follower > ONSET_FLOOR
            && self.fast_follower > ONSET_RATIO * self.slow_follower;
        if onset {
            self.hold_off_remaining = self.hold_off_samples;
        }
        onset
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn onsets(signal: impl Iterator<Item = f32>) -> Vec<usize> {
        let mut detector = OnsetDetector::new();
        signal
            .enumerate()
            .filter_map(|(index, sample)| detector.process_sample(sample).then_some(index))
            .collect()
    }

    fn plucks(times_seconds: &[f32], amplitude: f32, total_seconds: f32) -> Vec<f32> {
        let sample_count = (total_seconds * 48_000.0) as usize;
        (0..sample_count)
            .map(|index| {
                let time = index as f32 / 48_000.0;
                times_seconds
                    .iter()
                    .filter(|start| time >= **start)
                    .map(|start| {
                        let age = time - start;
                        (core::f32::consts::TAU * 110.0 * age).sin() * amplitude * (-age * 6.0).exp()
                    })
                    .sum()
            })
            .collect()
    }

    #[test]
    fn each_pick_is_one_onset_near_its_attack() {
        let found = onsets(plucks(&[0.1, 0.6, 1.1], 0.3, 1.6).into_iter());
        assert_eq!(found.len(), 3, "{found:?}");
        for (onset, pick) in found.iter().zip([0.1f32, 0.6, 1.1]) {
            let lag_ms = (*onset as f32 / 48.0) - pick * 1000.0;
            assert!((0.0..3.0).contains(&lag_ms), "onset {lag_ms} ms after the pick");
        }
    }

    #[test]
    fn noise_and_held_notes_never_trigger() {
        let mut state = 0x1234_5678u32;
        let hiss = (0..96_000).map(move |_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state as f32 / u32::MAX as f32 - 0.5) * 0.004
        });
        assert!(onsets(hiss).is_empty());
        let held: Vec<f32> = (0..96_000)
            .map(|index| (core::f32::consts::TAU * 110.0 * index as f32 / 48_000.0).sin() * 0.3)
            .collect();
        assert_eq!(onsets(held.into_iter()).len(), 1, "a held note is one pick");
    }
}
