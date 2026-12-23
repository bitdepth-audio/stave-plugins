//! Anvil's product-specific amplifier composition.
//!
//! ```text
//! engine.rs              orchestration (resolve → apply → render)
//! parallel_amplifier.rs  blend between complete amplifier topologies
//! parallel_amplifier/    nonlinear branch and split-band topology
//! output_conditioner.rs  post-amplifier response and bandwidth
//! drop_tune.rs           the polyphonic drop-tune pedal in front (DROP)
//! collapse.rs            per-pick collapsing loops of the head (COLLAPSE)
//! onset_detector.rs      pick onsets on the dry input
//! ```
//! Path per lane: (DROP on) the drop-tune pedal → input high-pass → difference-tone generation → parallel
//! amplifier → high-band limiting → passive tone stack → output conditioner,
//! then (COLLAPSE on) the loops are added before the output level, and
//! (CAB on) the whole goes through the cabinet (cab.rs). The cab is
//! linear, so it runs on the output after the level: off, the output is
//! the head's, bit for bit.
//! Reusable mechanisms live in stave-dsp; this topology stays concrete because
//! it is Anvil's product design.

use stave::dsp::Slew;
use stave::prelude::*;

mod collapse;
mod difference_tone;
mod drop_tune;
mod high_band_limiter;
mod onset_detector;
mod output_conditioner;
mod parallel_amplifier;
mod tone_section;

use collapse::Collapse;
use difference_tone::DifferenceToneGenerator;
use drop_tune::DropPedals;
use high_band_limiter::HighBandLimiter;
use output_conditioner::OutputConditioner;
use parallel_amplifier::{ParallelAmplifier, SettledSupply};
pub use parallel_amplifier::RcCoupledTriodeCascade;
use tone_section::ToneSection;

use crate::controls::{
    resolve_engine_settings, AmplifierSettings, AnvilDesign, InputSettings, LastAppliedSettings,
    OutputSettings, Panel, PanelControlValues, ToneSettings,
};
use cab::{CabStage, Loader};
use crate::params::AnvilParameters;

#[derive(Clone)]
struct ProcessingLane {
    input_highpass_filter: Biquad,
    difference_tone_generator: DifferenceToneGenerator,
    /// Post-parallel amplifier slew (field-ratified in the SMOOTH pair): big
    /// fast swings round, small ones pass — level-dependent
    /// transient smoothing, the Miller-physics cousin.
    slew_limiter: Slew,
    previous_amplifier_output: f32,
    // THE OVERSAMPLER IS GONE (field-ratified 2026-08-06): measured
    // at the ratified voice, the 2x kernel bought 2 dB of alias
    // floor (-45.8 vs -43.8 dBc worst inharmonic, 3.5 kHz probe at
    // 44.1k) for ~45% of the plugin's CPU — the ADAA curves ARE
    // the antialiasing. The parallel amplifier runs at the host rate; zero
    // latency came with it.
    parallel_amplifier: ParallelAmplifier,
    high_band_limiter: HighBandLimiter,
    tone_section: ToneSection,
    output_conditioner: OutputConditioner,
}

/// REGEN (movement rail): a whisper of the parallel amplifier's own output fed
/// back to its input — the guitarist standing near the cab, dosed.
/// The one mechanism the field's ear kept naming ("feels like
/// feedback"). <= -99 = off, bit-identical.
const AMPLIFIER_FEEDBACK_DB: f32 = -100.0;

/// Anvil's observation points, out to the bench and the face.
#[derive(Taps)]
pub struct AnvilTaps {
    /// The compile timestamp (build.rs): a bench measurement without a
    /// fresh stamp is fiction — the poisoned-measurement day's law.
    pub build: Tap,
    pub classic_out_db: Tap,
    pub low_out_db: Tap,
    pub high_out_db: Tap,
    pub pair_in_db: Tap,
    pub draw: Tap,
    pub v_min: Tap,
    pub v_max: Tap,
    pub draw_mean: Tap,
    /// COLLAPSE voices sounding (or recording) at the block's end.
    pub collapse_voices: Tap,
    /// Picks COLLAPSE has recognised since `prepare`.
    pub collapse_onsets: Tap,
    /// Counts the cab loader's changes (a response built, a file that
    /// failed), so the CAB page repaints.
    pub cab: Tap,
}

