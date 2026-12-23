//! The Contour ENGINE. The engine is its COMPONENTS; `process` below is
//! the whole signal path:
//! * `band.rs` — `Band`: one slot's stages, dynamics and fades.
//! * `listen.rs` — `Listen`: a band's SOLO, in place of the EQ.
//! * `resonance.rs` — `Resonance`: the STFT suppressor, and the latency.
//! * `analyzer.rs` — `Analyzer`: the face's spectra and feed.
//!
//! ```text
//!   in ─► band 1 ─► … ─► band 8 ─► [solo] ─► resonance (LATENCY) ─► output ─► out
//! ```
//!
//! With every band out and resonance control out the output is the
//! input LATENCY late, bit for bit.

use stave::prelude::*;

use crate::params::{ContourParams, BANDS};
use crate::response::Kind;

mod analyzer;
mod band;
mod listen;
mod resonance;

use self::analyzer::Analyzer;
use self::band::{Band, Place, Settings, CONTROL};
use self::listen::Listen;
use self::resonance::Resonance;
pub use self::resonance::LATENCY;

pub struct Contour {
    params: Arc<ContourParams>,
    output: Smoother,
    bands: [Band; BANDS],
    listen: Listen,
    resonance: Resonance,
    analyzer: Analyzer,
    /// Frames until the next control tick.
    tick: usize,
    sample_rate: f32,
}

fn band_settings(p: &ContourParams, k: usize) -> Settings {
    let b = &p.bands[k];
    Settings {
        active: b.used.value() && b.on.value(),
        kind: Kind::from_index(b.kind.value().0),
        slope: b.slope.value().0 as usize,
        place: Place::from_index(b.stereo.value().0),
        freq: f64::from(b.freq.value()),
        gain: f64::from(b.gain.value()),
        q: f64::from(b.q.value()),
        range: f64::from(b.range.value()),
        threshold: f64::from(b.threshold.value()),
        attack_ms: f64::from(b.attack.value()),
        release_ms: f64::from(b.release.value()),
    }
}

fn resonance_settings(p: &ContourParams, solo: bool) -> resonance::Settings {
    resonance::Settings {
        // Resonance control steps aside while a band is soloed.
        on: p.resonance.value() && !solo,
        depth: p.depth.value(),
        sharpness: p.sharpness.value(),
        selectivity: p.selectivity.value(),
        mix: p.res_mix.value(),
        attack_ms: p.res_attack.value(),
        release_ms: p.res_release.value(),
        low: p.focus_low.value(),
        high: p.focus_high.value().max(p.focus_low.value()),
        delta: p.delta.value(),
    }
}

/// The lowest used band with SOLO on.
fn soloed(p: &ContourParams) -> Option<usize> {
    (0..BANDS).find(|&k| p.bands[k].used.value() && p.bands[k].solo.value())
}

impl Plugin for Contour {
    const INFO: Info = Info {
        id: "audio.bitdepth.contour.vst3",
        name: "Contour",
        vendor: "Bitdepth Audio",
        url: "",
        description: "Dynamic EQ with resonance control: eight bands, each able to move with the music, and a spectral suppressor that finds and tames resonances.",
        features: &[Feature::AudioEffect, Feature::Eq, Feature::Stereo],
        ..Info::EFFECT
    };
    /// Measured (perf check, release, M-series build host): the opening
    /// curve with resonance control ~96 ns a sample a channel; eight
    /// dynamic bells ~125; the worst, eight 48 dB/oct cuts (32 stages,
    /// M/S), ~198. The budget is twice the worst.
    const CPU_BUDGET: Budget = Budget::per_channel(400.0);
    type Params = ContourParams;

