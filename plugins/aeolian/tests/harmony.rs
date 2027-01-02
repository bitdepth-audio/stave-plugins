//! FOLLOW and the host's harmony: OFF is the harp unchanged whatever the
//! host sends; CHORD keeps strings outside the chord from waking.

use stave::prelude::*;
use stave_aeolian_vst3::Aeolian;
use stave_test::PluginHarness;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;

/// C major, no key: the chord word holds root C (0) and no slash bass
/// (0xf in bits 4–7), the tones are C, E and G (bits 0, 4, 7).
fn c_major() -> HarmonyContext {
    HarmonyContext::from_bytes([0x00, 0x80, 0xf0, 0x00, 0x00, 0x00, 0x91, 0x00]).unwrap()
}

/// Two seconds of `hz` sines through the harp, all wet.
fn render(follow: f64, harmony: Option<HarmonyContext>, hz: &[f32]) -> Vec<f32> {
    let mut h = PluginHarness::<Aeolian>::builder()
        .sample_rate(FS)
        .block_size(BLOCK)
        .set("mix", 1.0)
        .set("wind", 0.5)
        .set("sustain", 0.55)
        .set("follow", follow)
        .build();
    h.set_harmony(harmony);
    let input: Vec<f32> = (0..(FS as usize * 2))
        .map(|n| {
            let t = n as f32 / FS;
            hz.iter().map(|f| 0.18 * (t * f * core::f32::consts::TAU).sin()).sum()
        })
        .collect();
    let mut out = Vec::with_capacity(input.len());
    for chunk in input.chunks(BLOCK) {
        for channel in h.inputs_mut() {
            channel[..chunk.len()].copy_from_slice(chunk);
            channel[chunk.len()..].fill(0.0);
        }
        h.process(&[]);
        out.extend_from_slice(&h.outputs()[0][..chunk.len()]);
    }
    out
}

fn energy(x: &[f32]) -> f32 {
    x.iter().map(|v| v * v).sum()
}

#[test]
fn follow_off_is_the_harp_unchanged_under_any_harmony() {
    let triad = [261.63, 329.63, 440.0];
    assert_eq!(render(0.0, Some(c_major()), &triad), render(0.0, None, &triad));
}

#[test]
fn follow_chord_keeps_strings_outside_the_chord_asleep() {
    // C# and F#: neither is in C major.
    let outside = [277.18, 369.99];
    let chromatic = energy(&render(1.0, None, &outside));
    let followed = energy(&render(1.0, Some(c_major()), &outside));
    assert!(chromatic > 1e-2, "the harp rings without harmony: {chromatic}");
    assert!(
        followed < 0.1 * chromatic,
        "under C, C# and F# should not wake their strings: {followed} vs {chromatic}"
    );
}

#[test]
fn follow_chord_lets_the_chords_own_strings_ring() {
    let triad = [261.63, 329.63, 392.0];
    let chromatic = energy(&render(1.0, None, &triad));
    let followed = energy(&render(1.0, Some(c_major()), &triad));
    assert!(
        followed > 0.5 * chromatic,
        "C, E and G ring under C: {followed} vs {chromatic}"
    );
}