/// The plugin: the panel, its glides, and the amplifier they drive.
pub struct Anvil {
    taps: AnvilTaps,
    parameters: Arc<AnvilParameters>,
    amplifier: Amplifier,
    /// The amplifier as `prepare` settled it: `reset` copies it back
    /// rather than re-settling on the audio thread.
    settled: Amplifier,
    panel: Panel,
    input_level: Smoother,
    output_level: Smoother,
    /// COLLAPSE: its own loops of the head's output, after the amplifier.
    /// Not part of [`Amplifier`]: its recordings are never cloned.
    collapse: Collapse,
    collapse_mix: Smoother,
    /// DROP: one pedal a channel, in front of the head. Outside
    /// [`Amplifier`] too (its frames are never cloned on reset).
    drop_tuners: DropPedals,
    drop_blend: Smoother,
    /// CAB: the cabinet after everything, and its glides.
    cab: CabStage,
    cab_mix: Smoother,
    cab_low_cut: Smoother,
    cab_high_cut: Smoother,
    /// What the amplifier costs a block (`amp_ns_per_sample`,
    /// `amp_load`). Input conditioning, difference tones, the parallel
    /// amplifier, the band limiter, tone stack and output conditioner
    /// run one after another inside a single per-sample loop (each
    /// stage feeds the next, and the amplifier's output feeds back), so
    /// the loop is the one stage the perf check can name.
    cost: CostTaps,
    /// Last: stopped and joined after everything it feeds.
    _cab_loader: Loader,
}

/// The panel re-resolves into the amplifier this often while it moves:
/// a 20 ms glide steps under −30 dB per interval.
const CONTROL_INTERVAL: usize = 16;

/// The lanes and the settings last applied to them.
#[derive(Clone)]
struct Amplifier {
    sample_rate: f32,
    lanes: PerChannel<ProcessingLane, 2>,
    design: AnvilDesign,
    last_input_settings: LastAppliedSettings<InputSettings>,
    last_difference_tone_injection_amount: LastAppliedSettings<f32>,
    last_amplifier_settings: LastAppliedSettings<AmplifierSettings>,
    last_tone_settings: LastAppliedSettings<ToneSettings>,
    last_output_settings: LastAppliedSettings<OutputSettings>,
    /// Computed makeup: the parallel amplifier reports its small-signal
    /// gain and saturated ceiling, so the expected output for the
    /// reference input is min(input + gain, ceiling), and makeup is the
    /// target minus that.
    makeup_gain: f32,
    /// The lanes have heard the same samples since they were last made
    /// equal (prepare, settle, reset), so the second would compute the
    /// first's bits: while that holds and both hear the same sample
    /// again, only the first runs, and the second is brought up to date
    /// (a copy) when the inputs first differ. A mono guitar on a stereo
    /// track costs one lane, not two.
    lanes_in_step: bool,
}

impl Amplifier {
    /// Prepare every lane at `sample_rate`, then [`settle`](Self::settle)
    /// it for `panel`. The lanes are built alike and settle on silence,
    /// so they reach the same state: the first is prepared and the
    /// others are copies of it.
    fn prepare(&mut self, sample_rate: f32, panel: PanelControlValues) {
        self.sample_rate = sample_rate;
        let settled_supply = SettledSupply::at(sample_rate);
        let (lane, others) = self.lanes.pair_mut();
        // Cleared first: the operating point must not depend on what
        // the lane last played.
        lane.input_highpass_filter.reset();
        lane.difference_tone_generator.reset();
        lane.slew_limiter.reset();
        lane.parallel_amplifier.reset();
        lane.high_band_limiter.reset();
        lane.tone_section.reset();
        lane.output_conditioner.reset();
        lane.input_highpass_filter.prepare(sample_rate);
        lane.difference_tone_generator.prepare(sample_rate);
        lane.slew_limiter.prepare(sample_rate);
        lane.parallel_amplifier.prepare(
            sample_rate,
            self.design.power_pair_cold_bias_volts,
            &settled_supply,
        );
        lane.high_band_limiter.prepare(sample_rate);
        lane.tone_section.prepare(sample_rate);
        lane.output_conditioner.prepare(sample_rate);
        lane.previous_amplifier_output = 0.0;
        others.clone_from(lane);
        self.settle(panel);
    }