    fn controls(_params: &Self::Params) -> Controls {
        use super::params::{BAND_ID, BAND_STRIDE};
        let slots = |field: u32| {
            core::array::from_fn(|i| Some(ParamId(BAND_ID + BAND_STRIDE * i as u32 + field)))
        };
        Controls {
            pages: vec![
                ControlPage {
                    name: "Band frequency".into(),
                    slots: slots(3),
                },
                ControlPage {
                    name: "Band gain".into(),
                    slots: slots(4),
                },
                ControlPage {
                    name: "Band dynamics".into(),
                    slots: slots(9),
                },
            ],
            macros: vec![
                ControlMacro {
                    name: "Resonance depth".into(),
                    targets: vec![(ParamId(4), 0.0, 1.0)],
                },
                ControlMacro {
                    name: "Resonance blend".into(),
                    targets: vec![(ParamId(7), 0.0, 1.0)],
                },
                ControlMacro {
                    name: "Output level".into(),
                    targets: vec![(ParamId(1), 0.0, 1.0)],
                },
            ],
            ..Controls::default()
        }
    }

    fn new(params: &Arc<ContourParams>, telemetry: &Telemetry) -> Self {
        Contour {
            output: Smoother::new(&params.output),
            bands: core::array::from_fn(|k| Band::new(band_settings(params, k))),
            listen: Listen::new(),
            resonance: Resonance::new(resonance_settings(params, false)),
            analyzer: Analyzer::new(telemetry),
            params: params.clone(),
            tick: 0,
            sample_rate: 48_000.0,
        }
    }

    fn prepare(&mut self, env: &Environment) {
        let sr = env.sample_rate;
        self.sample_rate = sr;
        self.output.prepare(env);
        for b in &mut self.bands {
            b.prepare(sr);
        }
        self.listen.prepare(sr);
        self.resonance.prepare(sr);
        self.analyzer.prepare(sr);
        self.reset();
    }

    fn reset(&mut self) {
        for b in &mut self.bands {
            b.reset();
        }
        self.listen.reset();
        self.resonance.reset();
        self.analyzer.reset();
        self.tick = 0;
    }

    fn process(&mut self, block: &mut Block<'_>) {
        let p = &*self.params;
        for (k, b) in self.bands.iter_mut().enumerate() {
            b.set(band_settings(p, k));
        }
        let solo = soloed(p);
        self.listen.set(solo);
        self.resonance.set(resonance_settings(p, self.listen.active()));
        let mut output = self.output.ramp(block, &p.output);
        let (bands, listen, resonance, analyzer, tick) =
            (&mut self.bands, &mut self.listen, &mut self.resonance, &mut self.analyzer, &mut self.tick);

        let lanes = block.lanes::<2>();
        let active = lanes.active();
        lanes.run(|fr| {
            let input = if active >= 2 { (fr.input(0), fr.input(1)) } else { (fr.input(0), fr.input(0)) };
            if *tick == 0 {
                *tick = CONTROL;
                for b in bands.iter_mut() {
                    b.control();
                }
                listen.control(|k| (bands[k].shape(), bands[k].place()));
            }
            *tick -= 1;

            let mut eq = input;
            for b in bands.iter_mut() {
                if !b.idle() {
                    eq = b.tick(eq.0, eq.1);
                }
            }
            let eq = listen.tick(input, eq);
            let (mut l, mut r) = resonance.tick(eq.0, eq.1);

            let db = output.next();
            // Unity is bit-exact: no multiply at 0 dB.
            if db != 0.0 {
                let g = db_to_amp(db);
                (l, r) = (l * g, r * g);
            }
            analyzer.push(0.5 * (input.0 + input.1), 0.5 * (l + r));
            if analyzer.due() {
                let dynamics: [f32; BANDS] = core::array::from_fn(|k| bands[k].offset() as f32);
                analyzer.publish(resonance.shown(), &dynamics);
            }
            if active >= 2 {
                fr.write(0, l);
                fr.write(1, r);
            } else if active == 1 {
                fr.write(0, 0.5 * (l + r));
            }
        });
    }

    fn latency(&self) -> u32 {
        LATENCY
    }

    /// The suppressor's frame, then the longest release a band or the
    /// suppressor can still be riding.
    fn tail(&self) -> Tail {
        Tail::Samples(LATENCY + (0.25 * self.sample_rate) as u32)
    }

    fn face(params: &ContourParams) -> Option<Face> {
        Some(crate::editor::face(params))
    }

    fn presets(params: &ContourParams) -> Vec<Preset> {
        crate::presets::presets(params)
    }
}
