//! DROP — the drop-tune pedal in front of the head: the guitar shifted
//! down 1–7 semitones or an octave, polyphonically (chords stay
//! chords), before the 808, TIGHT and the tubes. BLEND mixes the dry
//! guitar back in (time-aligned), for octave doubling. Off, the stage
//! is skipped: the head hears the guitar untouched, bit for bit.

mod spectral_shifter;

use spectral_shifter::SpectralShifter;

use super::onset_detector::OnsetDetector;

/// Switching DROP in or out crossfades the pedal over this long.
const SWITCH_SECONDS: f32 = 0.010;
/// TRANSIENT COPY: a pick's first few milliseconds are the dry pick
/// (shorter than one period of a low string, so they carry no pitch),
/// crossfaded into the shifter's output — whose partials need the
/// analysis window to fill before they reach full level. The shifter's
/// delay is the lookahead: the pick is detected before it is played.
const TRANSIENT_LEAD_SECONDS: f32 = 0.0015;
const TRANSIENT_HOLD_SECONDS: f32 = 0.003;
const TRANSIENT_FADE_SECONDS: f32 = 0.005;

/// One pedal a channel. While both have heard the same guitar since they
/// were last equal (prepared, reset, or both out of the path) and hear
/// the same sample again, the first runs alone: the second would compute
/// its bits. When the channels first differ, the second takes a copy of
/// the first's state (in place, no allocation) and they run apart.
pub struct DropPedals {
    tuners: [DropTuner; 2],
    in_step: bool,
}

impl DropPedals {
    pub fn new() -> Self {
        Self { tuners: [DropTuner::new(), DropTuner::new()], in_step: true }
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        for tuner in &mut self.tuners {
            tuner.prepare(sample_rate);
        }
        self.in_step = true;
    }

    pub fn reset(&mut self) {
        for tuner in &mut self.tuners {
            tuner.reset();
        }
        self.in_step = true;
    }

    pub fn latency(&self) -> usize {
        self.tuners[0].latency()
    }

    /// One frame: `inputs[..channels]` through the pedals (each passes
    /// its input untouched while out of the path).
    #[inline]
    pub fn process_frame(
        &mut self,
        inputs: [f32; 2],
        channels: usize,
        semitones: Option<f32>,
        blend: f32,
    ) -> [f32; 2] {
        if !self.tuners[..channels].iter().any(|tuner| tuner.is_engaged(semitones)) {
            // Out of the path, a pedal is its reset state: a pair out of
            // the path is in step again.
            self.in_step = self.in_step || channels == 2;
            return inputs;
        }
        if channels == 2 && self.in_step {
            if inputs[0].to_bits() == inputs[1].to_bits() {
                let output = self.tuners[0].process_sample(inputs[0], semitones, blend);
                return [output, output];
            }
            let [first, second] = &mut self.tuners;
            second.copy_state_from(first);
        }
        self.in_step = false;
        let mut outputs = inputs;
        for (output, tuner) in outputs[..channels].iter_mut().zip(&mut self.tuners) {
            if tuner.is_engaged(semitones) {
                *output = tuner.process_sample(*output, semitones, blend);
            }
        }
        outputs
    }
}

pub struct DropTuner {
    shifter: SpectralShifter,
    detector: OnsetDetector,
    /// The dry guitar, delayed to line up with the shifted one.
    dry_delay: Vec<f32>,
    dry_delay_position: usize,
    /// 0 = out of the path, 1 = in it; ramps when switched.
    engagement: f32,
    engagement_step: f32,
    /// Samples until a detected pick reaches the output (`None`: none due).
    transient_countdown: Option<usize>,
    /// The dry pick's weight in the shifted path, and its timing.
    transient_weight: f32,
    transient_hold: usize,
    transient_hold_samples: usize,
    transient_fade_step: f32,
    transient_lead_samples: usize,
}