    /// Voice every lane for `panel` and settle it at its real operating
    /// point (bias, blocking, cathode, supply), so silence in is silence
    /// out from the first block: run until the output stays under 1e-5
    /// for 256 samples, at most one second. Every lane is voiced alike
    /// and fed the same silence, so one is run and copied to the others.
    fn settle(&mut self, panel: PanelControlValues) {
        self.last_input_settings.reset();
        self.last_difference_tone_injection_amount.reset();
        self.last_amplifier_settings.reset();
        self.last_tone_settings.reset();
        self.last_output_settings.reset();
        self.apply(panel);
        let sample_rate = self.sample_rate;
        let (lane, others) = self.lanes.pair_mut();
        let mut quiet = 0u32;
        for _ in 0..sample_rate as usize {
            quiet = if process_lane_sample(lane, 0.0).abs() < 1e-5 {
                quiet + 1
            } else {
                0
            };
            if quiet >= 256 {
                break;
            }
        }
        others.clone_from(lane);
        self.lanes_in_step = true;
    }

    /// One frame through the lanes: `inputs[..channels]` in, the lanes'
    /// outputs out (before the output gain).
    #[inline]
    fn process_frame(&mut self, inputs: [f32; 2], channels: usize) -> [f32; 2] {
        if channels == 2 && self.lanes_in_step {
            if inputs[0].to_bits() == inputs[1].to_bits() {
                let output = process_lane_sample(&mut self.lanes[0], inputs[0]);
                return [output, output];
            }
            let (lane, other) = self.lanes.pair_mut();
            other.clone_from(lane);
        }
        // Lanes that run apart (or one lane alone) are no longer known equal.
        self.lanes_in_step = false;
        let mut outputs = [0.0f32; 2];
        for channel_index in 0..channels {
            outputs[channel_index] =
                process_lane_sample(&mut self.lanes[channel_index], inputs[channel_index]);
        }
        outputs
    }

    fn apply(&mut self, panel: PanelControlValues) {
        let settings = resolve_engine_settings(panel, &self.design);
        let input_settings_changed = self.last_input_settings.has_changed(settings.input);
        let difference_tone_settings_changed = self
            .last_difference_tone_injection_amount
            .has_changed(settings.difference_tone_injection_amount);
        let amplifier_settings_changed =
            self.last_amplifier_settings.has_changed(settings.amplifier);
        let tone_settings_changed = self.last_tone_settings.has_changed(settings.tone);
        let output_settings_changed = self
            .last_output_settings
            .has_changed(settings.output_conditioner);

        for processing_lane in self.lanes.iter_mut() {
            if input_settings_changed {
                processing_lane.input_highpass_filter.set(FilterSpec::Highpass {
                    frequency: hz(settings.input.highpass_cutoff_hz),
                    q: 0.71,
                });
            }
            if difference_tone_settings_changed {
                processing_lane
                    .difference_tone_generator
                    .set_injection_amount(settings.difference_tone_injection_amount);
            }
            if input_settings_changed || amplifier_settings_changed {
                processing_lane
                    .parallel_amplifier
                    .apply_settings(settings.amplifier, settings.input);
            }
            if tone_settings_changed {
                processing_lane.tone_section.apply_settings(settings.tone);
            }
            if output_settings_changed {
                processing_lane
                    .output_conditioner
                    .apply_settings(settings.output_conditioner);
            }
        }
        if amplifier_settings_changed || tone_settings_changed {
            let expected_amplifier_output_db = self.lanes[0]
                .parallel_amplifier
                .expected_output_level_db(self.design.reference_input_level_db);
            let tone_section_level_compensation_gain =
                self.lanes[0].tone_section.level_compensation_gain();
            self.makeup_gain = db_to_amp(
                (self.design.target_output_level_db - expected_amplifier_output_db)
                    .clamp(-40.0, 60.0),
            ) * tone_section_level_compensation_gain;
        }
    }
}

