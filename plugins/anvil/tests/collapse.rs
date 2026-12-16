//! COLLAPSE's laws: every pick is its own loop with its own life.
//! * each separated pick spawns one voice, and that voice's energy
//!   falls pass by pass and is gone by its LIFE;
//! * voices are independent: picked apart, they die apart;
//! * silence in is silence out, COLLAPSE on;
//! * a ninth pick steals (eight voices, never more), no allocation,
//!   no NaN, no subnormal;
//! * the cost with all eight voices sounding, for the record.
//!
//! (Bit-identical OFF is a unit law in `engine.rs`: it needs the head
//! without the stage, which only the crate can build.)

use stave_anvil_vst3::{Anvil, AnvilTaps};
use stave_test::PluginHarness;

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: stave_test::__alloc::AllocDisabler = stave_test::__alloc::AllocDisabler;

const SAMPLE_RATE: f32 = 48_000.0;
const BLOCK_SIZE: usize = 256;

/// Damped low-E-ish plucks (a saw-rich 82 Hz with a pick click) at
/// `times` seconds, `total` seconds long.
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
                    let phase = (82.4 * age).fract();
                    (phase * 2.0 - 1.0) * 0.35 * (-age * 5.0).exp()
                })
                .sum()
        })
        .collect()
}

struct Render {
    left: Vec<f32>,
    right: Vec<f32>,
    /// COLLAPSE voices at the end of each block.
    voices: Vec<f64>,
    onsets: f64,
}

/// The head alone (CAB off): COLLAPSE's laws are the head's loops.
fn render(settings: &[(&str, f64)], input: &[f32]) -> Render {
    let mut harness = settings
        .iter()
        .chain(&[("cab", 0.0)])
        .fold(
            PluginHarness::<Anvil>::builder().sample_rate(SAMPLE_RATE).block_size(BLOCK_SIZE),
            |builder, (name, value)| builder.set(name, *value),
        )
        .build();
    let mut rendered = Render { left: Vec::new(), right: Vec::new(), voices: Vec::new(), onsets: 0.0 };
    for chunk in input.chunks(BLOCK_SIZE) {
        for channel in harness.inputs_mut() {
            channel[..chunk.len()].copy_from_slice(chunk);
            channel[chunk.len()..].fill(0.0);
        }
        harness.process(&[]);
        let outputs = harness.outputs();
        rendered.left.extend_from_slice(&outputs[0][..chunk.len()]);
        rendered.right.extend_from_slice(&outputs[outputs.len() - 1][..chunk.len()]);
        rendered
            .voices
            .push(harness.telemetry().value(AnvilTaps::COLLAPSE_VOICES).unwrap_or(0.0));
    }
    rendered.onsets = harness.telemetry().value(AnvilTaps::COLLAPSE_ONSETS).unwrap_or(0.0);
    rendered
}

/// The loops alone: COLLAPSE on minus the head (the head is the same
/// bits either way — the OFF law).
fn loops_alone(settings: &[(&str, f64)], input: &[f32]) -> (Render, Vec<f32>) {
    let mut on_settings = settings.to_vec();
    on_settings.push(("collapse", 1.0));
    let collapsed = render(&on_settings, input);
    let head = render(settings, input);
    let loops = collapsed.left.iter().zip(&head.left).map(|(on, off)| on - off).collect();
    (collapsed, loops)
}

fn energy(samples: &[f32]) -> f64 {
    samples.iter().map(|sample| f64::from(*sample).powi(2)).sum()
}

fn seconds(index: usize) -> usize {
    (index as f32 * SAMPLE_RATE) as usize
}

fn block_at(time_seconds: f32) -> usize {
    (time_seconds * SAMPLE_RATE) as usize / BLOCK_SIZE
}

#[test]
fn three_picks_three_voices_each_collapsing_by_its_life() {
    let settings = [("time", 0.5), ("life", 3.0), ("mix", 1.0)];
    let picks = [0.2f32, 1.4, 2.6];
    let (collapsed, loops) = loops_alone(&settings, &plucks(&picks, 7.0));
    assert_eq!(collapsed.onsets, 3.0, "three picks, three onsets");
    assert_eq!(collapsed.voices[block_at(2.7)], 3.0, "three voices sounding together");
    // Each voice's energy falls pass by pass: measured on the first
    // voice alone, before the second pick's loop begins (0.7 .. 1.9 s
    // holds the first voice's passes, the second still recording).
    let pass = seconds(1) / 2;
    let first_pass = energy(&loops[seconds(1) * 7 / 10..seconds(1) * 7 / 10 + pass]);
    let second_pass = energy(&loops[seconds(1) * 7 / 10 + pass..seconds(1) * 7 / 10 + 2 * pass]);
    assert!(first_pass > 0.0, "the first voice loops");
    assert!(second_pass < first_pass, "a pass must be quieter than the last: {first_pass} → {second_pass}");
    // Gone by LIFE (+ release and a margin): after the last pick's life, nothing.
    let quiet_from = seconds(1) * 56 / 10 + seconds(1) / 10;
    let tail_peak = loops[quiet_from..].iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    assert_eq!(tail_peak, 0.0, "a loop outlived its life");
    assert_eq!(*collapsed.voices.last().unwrap(), 0.0);
}

