//! One complete nonlinear tube-amplifier signal path.
//!
//! A branch owns its preamp cascade, power pair, local power supply, and
//! branch-specific voicing. It knows nothing about frequency-band routing or
//! topology blending.

use stave::dsp::{Koren, PowerSupply, PowerSupplyConfig, PushPull};
use stave::prelude::*;

use super::rc_coupled_triode_cascade::UNITY_AT_CLEAN;
use super::RcCoupledTriodeCascade;

/// Anvil's B+: a valve rectifier (a junction plus ~250 Ω, GZ34-class)
/// into a CLC filter.
const SUPPLY: PowerSupplyConfig = PowerSupplyConfig {
    rectifier_ohms: 250.0,
    ..PowerSupplyConfig::SILICON_CHOKE
};
/// The stand-in pair's draw (× its idle) mapped onto a 2×EL34-class
/// section's current: 60 mA at idle, ~260 mA flat out.
const IDLE_LOAD_AMPS: f64 = 0.060;
const LOAD_AMPS_PER_DRAW: f64 = 0.004;
/// Seconds of idle running at prepare: past the switch-on surge.
const SUPPLY_SETTLE_SECONDS: f64 = 2.0;
const PREAMP_SUPPLY_DROOP_AMOUNT: f32 = 0.35;

const NEGATIVE_FEEDBACK_DB: f32 = 0.0;

const DEEP_BLOCKING_DEPTH: f32 = 0.9;
const DEEP_BLOCKING_RECOVERY_MS: f32 = 220.0;
const INTERSTAGE_DIVIDER_DB: f32 = -40.0;
const SOFT_KNEE_WIDTH_DB: f32 = 9.0;

#[derive(Clone, Copy)]
struct HighFrequencyEmphasisDesign {
    corner_hz: f32,
    input_gain_db: f32,
    output_gain_db: f32,
}

/// Prepare-time construction choices for one nonlinear branch.
#[derive(Clone, Copy)]
pub(super) struct BranchDesign {
    power_pair_imbalance: f64,
    blocking_depth: f32,
    blocking_recovery_ms: f32,
    high_frequency_emphasis: Option<HighFrequencyEmphasisDesign>,
}

impl BranchDesign {
    const HIGH_FREQUENCY_EMPHASIS: HighFrequencyEmphasisDesign = HighFrequencyEmphasisDesign {
        corner_hz: 480.0,
        input_gain_db: 8.0,
        output_gain_db: -3.0,
    };

    pub(super) const fn full_band() -> Self {
        Self {
            power_pair_imbalance: 0.06,
            blocking_depth: DEEP_BLOCKING_DEPTH,
            blocking_recovery_ms: DEEP_BLOCKING_RECOVERY_MS,
            high_frequency_emphasis: Some(Self::HIGH_FREQUENCY_EMPHASIS),
        }
    }

    pub(super) const fn low_band() -> Self {
        Self {
            power_pair_imbalance: 0.18,
            blocking_depth: 0.25,
            blocking_recovery_ms: DEEP_BLOCKING_RECOVERY_MS,
            high_frequency_emphasis: None,
        }
    }

    pub(super) const fn low_mid_band() -> Self {
        Self {
            power_pair_imbalance: 0.18,
            blocking_depth: DEEP_BLOCKING_DEPTH,
            blocking_recovery_ms: DEEP_BLOCKING_RECOVERY_MS,
            high_frequency_emphasis: None,
        }
    }

    pub(super) const fn high_band() -> Self {
        Self {
            power_pair_imbalance: 0.0,
            blocking_depth: 0.25,
            // Zero preserves the physical coupling-RC recovery.
            blocking_recovery_ms: 0.0,
            high_frequency_emphasis: Some(Self::HIGH_FREQUENCY_EMPHASIS),
        }
    }
}

/// The B+ supply run from switch-on at the idle load for
/// [`SUPPLY_SETTLE_SECONDS`]: the same state for every branch at a given
/// rate, so it is simulated once per prepare and copied into each branch
/// (and copied back on every reset) instead of re-simulated per branch.
#[derive(Clone)]
pub struct SettledSupply {
    supply: PowerSupply,
    idle_volts: f64,
}