#[inline]
fn process_lane_sample(processing_lane: &mut ProcessingLane, input_sample: f32) -> f32 {
    let conditioned_input = processing_lane.input_highpass_filter.tick(input_sample)
        + if AMPLIFIER_FEEDBACK_DB > -99.0 {
            db_to_amp(AMPLIFIER_FEEDBACK_DB) * processing_lane.previous_amplifier_output
        } else {
            0.0
        };
    let generated_input = processing_lane
        .difference_tone_generator
        .process_sample(conditioned_input);
    let unbounded_amplifier_output = processing_lane
        .parallel_amplifier
        .process_sample(generated_input);
    let amplifier_output = processing_lane
        .high_band_limiter
        .process_sample(unbounded_amplifier_output);
    processing_lane.previous_amplifier_output = amplifier_output;
    let slew_limited_output =
        processing_lane.slew_limiter.tick(amplifier_output);
    let tone_stack_output = processing_lane
        .tone_section
        .process_sample(slew_limited_output);
    processing_lane
        .output_conditioner
        .process_sample(tone_stack_output)
}

impl Plugin for Anvil {
    const INFO: Info = Info {
        id: "audio.bitdepth.anvil.vst3",
        name: "Anvil",
        vendor: "Bitdepth Audio",
        url: "",
        description: "The impossible metalcore head.",
        features: &[Feature::AudioEffect, Feature::Stereo],
        ..Info::EFFECT
    };
    /// Parallel triode cascades, push-pull power and per-band
    /// saturation a lane: at the worst knobs ~2350 ns a sample a
    /// channel on the x86_64 build host; twice that leaves a slower
    /// machine room.
    const CPU_BUDGET: Budget = Budget::per_channel(4_700.0);
    /// 1: the tone stack's bass/mid/treble moved from dB to knob
    /// positions (0–10). 2: the cab; a session from before it loads with
    /// CAB off (see `load`).
    const STATE_VERSION: u32 = 2;
    type Params = AnvilParameters;

    fn controls(params: &Self::Params) -> stave::Controls {
        stave::Controls::from_params(params)
    }

    fn new(parameters: &Arc<AnvilParameters>, telemetry: &Telemetry) -> Self {
        let taps = AnvilTaps::new(telemetry);
        let cab_changes = Tap::register(telemetry, AnvilTaps::CAB);
        // The render self-identifies: `build` = compile timestamp.
        taps.build
            .set(env!("STAVE_BUILD_STAMP").parse::<f64>().unwrap_or(0.0));
        // Every lane is built alike: one is built (its tube tables are
        // the cost) and the others are copies of it.
        let lane = ProcessingLane {
            input_highpass_filter: Biquad::passthrough(),
            difference_tone_generator: DifferenceToneGenerator::new(),
            slew_limiter: Slew::new(8.0, 8.0),
            previous_amplifier_output: 0.0,
            parallel_amplifier: ParallelAmplifier::new(),
            high_band_limiter: HighBandLimiter::new(),
            tone_section: ToneSection::new(),
            output_conditioner: OutputConditioner::new(),
        };
        let amplifier = Amplifier {
                sample_rate: 48_000.0,
                lanes: PerChannel::new(|_| lane.clone()),
                design: AnvilDesign::default(),
                last_input_settings: LastAppliedSettings::new(),
                last_difference_tone_injection_amount: LastAppliedSettings::new(),
                last_amplifier_settings: LastAppliedSettings::new(),
                last_tone_settings: LastAppliedSettings::new(),
                last_output_settings: LastAppliedSettings::new(),
                makeup_gain: 1.0,
                lanes_in_step: true,
            };
        Self {
            taps,
            settled: amplifier.clone(),
            amplifier,
            panel: Panel::new(parameters),
            input_level: Smoother::new(&parameters.input_level),
            output_level: Smoother::new(&parameters.output_level),
            collapse: Collapse::new(),
            collapse_mix: Smoother::new(&parameters.collapse_mix),
            drop_tuners: DropPedals::new(),
            drop_blend: Smoother::new(&parameters.drop_blend),
            cab: CabStage::default(),
            cab_mix: Smoother::new(&parameters.cab_mix),
            cab_low_cut: Smoother::new(&parameters.cab_low_cut),
            cab_high_cut: Smoother::new(&parameters.cab_high_cut),
            parameters: parameters.clone(),
            cost: CostTaps::new(telemetry, cost_tap_ids!("amp")),
            _cab_loader: {
                let weak = Arc::downgrade(parameters);
                Loader::spawn(&parameters.cab_library, cab_changes, move || weak.upgrade().map(|p| p.cab_ir.value().0))
            },
        }
    }

