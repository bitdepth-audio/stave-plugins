//! Undertow follows the current song scale when tuning its derived tones.

use stave::prelude::HarmonyContext;
use stave_test::PluginHarness;
use stave_undertow_vst3::Undertow;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;

fn render(harmony: Option<HarmonyContext>, input: &[f32]) -> Vec<f32> {
    let mut h = PluginHarness::<Undertow>::builder()
        .sample_rate(FS)
        .block_size(BLOCK)
        .set("sub", 1.0)
        .set("drive", 0.0)
        .set("root", 0.0)
        .set("growl", 0.0)
        .set("floor", 10.0)
        .set("mix", 1.0)
        .set("interval", 2.0)
        .build();
    h.set_harmony(harmony);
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

#[test]
fn a_song_scale_changes_the_rendered_tuning_of_an_out_of_scale_note() {
    // C major: D# input is pulled to the nearest scale degree, D.
    let c_major = HarmonyContext::from_bytes([0, 0, 0, 128, 181, 10, 0, 0]).unwrap();
    let input: Vec<f32> = (0..(FS as usize))
        .map(|n| {
            let t = n as f32 / FS;
            0.45 * (t * 311.13 * core::f32::consts::TAU).sin()
        })
        .collect();
    let unrestricted = render(None, &input);
    let in_scale = render(Some(c_major), &input);
    let difference = unrestricted
        .iter()
        .zip(&in_scale)
        .skip(12_000)
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f32>();
    assert!(
        difference > 1e-4,
        "scale context did not change Undertow's render"
    );
}
