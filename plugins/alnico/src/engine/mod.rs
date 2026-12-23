//! The ENGINE: a fretboard of waveguide strings into a magnetic pickup
//! and its passive circuit, out through a DI.
//!
//! ```text
//! MIDI ─► hand (string + fret) ─► string k: pluck / hammer / slide / damp
//!                                     │ two polarisations (string.rs)
//!                                     ▼
//!             coil(s) at the pickup position: comb + magnetic flux
//!                                     │ Σ strings
//!                                     ▼
//!               L–R–C coil + cable + pots + DI (pickup.rs) ─► out (mono)
//! ```
//!
//! EXPRESSION (docs/controls.md): the sustain pedal holds released
//! notes; pitch bend bends every sounding string (±`bend` semitones);
//! the mod wheel and aftertouch are a player's finger vibrato (5.5 Hz,
//! upward only, as a fretting hand bends the string). Keyswitches below
//! the neck: C0 held palm-mutes, C#0 held makes overlapping notes
//! hammer-ons, D0 held makes them slides.

mod fretboard;
mod neck;
mod pickup;
mod string;
mod voice;

pub use fretboard::{Build, BASS4, BASS5, GUITAR};
pub use pickup::Circuit;

use neck::Neck;

use stave::prelude::*;

use crate::params::{AlnicoParams, Instrument};

/// The build for `instrument`.
pub fn build_of(instrument: Instrument) -> &'static Build {
    match instrument.to_index() {
        1 => &BASS4,
        2 => &BASS5,
        _ => &GUITAR,
    }
}

/// Per-string live state for the face: fret (0..1 of 24) and level.
#[derive(Taps)]
pub struct AlnicoTaps {
    pub fret_1: Tap,
    pub fret_2: Tap,
    pub fret_3: Tap,
    pub fret_4: Tap,
    pub fret_5: Tap,
    pub fret_6: Tap,
    pub level_1: Tap,
    pub level_2: Tap,
    pub level_3: Tap,
    pub level_4: Tap,
    pub level_5: Tap,
    pub level_6: Tap,
}

impl AlnicoTaps {
    pub const FRETS: [TapId; 6] = [Self::FRET_1, Self::FRET_2, Self::FRET_3, Self::FRET_4, Self::FRET_5, Self::FRET_6];
    pub const LEVELS: [TapId; 6] =
        [Self::LEVEL_1, Self::LEVEL_2, Self::LEVEL_3, Self::LEVEL_4, Self::LEVEL_5, Self::LEVEL_6];

    fn frets(&self) -> [&Tap; 6] {
        [&self.fret_1, &self.fret_2, &self.fret_3, &self.fret_4, &self.fret_5, &self.fret_6]
    }
    fn levels(&self) -> [&Tap; 6] {
        [&self.level_1, &self.level_2, &self.level_3, &self.level_4, &self.level_5, &self.level_6]
    }
}

/// Alnico: the neck, and the output trim.
pub struct Alnico {
    params: Arc<AlnicoParams>,
    output: Smoother,
    neck: Neck,
}

impl Plugin for Alnico {
    const INFO: Info = Info {
        id: "audio.bitdepth.alnico.vst3",
        name: "Alnico",
        vendor: "Bitdepth Audio",
        url: "",
        description: "A DI electric guitar and bass, physically modelled: waveguide strings on a real fretboard into a magnetic pickup and its circuit.",
        features: &[Feature::Instrument, Feature::Synthesizer, Feature::Stereo],
        ..Info::INSTRUMENT
    };
    /// Six two-polarisation waveguide strings and one third-order
    /// circuit; the budget leaves a slower machine room.
    const CPU_BUDGET: Budget = Budget::per_channel(600.0);
    const LAYOUTS: &'static [Layout] = &[Layout::INSTRUMENT];
    type Params = AlnicoParams;

    fn controls(params: &Self::Params) -> stave::Controls {
        stave::Controls::from_params(params)
    }

    fn new(params: &Arc<AlnicoParams>, telemetry: &Telemetry) -> Self {
        Self { output: Smoother::new(&params.output), params: params.clone(), neck: Neck::new(params, telemetry) }
    }

    fn prepare(&mut self, env: &Environment) {
        self.output.prepare(env);
        self.neck.prepare(f64::from(env.sample_rate));
    }

    fn reset(&mut self) {
        self.neck.reset();
    }

    fn process(&mut self, block: &mut Block<'_>) {
        let neck = &mut self.neck;
        neck.revoice();
        let mut output = self.output.ramp(block, &self.params.output);
        let events = block.events();
        let mut next = 0usize;
        let mut active = neck.voices.iter().any(|v| v.active || v.pending.is_some());
        block.lanes::<2>().run(|fr| {
            let y = neck.sample(events, &mut next, fr.index(), &mut active);
            let gain = db_to_amp(output.next());
            let y = if y == 0.0 { 0.0 } else { y * gain };
            fr.write(0, y);
            fr.write(1, y);
        });
        neck.publish();
    }

    /// The longest a string can ring once its key is up: the lowest
    /// string's full ring (under the sustain pedal), with margin.
    fn tail(&self) -> Tail {
        let build = self.neck.build();
        let longest = build.strings.iter().map(|s| s.t60_low).fold(0.0, f64::max);
        Tail::Samples(((longest * 1.2 + 0.5) * self.neck.fs) as u32)
    }

    fn face(params: &AlnicoParams) -> Option<Face> {
        Some(crate::editor::face(params))
    }
}
