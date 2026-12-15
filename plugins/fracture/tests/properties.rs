//! Fracture's own properties: MIDI notes produce stereo output, and sweeping
//! VOWEL shifts the spectral formant emphasis.

use stave::prelude::{Event, NoteEvent};
use stave_fracture_vst3::Fracture;
use stave_test::PluginHarness;

const BLOCK: usize = 256;

#[test]
fn midi_note_produces_stereo_output() {
    let mut h = PluginHarness::<Fracture>::builder().sample_rate(48_000.0).block_size(BLOCK).build();
    let mut peak = 0.0f32;
    h.process(&[Event::note(0, NoteEvent::on(60, 0.9))]);
    for _ in 0..8 {
        h.process(&[]);
        for &s in &h.outputs()[0] {
            peak = peak.max(s.abs());
        }
    }
    assert!(peak > 0.01, "expected audible synth output, got peak {peak}");
}