impl DropTuner {
    pub fn new() -> Self {
        Self {
            shifter: SpectralShifter::new(),
            detector: OnsetDetector::new(),
            dry_delay: Vec::new(),
            dry_delay_position: 0,
            engagement: 0.0,
            engagement_step: 1.0,
            transient_countdown: None,
            transient_weight: 0.0,
            transient_hold: 0,
            transient_hold_samples: 0,
            transient_fade_step: 1.0,
            transient_lead_samples: 0,
        }
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.shifter.prepare(sample_rate);
        self.detector.prepare(sample_rate);
        self.dry_delay.clear();
        self.dry_delay.resize(self.shifter.latency().max(1), 0.0);
        self.engagement_step = 1.0 / (SWITCH_SECONDS * sample_rate).max(1.0);
        self.transient_hold_samples = (TRANSIENT_HOLD_SECONDS * sample_rate) as usize;
        self.transient_fade_step = 1.0 / (TRANSIENT_FADE_SECONDS * sample_rate).max(1.0);
        self.transient_lead_samples = (TRANSIENT_LEAD_SECONDS * sample_rate) as usize;
        self.reset();
    }

    pub fn reset(&mut self) {
        self.shifter.reset();
        self.detector.reset();
        self.dry_delay.fill(0.0);
        self.dry_delay_position = 0;
        self.engagement = 0.0;
        self.transient_countdown = None;
        self.transient_weight = 0.0;
        self.transient_hold = 0;
    }

    /// Become a copy of `other` (prepared at the same rate) without
    /// allocating.
    fn copy_state_from(&mut self, other: &Self) {
        self.shifter.copy_state_from(&other.shifter);
        self.detector.clone_from(&other.detector);
        self.dry_delay.copy_from_slice(&other.dry_delay);
        self.dry_delay_position = other.dry_delay_position;
        self.engagement = other.engagement;
        self.engagement_step = other.engagement_step;
        self.transient_countdown = other.transient_countdown;
        self.transient_weight = other.transient_weight;
        self.transient_hold = other.transient_hold;
        self.transient_hold_samples = other.transient_hold_samples;
        self.transient_fade_step = other.transient_fade_step;
        self.transient_lead_samples = other.transient_lead_samples;
    }

    /// Samples of delay while the pedal is in the path.
    pub fn latency(&self) -> usize {
        self.shifter.latency()
    }

    /// Whether this stage runs at all: on, or still fading out.
    pub fn is_engaged(&self, semitones: Option<f32>) -> bool {
        semitones.is_some() || self.engagement > 0.0
    }

    /// One sample. `semitones` is the drop (negative), `None` = off;
    /// `blend` 1 = all shifted.
    #[inline]
    pub fn process_sample(&mut self, input_sample: f32, semitones: Option<f32>, blend: f32) -> f32 {
        if let Some(semitones) = semitones {
            self.shifter.set_ratio((semitones / 12.0).exp2());
            self.engagement = (self.engagement + self.engagement_step).min(1.0);
        } else {
            self.engagement = (self.engagement - self.engagement_step).max(0.0);
        }
        let onset = self.detector.process_sample(input_sample);
        if onset {
            // The pick (already ~1 ms old) plays one delay from now; open
            // a little before it.
            self.transient_countdown =
                Some(self.shifter.latency().saturating_sub(self.transient_lead_samples));
        }
        let shifted = self.shifter.tick(input_sample, onset);
        let delayed_dry = self.dry_delay[self.dry_delay_position];
        self.dry_delay[self.dry_delay_position] = input_sample;
        self.dry_delay_position = (self.dry_delay_position + 1) % self.dry_delay.len();
        match self.transient_countdown {
            Some(0) => {
                self.transient_countdown = None;
                self.transient_weight = 1.0;
                self.transient_hold = self.transient_hold_samples;
            }
            Some(remaining) => self.transient_countdown = Some(remaining - 1),
            None => {}
        }
        if self.transient_hold > 0 {
            self.transient_hold -= 1;
        } else {
            self.transient_weight = (self.transient_weight - self.transient_fade_step).max(0.0);
        }
        let shifted = shifted + self.transient_weight * (delayed_dry - shifted);
        let pedal = delayed_dry + blend * (shifted - delayed_dry);
        let output = input_sample + self.engagement * (pedal - input_sample);
        if self.engagement == 0.0 {
            // Fully out: the next switch-in starts from a clean pedal.
            self.reset();
        }
        output
    }
}