    fn prepare(&mut self, environment: &Environment) {
        self.input_level.prepare(environment);
        self.output_level.prepare(environment);
        self.collapse_mix.prepare(environment);
        self.collapse.prepare(environment.sample_rate);
        self.drop_blend.prepare(environment);
        self.drop_tuners.prepare(environment.sample_rate);
        self.panel.prepare(environment);
        self.cost.prepare(environment.sample_rate);
        self.cab_mix.prepare(environment);
        self.cab_low_cut.prepare(environment);
        self.cab_high_cut.prepare(environment);
        self.cab.prepare(
            environment.sample_rate,
            &self.parameters.cab_library,
            self.parameters.cab_ir.value().0,
            self.parameters.cab_on.value(),
        );
        self.amplifier.prepare(
            environment.sample_rate,
            PanelControlValues::read(&self.parameters),
        );
        self.settled.clone_from(&self.amplifier);
    }

    /// Back to the state `prepare` left: the panel snaps to the params
    /// and the amplifier is the settled copy `prepare` kept (no
    /// simulation, no allocation); the next block re-voices it for the
    /// panel as it is now.
    fn reset(&mut self) {
        self.input_level
            .snap(AnyParam::value(&self.parameters.input_level));
        self.output_level
            .snap(AnyParam::value(&self.parameters.output_level));
        self.collapse_mix
            .snap(AnyParam::value(&self.parameters.collapse_mix));
        self.panel.snap(&self.parameters);
        self.amplifier.clone_from(&self.settled);
        self.collapse.reset();
        self.drop_blend
            .snap(AnyParam::value(&self.parameters.drop_blend));
        self.drop_tuners.reset();
        self.cab_mix.snap(AnyParam::value(&self.parameters.cab_mix));
        self.cab_low_cut.snap(AnyParam::value(&self.parameters.cab_low_cut));
        self.cab_high_cut.snap(AnyParam::value(&self.parameters.cab_high_cut));
        self.cab.reset(&self.parameters.cab_library);
    }