impl SettledSupply {
    /// The supply settled at idle at `sample_rate`.
    pub fn at(sample_rate: f32) -> Self {
        let mut supply = PowerSupply::new(SUPPLY);
        supply.prepare(sample_rate);
        let idle_volts = supply.settle(IDLE_LOAD_AMPS, seconds(SUPPLY_SETTLE_SECONDS));
        Self { supply, idle_volts }
    }

    /// Switched off: what a branch holds before its first prepare.
    fn unsettled() -> Self {
        Self { supply: PowerSupply::new(SUPPLY), idle_volts: 1.0 }
    }
}

#[derive(Clone)]
pub(super) struct AmplifierBranch {
    design: BranchDesign,
    preamp: RcCoupledTriodeCascade,
    power_pair: PushPull,
    power_supply: PowerSupply,
    settled_supply: SettledSupply,
    idle_supply_volts: f64,
    supply_scale: f32,
    power_pair_input_gain: f32,
    previous_power_pair_input: f32,
    blocking_high_shelf_depth: f32,
    high_shelf_update_counter: u32,
    input_high_shelf: Biquad,
    output_high_shelf: Biquad,
}

impl AmplifierBranch {
    pub(super) fn new(design: BranchDesign) -> Self {
        Self {
            design,
            preamp: RcCoupledTriodeCascade::new(),
            power_pair: PushPull::new(),
            power_supply: PowerSupply::new(SUPPLY),
            settled_supply: SettledSupply::unsettled(),
            idle_supply_volts: 1.0,
            supply_scale: 1.0,
            power_pair_input_gain: 1.0,
            previous_power_pair_input: 0.0,
            blocking_high_shelf_depth: 0.0,
            high_shelf_update_counter: 0,
            input_high_shelf: Biquad::passthrough(),
            output_high_shelf: Biquad::passthrough(),
        }
    }

    /// `settled` is [`SettledSupply::at`] this `sample_rate`.
    /// This branch, unprepared, as `design` builds it: construction
    /// only records the design, so a copy is a fresh branch without
    /// re-tabulating its tubes.
    pub(super) fn redesigned(&self, design: BranchDesign) -> Self {
        Self { design, ..self.clone() }
    }

    pub(super) fn prepare(
        &mut self,
        sample_rate: f32,
        power_pair_cold_bias_volts: f64,
        settled: &SettledSupply,
    ) {
        self.input_high_shelf.prepare(sample_rate);
        self.output_high_shelf.prepare(sample_rate);
        if let Some(emphasis) = self.design.high_frequency_emphasis {
            self.output_high_shelf.set(FilterSpec::HighShelfRbj {
                frequency: hz(emphasis.corner_hz),
                gain: db(emphasis.output_gain_db),
            });
        }

        self.preamp.prepare(sample_rate);
        self.preamp.set_tube(Koren::T12AX7);
        self.preamp.set_level_policy(UNITY_AT_CLEAN);
        self.preamp.set_coupling_hz(12.0);
        self.preamp.set_blocking_depth(self.design.blocking_depth);
        self.preamp
            .set_blocking_recovery_ms(self.design.blocking_recovery_ms);
        self.preamp.set_cathode_bias(0.35, 40.0);

        self.power_pair.prepare(sample_rate);
        self.power_pair.set_class_ab(power_pair_cold_bias_volts);
        self.power_pair
            .set_imbalance(self.design.power_pair_imbalance);
        self.power_pair.set_drive(db(0.0));

        self.settled_supply.clone_from(settled);
        self.reset();
    }

    /// Back to the prepared idle operating point: signal state cleared,
    /// the supply back to its settled idle state (a copy, no allocation).
    pub(super) fn reset(&mut self) {
        self.input_high_shelf.reset();
        self.output_high_shelf.reset();
        if let Some(emphasis) = self.design.high_frequency_emphasis {
            self.input_high_shelf.set(FilterSpec::HighShelfRbj {
                frequency: hz(emphasis.corner_hz),
                gain: db(emphasis.input_gain_db),
            });
        }
        self.preamp.reset();
        self.power_pair.reset();
        self.power_pair.set_supply_scale(1.0);
        self.power_supply.clone_from(&self.settled_supply.supply);
        self.idle_supply_volts = self.settled_supply.idle_volts;
        self.supply_scale = 1.0;
        self.previous_power_pair_input = 0.0;
        self.high_shelf_update_counter = 0;
    }