#[test]
fn voices_are_independent_picked_apart_they_die_apart() {
    let settings = [("time", 0.5), ("life", 3.0)];
    let (collapsed, _) = loops_alone(&settings, &plucks(&[0.2, 2.2], 7.0));
    let block_seconds = BLOCK_SIZE as f32 / SAMPLE_RATE;
    let drop_time = |from: f64| {
        collapsed
            .voices
            .windows(2)
            .position(|pair| pair[0] == from && pair[1] == from - 1.0)
            .map(|block| (block + 1) as f32 * block_seconds)
            .expect("the voice never ended")
    };
    let first_death = drop_time(2.0);
    let second_death = drop_time(1.0);
    assert!(first_death <= 0.2 + 3.0 + 0.1, "first voice outlived its life: {first_death}");
    assert!(second_death <= 2.2 + 3.0 + 0.1, "second voice outlived its life: {second_death}");
    let apart = second_death - first_death;
    assert!((apart - 2.0).abs() < 0.15, "they must die as far apart as they were picked: {apart} s");
}

#[test]
fn silence_in_is_silence_out_with_collapse_on() {
    let silence = vec![0.0f32; seconds(3)];
    let collapsed = render(&[("collapse", 1.0)], &silence);
    let head = render(&[], &silence);
    assert_eq!(collapsed.onsets, 0.0);
    assert!(collapsed.voices.iter().all(|voices| *voices == 0.0));
    assert_eq!(collapsed.left, head.left, "COLLAPSE added to silence");
    assert_eq!(collapsed.right, head.right, "COLLAPSE added to silence");
}

#[test]
fn a_ninth_pick_steals_without_allocating_and_everything_stays_finite() {
    let picks: Vec<f32> = (0..12).map(|index| 0.1 + index as f32 * 0.15).collect();
    let input = plucks(&picks, 4.0);
    let mut harness = PluginHarness::<Anvil>::builder()
        .sample_rate(SAMPLE_RATE)
        .block_size(BLOCK_SIZE)
        .set("collapse", 1.0)
        .set("time", 0.25)
        .set("life", 60.0)
        .build();
    let mut most_voices = 0.0f64;
    let mut outputs: Vec<f32> = Vec::with_capacity(input.len() * 2);
    let mut block_outputs = vec![0.0f32; BLOCK_SIZE * 2];
    for chunk in input.chunks(BLOCK_SIZE) {
        for channel in harness.inputs_mut() {
            channel[..chunk.len()].copy_from_slice(chunk);
            channel[chunk.len()..].fill(0.0);
        }
        stave_test::__alloc::assert_no_alloc(|| harness.process(&[]));
        for (channel_index, channel) in harness.outputs().iter().take(2).enumerate() {
            block_outputs[channel_index * BLOCK_SIZE..(channel_index + 1) * BLOCK_SIZE]
                .copy_from_slice(channel);
        }
        outputs.extend_from_slice(&block_outputs);
        let voices = harness.telemetry().value(AnvilTaps::COLLAPSE_VOICES).unwrap_or(0.0);
        assert!(voices <= 8.0, "more than eight voices: {voices}");
        most_voices = most_voices.max(voices);
    }
    assert_eq!(harness.telemetry().value(AnvilTaps::COLLAPSE_ONSETS), Some(12.0));
    assert_eq!(most_voices, 8.0, "the pool never filled");
    for (index, sample) in outputs.iter().enumerate() {
        assert!(sample.is_finite(), "sample {index} is {sample}");
        assert!(*sample == 0.0 || sample.is_normal(), "sample {index} is subnormal ({sample:e})");
    }
    // The stolen voices made way: the last picks are recording or looping.
    let loops = loops_alone(&[("time", 0.25), ("life", 60.0)], &input).1;
    assert!(energy(&loops[seconds(3)..]) > 0.0, "the stolen voices never sounded again");
}

/// What all eight voices cost on top of the head, a sample a channel.
/// Documents; the budget is `Anvil::CPU_BUDGET` (4700 ns a channel).
/// `cargo test --release -p stave-anvil-vst3 --test collapse -- --nocapture cost`
#[test]
#[cfg_attr(debug_assertions, ignore = "measures release cost only")]
fn cost_with_eight_voices_for_the_record() {
    let picks: Vec<f32> = (0..8).map(|index| 0.1 + index as f32 * 0.15).collect();
    let input = plucks(&picks, 1.5);
    let timed = vec![0.05f32; seconds(2)];
    let measure = |settings: &[(&str, f64)]| {
        let mut harness = settings
            .iter()
            .fold(
                PluginHarness::<Anvil>::builder().sample_rate(SAMPLE_RATE).block_size(BLOCK_SIZE),
                |builder, (name, value)| builder.set(name, *value),
            )
            .build();
        for chunk in input.chunks(BLOCK_SIZE) {
            for channel in harness.inputs_mut() {
                channel[..chunk.len()].copy_from_slice(chunk);
            }
            harness.process(&[]);
        }
        let voices = harness.telemetry().value(AnvilTaps::COLLAPSE_VOICES).unwrap_or(0.0);
        let start = std::time::Instant::now();
        for chunk in timed.chunks(BLOCK_SIZE) {
            for channel in harness.inputs_mut() {
                channel[..chunk.len()].copy_from_slice(chunk);
            }
            harness.process(&[]);
        }
        let channels = harness.output_channels() as f64;
        (start.elapsed().as_secs_f64() * 1e9 / timed.len() as f64 / channels, voices)
    };
    let (head, _) = measure(&[]);
    let (collapsed, voices) = measure(&[("collapse", 1.0), ("time", 0.25), ("life", 60.0)]);
    eprintln!(
        "anvil ns/sample/channel: head={head:.0}, collapse with {voices} voices={collapsed:.0} \
         (+{:.0}); budget 4700",
        collapsed - head
    );
    assert_eq!(voices, 8.0);
}