    fn process(&mut self, block: &mut Block<'_>) {
        self.cab.poll(&self.parameters.cab_library, self.parameters.cab_ir.value().0);
        let parameters = &self.parameters;
        let mut panel = self.panel.ramp(block, parameters);
        let mut input_level_values = self.input_level.ramp(block, &parameters.input_level);
        let mut output_level_values = self.output_level.ramp(block, &parameters.output_level);
        let mut collapse_mix_values = self.collapse_mix.ramp(block, &parameters.collapse_mix);
        let collapse_enabled = parameters.collapse.value();
        let collapse_seconds = parameters.collapse_time.value();
        let life_seconds = parameters.collapse_life.value();
        let amplifier = &mut self.amplifier;
        let collapse = &mut self.collapse;
        let mut drop_blend_values = self.drop_blend.ramp(block, &parameters.drop_blend);
        let drop_semitones = if parameters.drop_on.value() {
            parameters.drop_tuning.value().semitones()
        } else {
            None
        };
        let drop_tuners = &mut self.drop_tuners;
        let cab_on = parameters.cab_on.value();
        let mut cab_mix_values = self.cab_mix.ramp(block, &parameters.cab_mix);
        let mut cab_low_cut_values = self.cab_low_cut.ramp(block, &parameters.cab_low_cut);
        let mut cab_high_cut_values = self.cab_high_cut.ramp(block, &parameters.cab_high_cut);
        let cab = &mut self.cab;
        let frames = block.frames();
        let audio_lanes = block.lanes::<2>();
        let active_channel_count = audio_lanes.active().min(2);
        self.cost.measure(frames, || audio_lanes.run(|audio_frame| {
            let panel_values = panel.next();
            if audio_frame.index() % CONTROL_INTERVAL == 0 {
                amplifier.apply(panel_values.into());
            }
            let input_gain = db_to_amp(input_level_values.next());
            let output_gain = db_to_amp(output_level_values.next());
            let collapse_mix = collapse_mix_values.next();
            let final_output_gain = output_gain * amplifier.makeup_gain * 0.5;
            let drop_blend = drop_blend_values.next();
            // DROP, in front of everything; skipped entirely when off.
            let mut guitar_inputs = [0.0f32; 2];
            for channel_index in 0..active_channel_count {
                guitar_inputs[channel_index] = audio_frame.input(channel_index) * input_gain;
            }
            let head_inputs = drop_tuners.process_frame(
                guitar_inputs,
                active_channel_count,
                drop_semitones,
                drop_blend,
            );
            let lane_outputs = amplifier.process_frame(head_inputs, active_channel_count);
            let (cab_mix, cab_low_cut, cab_high_cut) =
                (cab_mix_values.next(), cab_low_cut_values.next(), cab_high_cut_values.next());
            let mut outputs = [0.0f32; 2];
            if !collapse.is_engaged(collapse_enabled) {
                for channel_index in 0..active_channel_count {
                    outputs[channel_index] = lane_outputs[channel_index] * final_output_gain;
                }
                let outputs = cab.process_frame(outputs, active_channel_count, cab_on, cab_mix, cab_low_cut, cab_high_cut);
                for channel_index in 0..active_channel_count {
                    audio_frame.write(channel_index, outputs[channel_index]);
                }
                return;
            }
            // COLLAPSE: the head's output (at the head's level, before
            // the output trim) is recorded; the loops join it there.
            let (mut dry_sum, mut head_sum) = (0.0f32, 0.0f32);
            for channel_index in 0..active_channel_count {
                // Picks are found on the guitar as played (before DROP's delay).
                dry_sum += guitar_inputs[channel_index];
                head_sum += lane_outputs[channel_index];
            }
            let channel_scale = 1.0 / active_channel_count.max(1) as f32;
            let (left, right) = collapse.process_frame(
                dry_sum * channel_scale,
                head_sum * channel_scale * amplifier.makeup_gain * 0.5,
                collapse_enabled,
                collapse_seconds,
                life_seconds,
            );
            let loop_gain = collapse_mix * output_gain;
            let loops = if active_channel_count == 2 { [left, right] } else { [0.5 * (left + right); 2] };
            for channel_index in 0..active_channel_count {
                outputs[channel_index] =
                    lane_outputs[channel_index] * final_output_gain + loops[channel_index] * loop_gain;
            }
            let outputs = cab.process_frame(outputs, active_channel_count, cab_on, cab_mix, cab_low_cut, cab_high_cut);
            for channel_index in 0..active_channel_count {
                audio_frame.write(channel_index, outputs[channel_index]);
            }
        }));
        drop(panel);
        drop(output_level_values);
        drop(collapse_mix_values);
        drop(drop_blend_values);
        drop(cab_mix_values);
        drop(cab_low_cut_values);
        drop(cab_high_cut_values);
        self.taps.collapse_voices.set(self.collapse.active_voice_count() as f64);
        self.taps.collapse_onsets.set(self.collapse.onset_count() as f64);
        let measurements = self.amplifier.lanes[0]
            .parallel_amplifier
            .take_measurements();
        let amplitude_to_decibels = |amplitude: f32| f64::from(amp_to_db(amplitude.max(1e-9)));
        let taps = &self.taps;
        taps.classic_out_db
            .set(amplitude_to_decibels(measurements.full_band_output_peak));
        taps.low_out_db
            .set(amplitude_to_decibels(measurements.low_band_output_peak));
        taps.high_out_db
            .set(amplitude_to_decibels(measurements.high_band_output_peak));
        taps.pair_in_db
            .set(amplitude_to_decibels(measurements.full_band_power_pair_input_peak));
        taps.draw
            .set(f64::from(measurements.full_band_power_pair_draw_peak));
        taps.v_min
            .set(f64::from(measurements.full_band_supply_voltage_minimum));
        taps.v_max
            .set(f64::from(measurements.full_band_supply_voltage_maximum));
        taps.draw_mean.set(f64::from(
            measurements.full_band_power_pair_draw_sum
                / measurements.full_band_power_pair_draw_sample_count.max(1.0),
        ));
    }