    pub(super) fn apply_live_settings(
        &mut self,
        preamp_stage_count: usize,
        preamp_drive_db: f32,
        power_pair_overdrive_db: f32,
        reference_input_level_db: f32,
    ) {
        self.preamp.set_stage_count(preamp_stage_count);
        self.preamp.set_drive_db(preamp_drive_db);
        self.preamp.set_interstage_gain_db(INTERSTAGE_DIVIDER_DB);
        self.power_pair.set_feedback(db(NEGATIVE_FEEDBACK_DB));

        // The live overdrive control selects how far the expected signal rides
        // past the power-pair knee. Cold bias remains a prepare-time design
        // choice and is never remapped by this control.
        let requested_overdrive_depth_db = power_pair_overdrive_db * 1.75 - 13.0;
        let power_pair_input_knee_db =
            self.power_pair.ceiling().get() - self.power_pair.small_signal_gain().get();
        self.power_pair_input_gain = db_to_amp(
            requested_overdrive_depth_db + power_pair_input_knee_db
                - self.expected_preamp_output_db(reference_input_level_db),
        );
    }

    pub(super) fn set_blocking_high_shelf_depth(&mut self, blocking_high_shelf_depth: f32) {
        self.blocking_high_shelf_depth = blocking_high_shelf_depth.clamp(0.0, 1.0);
        if self.blocking_high_shelf_depth <= 0.001 {
            self.high_shelf_update_counter = 0;
        }
    }

    /// The output level for `input_level_db` at the IDLE supply — the
    /// design operating point. Reading the pair at the live (sagging)
    /// supply made the makeup jump the first time any knob moved
    /// mid-note: a click on every tone, gain or edge move (host
    /// validation's `controls_glide`).
    pub(super) fn expected_output_level_db(&mut self, input_level_db: f32) -> f32 {
        let preamp_output_level_db = self.expected_preamp_output_db(input_level_db);
        self.power_pair.set_supply_scale(1.0);
        let expected_output_level_db = soft_limit_db(
            preamp_output_level_db
                + 20.0 * self.power_pair_input_gain.max(1e-9).log10()
                + self.power_pair.small_signal_gain().get(),
            self.power_pair.ceiling().get(),
        );
        self.power_pair.set_supply_scale(self.supply_scale);
        expected_output_level_db
    }

    /// The emphasis in front of the preamp (the preamp's input).
    #[inline]
    fn process_input(&mut self, input_sample: f32) -> f32 {
        if self.design.high_frequency_emphasis.is_some() && self.blocking_high_shelf_depth > 0.001 {
            self.high_shelf_update_counter = self.high_shelf_update_counter.wrapping_add(1);
            if self.high_shelf_update_counter & 31 == 0 {
                let blocking_voltage = self.preamp.blocking_voltage(0) as f32;
                let target_high_shelf_gain_db = (14.0 - 6.0 * blocking_voltage).clamp(2.0, 14.0);
                let high_shelf_gain_db =
                    8.0 + self.blocking_high_shelf_depth * (target_high_shelf_gain_db - 8.0);
                self.input_high_shelf.set(FilterSpec::HighShelfRbj {
                        frequency: hz(480.0),
                        gain: db(high_shelf_gain_db),
                    });
            }
        }

        if self.design.high_frequency_emphasis.is_some() {
            self.input_high_shelf.tick(input_sample)
        } else {
            input_sample
        }
    }

    /// The power pair, its supply and the output emphasis, from the
    /// preamp's output.
    #[inline]
    fn process_output(&mut self, preamp_output: f32) -> f32 {
        let power_pair_input = preamp_output * self.power_pair_input_gain;
        self.previous_power_pair_input = power_pair_input;
        let power_pair_output = self.power_pair.tick(power_pair_input);

        let load_amps =
            IDLE_LOAD_AMPS + LOAD_AMPS_PER_DRAW * (f64::from(self.power_pair.draw()) - 1.0);
        let supply_scale = (self.power_supply.tick_f64(load_amps) / self.idle_supply_volts) as f32;
        self.supply_scale = supply_scale;
        self.power_pair.set_supply_scale(supply_scale);
        self.preamp
            .set_supply_scale(1.0 - PREAMP_SUPPLY_DROOP_AMOUNT * (1.0 - supply_scale));

        if self.design.high_frequency_emphasis.is_some() {
            self.output_high_shelf.tick(power_pair_output)
        } else {
            power_pair_output
        }
    }

