//! A chord in the host context changes the rendered sympathetic strings.

use stave::__core::HarmonyContext;
use stave_aeolian_vst3::Aeolian;
use stave_test::PluginHarness;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;

fn render(harmony: Option<HarmonyContext>) -> Vec<f32> {
    let mut h = PluginHarness::<Aeolian>::builder()
        .sample_rate(FS)
        .block_size(BLOCK)
        .set("mix", 1.0)
        .set("wind", 0.5)
        .set("sustain", 0.55)
        .build();
    h.set_harmony(harmony);
    let input: Vec<f32> = (0..(FS as usize * 2))
        .map(|n| {
            let t = n as f32 / FS;
            0.18 * (t * 261.63 * core::f32::consts::TAU).sin()
                + 0.18 * (t * 329.63 * core::f32::consts::TAU).sin()
                + 0.18 * (t * 440.0 * core::f32::consts::TAU).sin()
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

#[test]
fn chord_context_changes_the_render_against_the_unrestricted_harp() {
    let c_major = HarmonyContext::from_bytes([0, 128, 240, 0, 0, 0, 145, 0]).unwrap();
    let chromatic = render(None);
    let tuned = render(Some(c_major));
    let diff = chromatic
        .iter()
        .zip(&tuned)
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f32>();
    assert!(diff > 1e-4, "chord-tuned render matched chromatic render");
}