    /// DROP's pedal delay while it is in the path (read by the host at
    /// activation); 0 with DROP off, where the stage is skipped.
    fn latency(&self) -> u32 {
        match self.parameters.drop_tuning.value().semitones() {
            Some(_) => self.drop_tuners.latency() as u32,
            None => 0,
        }
    }

    fn tail(&self) -> Tail {
        if self.parameters.collapse.value() {
            Tail::Infinite
        } else {
            let cab = if self.parameters.cab_on.value() { self.cab.tail() } else { 0 };
            Tail::Samples(self.latency() + (0.5 * self.amplifier.sample_rate) as u32 + cab)
        }
    }

    fn face(parameters: &AnvilParameters) -> Option<Face> {
        Some(crate::editor::face(parameters))
    }

    fn presets(parameters: &AnvilParameters) -> Vec<Preset> {
        crate::presets::build_presets(parameters)
    }

    /// The user's cab response itself (cab/library.rs), so a session
    /// reopens with it even where the file is gone.
    fn save(&self) -> Vec<u8> {
        self.parameters.cab_library.encode_state()
    }

    /// The session's cab response; and a session saved before the cab
    /// existed was feeding a cab of its own, so CAB loads off for it.
    fn load(&mut self, bytes: &[u8], version: u32) {
        if version < 2 {
            self.parameters.cab_on.restore(0.0);
        }
        let library = &self.parameters.cab_library;
        match cab::CabLibrary::decode_state(bytes) {
            Ok(user) => library.set_user(user),
            Err(e) => library.set_error(e),
        }
    }

    fn migrations() -> Migrations {
        fn legacy_six_decibel_tone_value_to_position(value: f64) -> f64 {
            (value + 6.0) * (10.0 / 12.0)
        }

        fn legacy_midrange_tone_value_to_position(value: f64) -> f64 {
            (value + 8.0) * (10.0 / 12.0)
        }

        Migrations::default()
            .rescaled_before(1, ParamId(6), legacy_six_decibel_tone_value_to_position)
            .rescaled_before(1, ParamId(7), legacy_midrange_tone_value_to_position)
            .rescaled_before(1, ParamId(8), legacy_six_decibel_tone_value_to_position)
    }
}

#[cfg(test)]
mod performance_tests {
    use super::*;

    fn measure_nanoseconds_per_sample(mut process_sample: impl FnMut(f32) -> f32) -> f64 {
        const SAMPLES: usize = 96_000;
        let start = stave::Instant::now();
        let mut output_sample = 0.0;
        for sample_index in 0..SAMPLES {
            let input_sample =
                (core::f32::consts::TAU * 220.0 * sample_index as f32 / 48_000.0).sin() * 0.25;
            output_sample = process_sample(std::hint::black_box(input_sample));
        }
        std::hint::black_box(output_sample);
        start.elapsed().as_secs_f64() * 1e9 / SAMPLES as f64
    }

