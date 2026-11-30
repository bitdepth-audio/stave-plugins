//! DROP's laws at the plugin (the shifter's own — the −5 st tone at
//! 82.4 Hz, the chord, the click, the delay — are unit laws in
//! `engine/drop_tune/spectral_shifter.rs`, on the shifter alone):
//! * the latency the host is told is the delay the guitar hears;
//! * a pick stays a pick: its attack lands where it was (+ the delay);
//! * no allocation as DROP steps through every tuning;
//! * the cost, for the record.
//!
//! Off is bit-identical: the unit law in `engine.rs` runs with DROP off
//! and its BLEND moved.

use stave_anvil_vst3::Anvil;
use stave_test::PluginHarness;

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: stave_test::__alloc::AllocDisabler = stave_test::__alloc::AllocDisabler;

const SAMPLE_RATE: f32 = 48_000.0;
const BLOCK_SIZE: usize = 256;

fn plucks(times: &[f32], total: f32) -> Vec<f32> {
    let sample_count = (total * SAMPLE_RATE) as usize;
    (0..sample_count)
        .map(|index| {
            let time = index as f32 / SAMPLE_RATE;
            times
                .iter()
                .filter(|start| time >= **start)
                .map(|start| {
                    let age = time - start;
                    let phase = (110.0 * age).fract();
                    (phase * 2.0 - 1.0) * 0.3 * (-age * 8.0).exp()
                })
                .sum()
        })
        .collect()
}

fn harness(settings: &[(&str, f64)]) -> PluginHarness<Anvil> {
    settings
        .iter()
        .fold(
            PluginHarness::<Anvil>::builder().sample_rate(SAMPLE_RATE).block_size(BLOCK_SIZE),
            |builder, (name, value)| builder.set(name, *value),
        )
        .build()
}

fn render(harness: &mut PluginHarness<Anvil>, input: &[f32]) -> Vec<f32> {
    let mut rendered = Vec::with_capacity(input.len());
    for chunk in input.chunks(BLOCK_SIZE) {
        for channel in harness.inputs_mut() {
            channel[..chunk.len()].copy_from_slice(chunk);
            channel[chunk.len()..].fill(0.0);
        }
        harness.process(&[]);
        rendered.extend_from_slice(&harness.outputs()[0][..chunk.len()]);
    }
    rendered
}

/// The lag (0..=max) at which `delayed` best matches `reference`.
fn best_lag(reference: &[f32], delayed: &[f32], max: usize) -> usize {
    (0..=max)
        .max_by(|a, b| {
            let score = |lag: usize| -> f64 {
                reference[..reference.len() - max]
                    .iter()
                    .zip(&delayed[lag..])
                    .map(|(x, y)| f64::from(*x) * f64::from(*y))
                    .sum()
            };
            score(*a).total_cmp(&score(*b))
        })
        .unwrap()
}

/// Where each pick's attack starts: the first sample after `from` whose
/// 1 ms energy reaches a quarter of the loudest 1 ms around it.
fn attack_at(signal: &[f32], from: usize) -> usize {
    let window = 48;
    let energy = |start: usize| -> f64 {
        signal[start..start + window].iter().map(|sample| f64::from(*sample).powi(2)).sum()
    };
    let loudest = (from..from + 4_800).step_by(8).map(energy).fold(0.0, f64::max);
    (from..from + 4_800).find(|start| energy(*start) >= 0.25 * loudest).unwrap()
}

#[test]
fn the_reported_latency_is_the_delay_heard() {
    let input = plucks(&[0.1, 0.4, 0.7], 1.0);
    let mut head = harness(&[("gain", 0.0)]);
    assert_eq!(head.latency(), 0, "DROP off has no delay");
    let reference = render(&mut head, &input);
    for tuning in [1.0, 5.0, 8.0] {
        // BLEND 0: the pedal passes its time-aligned dry guitar, so the
        // head hears exactly the delay.
        let mut dropped = harness(&[("gain", 0.0), ("drop", tuning), ("blend", 0.0)]);
        let reported = dropped.latency() as usize;
        assert_eq!(reported, 256, "DROP's delay at 48 kHz");
        let delayed = render(&mut dropped, &input);
        assert_eq!(best_lag(&reference, &delayed, 600), reported, "tuning step {tuning}");
    }
}

#[test]
fn a_pick_stays_a_pick_after_the_drop() {
    let picks = [0.2f32, 0.6, 1.0];
    let input = plucks(&picks, 1.4);
    let reference = render(&mut harness(&[("gain", 0.0)]), &input);
    for tuning in [2.0, 5.0, 8.0] {
        let mut dropped = harness(&[("gain", 0.0), ("drop", tuning)]);
        let latency = dropped.latency() as usize;
        let shifted = render(&mut dropped, &input);
        for pick in picks {
            let start = (pick * SAMPLE_RATE) as usize - 480;
            let heard = attack_at(&reference, start) + latency;
            let after = attack_at(&shifted, start);
            let error_ms = (after as f32 - heard as f32) / 48.0;
            eprintln!("drop step {tuning}: pick at {pick} s lands {error_ms:+.2} ms from where it was");
            assert!(error_ms.abs() <= 1.0, "the pick moved {error_ms} ms (step {tuning})");
        }
    }
}

#[test]
fn no_allocation_while_drop_steps_through_every_tuning() {
    let input = plucks(&[0.05, 0.3, 0.55, 0.8], 1.2);
    let mut harness = harness(&[("drop", 3.0), ("collapse", 1.0)]);
    let tunings = harness.params().drop_tuning.id();
    for (block_index, chunk) in input.chunks(BLOCK_SIZE).enumerate() {
        harness.set(tunings, (block_index % 9) as f64);
        for channel in harness.inputs_mut() {
            channel[..chunk.len()].copy_from_slice(chunk);
            channel[chunk.len()..].fill(0.0);
        }
        stave_test::__alloc::assert_no_alloc(|| harness.process(&[]));
        assert!(harness.outputs().iter().all(|channel| channel.iter().all(|sample| sample.is_finite())));
    }
}

/// `cargo test --release -p stave-anvil-vst3 --test drop -- --nocapture cost`
#[test]
#[cfg_attr(debug_assertions, ignore = "measures release cost only")]
fn cost_for_the_record() {
    let input = plucks(&[0.1, 0.5, 0.9, 1.3], 4.0);
    let measure = |settings: &[(&str, f64)]| {
        let mut harness = harness(settings);
        render(&mut harness, &input[..48_000]);
        let start = std::time::Instant::now();
        render(&mut harness, &input);
        let channels = harness.output_channels() as f64;
        start.elapsed().as_secs_f64() * 1e9 / input.len() as f64 / channels
    };
    let head = measure(&[]);
    let dropped = measure(&[("drop", 5.0)]);
    let octave = measure(&[("drop", 8.0), ("blend", 0.5), ("collapse", 1.0)]);
    eprintln!(
        "anvil ns/sample/channel: head={head:.0}, drop -5={dropped:.0} (+{:.0}), \
         oct+blend+collapse={octave:.0}; budget 4700",
        dropped - head
    );
}