    pub(super) fn previous_power_pair_input(&self) -> f32 {
        self.previous_power_pair_input
    }

    pub(super) fn power_pair_draw(&self) -> f32 {
        self.power_pair.draw()
    }

    /// B+ relative to its settled idle voltage.
    pub(super) fn power_supply_voltage(&self) -> f32 {
        self.supply_scale
    }

    fn expected_preamp_output_db(&self, input_level_db: f32) -> f32 {
        let stage_gain_db = self.preamp.stage_gain_db();
        let interstage_gain_db = self.preamp.interstage_db();
        let stage_ceiling_db = self.preamp.ceiling_db();
        let mut output_level_db = input_level_db;
        for stage_index in 0..self.preamp.stage_count() {
            let current_stage_gain_db = if stage_index > 0 {
                stage_gain_db + interstage_gain_db
            } else {
                stage_gain_db
            };
            output_level_db =
                soft_limit_db(output_level_db + current_stage_gain_db, stage_ceiling_db);
        }
        output_level_db
    }

    #[cfg(test)]
    fn power_pair_cold_bias_volts(&self) -> f64 {
        self.power_pair.class_ab()
    }
}

/// Several branches, each on its own input, one sample: what
/// running each alone computes (input emphasis, preamp, power pair and
/// supply, output emphasis), bit for bit, with the branches interleaved
/// step by step. A branch alone is one
/// long serial chain of latencies (each preamp stage waits on the one
/// before it); the branches are independent, so side by side the core
/// overlaps them instead of waiting.
#[inline]
pub(super) fn process_branches<const N: usize>(
    mut branches: [&mut AmplifierBranch; N],
    inputs: [f32; N],
) -> [f32; N] {
    let mut samples = inputs;
    for (sample, branch) in samples.iter_mut().zip(branches.iter_mut()) {
        *sample = branch.process_input(*sample);
        branch.preamp.commit_frames();
    }
    let stage_count = branches.iter().map(|branch| branch.preamp.stage_count()).max().unwrap_or(0);
    for stage_index in 0..stage_count {
        for (sample, branch) in samples.iter_mut().zip(branches.iter_mut()) {
            if stage_index < branch.preamp.stage_count() {
                *sample = branch.preamp.tick_stage(stage_index, *sample);
            }
        }
    }
    for (sample, branch) in samples.iter_mut().zip(branches.iter_mut()) {
        branch.preamp.advance_drivers();
        *sample = branch.process_output(*sample);
    }
    samples
}

#[inline]
fn soft_limit_db(unlimited_level_db: f32, ceiling_db: f32) -> f32 {
    let normalized_overdrive = (unlimited_level_db - ceiling_db) / SOFT_KNEE_WIDTH_DB;
    if normalized_overdrive > 20.0 {
        ceiling_db
    } else {
        unlimited_level_db - SOFT_KNEE_WIDTH_DB * (1.0 + normalized_overdrive.exp()).ln()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_pair_overdrive_never_changes_cold_bias() {
        for branch_design in [
            BranchDesign::full_band(),
            BranchDesign::low_band(),
            BranchDesign::low_mid_band(),
            BranchDesign::high_band(),
        ] {
            let mut branch = AmplifierBranch::new(branch_design);
            branch.prepare(48_000.0, 2.24, &SettledSupply::at(48_000.0));
            branch.apply_live_settings(4, 15.0, 0.0, -12.0);
            let initial_cold_bias_volts = branch.power_pair_cold_bias_volts();
            branch.apply_live_settings(4, 15.0, 18.0, -12.0);
            assert_eq!(initial_cold_bias_volts, 2.24);
            assert_eq!(branch.power_pair_cold_bias_volts(), initial_cold_bias_volts);
        }
    }
}