    #[test]
    fn component_costs_for_the_record() {
        let design = AnvilDesign::default();
        let settings = resolve_engine_settings(
            PanelControlValues {
                preamp_gain_db: 18.0,
                input_low_cut_hz: 120.0,
                bass_tone_position: 6.25,
                midrange_tone_position: 4.583_333,
                treble_tone_position: 7.5,
                presence_tone_db: 2.5,
                depth_tone_db: 2.5,
                topology_separation_amount: 0.5,
                power_pair_overdrive_db: 12.0,
                difference_tone_amount: 0.0,
                high_frequency_emphasis_amount: 0.0,
            },
            &design,
        );
        let mut amplifier = ParallelAmplifier::new();
        amplifier.prepare(
            48_000.0,
            design.power_pair_cold_bias_volts,
            &SettledSupply::at(48_000.0),
        );
        amplifier.apply_settings(settings.amplifier, settings.input);
        let mut tone_section = ToneSection::new();
        tone_section.prepare(48_000.0);
        tone_section.apply_settings(settings.tone);
        let mut output_conditioner = OutputConditioner::new();
        output_conditioner.prepare(48_000.0);
        output_conditioner.apply_settings(settings.output_conditioner);

        let amplifier_nanoseconds_per_sample =
            measure_nanoseconds_per_sample(move |input_sample| {
                amplifier.process_sample(input_sample)
            });
        let tone_section_nanoseconds_per_sample =
            measure_nanoseconds_per_sample(move |input_sample| {
                tone_section.process_sample(input_sample)
            });
        let output_conditioner_nanoseconds_per_sample =
            measure_nanoseconds_per_sample(move |input_sample| {
                output_conditioner.process_sample(input_sample)
            });
        eprintln!(
            "anvil component ns/sample: amplifier={amplifier_nanoseconds_per_sample:.1}, \
             tone={tone_section_nanoseconds_per_sample:.1}, \
             output={output_conditioner_nanoseconds_per_sample:.1}"
        );
    }
}

/// COLLAPSE OFF IS THE HEAD: with the cab off, the plugin's output, bit
/// for bit, is the amplifier alone (`process_lane_sample` × the output
/// gain, exactly as before COLLAPSE and the cab existed) — at defaults
/// and at a far setting with COLLAPSE's own knobs moved.
#[cfg(test)]
mod collapse_off_tests {
    use super::*;
    use stave_test::PluginHarness;

    fn assert_head_alone(settings: &[(&str, f64)]) {
        const BLOCK: usize = 256;
        let mut harness = settings
            .iter()
            .chain(&[("cab", 0.0)])
            .fold(PluginHarness::<Anvil>::builder().block_size(BLOCK), |builder, (name, value)| {
                builder.set(name, *value)
            })
            .build();
        let mut reference = harness.plugin().settled.clone();
        let panel = PanelControlValues::read(harness.params());
        let output_gain = db_to_amp(harness.params().output_level.value());
        let mut frame = 0usize;
        for block_index in 0..64 {
            let input: Vec<f32> = (0..BLOCK)
                .map(|offset| {
                    let time = (block_index * BLOCK + offset) as f32 / 48_000.0;
                    let pick = (time * 4.0).fract();
                    (core::f32::consts::TAU * 98.0 * time).sin() * 0.4 * (-pick * 12.0).exp()
                })
                .collect();
            for channel in harness.inputs_mut() {
                channel.copy_from_slice(&input);
            }
            harness.process(&[]);
            for (offset, input_sample) in input.iter().enumerate() {
                if frame.is_multiple_of(CONTROL_INTERVAL) {
                    reference.apply(panel);
                }
                let gain = output_gain * reference.makeup_gain * 0.5;
                for (channel_index, channel) in harness.outputs().iter().enumerate() {
                    let expected =
                        process_lane_sample(&mut reference.lanes[channel_index], *input_sample) * gain;
                    assert_eq!(
                        channel[offset].to_bits(),
                        expected.to_bits(),
                        "frame {frame} channel {channel_index}: {} vs {expected}",
                        channel[offset]
                    );
                }
                frame += 1;
            }
        }
    }

    #[test]
    fn collapse_off_is_the_head_alone_at_defaults() {
        assert_head_alone(&[]);
    }

    #[test]
    fn collapse_off_is_the_head_alone_at_a_far_setting() {
        assert_head_alone(&[
            ("gain", 26.0),
            ("squash", 16.0),
            ("focus", 1.0),
            ("sub", 0.6),
            ("edge", 0.8),
            ("output", -6.0),
            ("time", 0.3),
            ("life", 50.0),
            ("mix", 1.0),
            ("blend", 0.3),
        ]);
    }
}
