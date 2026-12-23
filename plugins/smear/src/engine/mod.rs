//! The smear ENGINE — the spine: the per-block process loop and the
//! control-rate updates that keep the field drifting. The garden
//! itself (the resonator lattice) is `garden.rs`.

use stave::prelude::*;

mod garden;
use garden::*;

use crate::params::{SeedLevel, SmearParams};

/// Declared observation points: the editor's IN/OUT meters
/// read these wires (dB peaks per block).
#[derive(Taps)]
pub struct SmearTaps {
    pub io_in: Tap,
    pub io_out: Tap,
}

/// One [`Smoother`] per continuous knob (the garden's at 50 ms, drive
/// and tone at 20 ms, the gains at 5 ms). Seed is stepped separately.
#[derive(Smoothers)]
#[smoothers(params = SmearParams, frame = Values)]
struct Controls {
    smear: Smoother,
    bloom: Smoother,
    decay: Smoother,
    flux: Smoother,
    shimmer: Smoother,
    drive: Smoother,
    motion: Smoother,
    depth: Smoother,
    tone: Smoother,
    mix: Smoother,
    output: Smoother,
}

/// One frame of the controls' values.
struct Values {
    smear: f32,
    bloom: f32,
    decay: f32,
    flux: f32,
    shimmer: f32,
    drive: f32,
    motion: f32,
    depth: f32,
    tone: f32,
    mix: f32,
    output: f32,
}

pub struct Smear {
    sample_rate: f32,
    taps: SmearTaps,
    /// What the garden costs a block (`garden_ns_per_sample`,
    /// `garden_load`): the resonator lattice is the whole DSP, so it is
    /// the one stage the perf check can name.
    cost: CostTaps,
    chans: PerChannel<ChanState, MAX_CHANS>,
    ctrl_phase: usize,
    decay_pole: f32,
    seed_steps: Steps<SeedLevel>,

    controls: Controls,
    params: Arc<SmearParams>,
}

/// Sample-rate invariant one-pole LP decay pole matching `tone * 0.9` at 48 kHz.
#[inline]
fn tone_decay_pole(sample_rate: f32, tone: f32) -> f32 {
    if (sample_rate - 48_000.0).abs() < 1.0 {
        tone * 0.9
    } else {
        let target_decay = (tone * 0.9).clamp(0.0, 0.9999);
        if target_decay == 0.0 {
            0.0
        } else {
            1.0 - stave::dsp::tau_coeff(
                seconds(f64::from(1.0 / (-(48_000.0 * target_decay.ln())))),
                sample_rate,
            )
        }
    }
}

/// Cubic soft-clip: transparent below ~0.7, asymptotic toward ±1.
/// (Not the framework's `soft_clip`, which is tanh: this one's knee is
/// the garden's voice.)
#[inline]
fn soft_clip(x: f32) -> f32 {
    let t = (x * 0.7).clamp(-1.5, 1.5);
    (1.5 * t - 0.5 * t * t * t).clamp(-1.0, 1.0)
}

impl Plugin for Smear {
    const INFO: Info = Info {
        id: "audio.bitdepth.smear.vst3",
        name: "Smear",
        vendor: "Bitdepth Audio",
        url: "",
        description:
            "Sympathetic Garden — self-tuning resonator field; smear blooms across pitches.",
        features: &[Feature::AudioEffect, Feature::Reverb, Feature::Stereo],
        ..Info::EFFECT
    };
    /// Eighty-four coupled resonators a lane, per sample: at the worst
    /// knobs ~2390 ns a sample a channel on the x86_64 build host
    /// (~400 on Apple Silicon); twice that leaves a slower machine room.
    const CPU_BUDGET: Budget = Budget::per_channel(4_800.0);
    /// The declared set — stereo preferred, 5.1 as the surround
    /// variant of the PerChannel lift. The gardens are per-lane
    /// independent, so the lift is exactly what lanes are for; the
    /// stereo pair is bit-pinned through it.
    const LAYOUTS: &'static [Layout] = &[
        Layout::STEREO,
        Layout {
            input: Some(Channels::Surround51),
            output: Channels::Surround51,
            aux_in: &[],
            aux_out: &[],
        },
    ];
    type Params = SmearParams;

    fn new(params: &Arc<SmearParams>, telemetry: &Telemetry) -> Self {
        Self {
            sample_rate: 48_000.0,
            taps: SmearTaps::new(telemetry),
            cost: CostTaps::new(telemetry, cost_tap_ids!("garden")),
            chans: PerChannel::new(|lane| {
                // Lanes 0/1 keep their historical seeds (stereo is
                // bit-pinned through the 5.1 lift); rears/C/LFE get
                // their own gardens.
                ChanState::new(
                    [
                        0x1234_5678,
                        0x9E37_79B9,
                        0x6A09_E667,
                        0xBB67_AE85,
                        0x3C6E_F372,
                        0xA54F_F53A,
                    ][lane],
                )
            }),
            ctrl_phase: 0,
            decay_pole: tone_decay_pole(48_000.0, params.tone.value()),
            seed_steps: Steps::new(&params.seed),
            controls: Controls::new(params),
            params: params.clone(),
        }
    }

    fn prepare(&mut self, env: &Environment) {
        let sample_rate = env.sample_rate;
        self.sample_rate = sample_rate;
        for c in self.chans.iter_mut() {
            c.reset();
        }
        self.ctrl_phase = 0;
        self.decay_pole = tone_decay_pole(sample_rate, self.params.tone.value());
        self.seed_steps = Steps::new(&self.params.seed);
        self.controls.prepare(env);
        self.cost.prepare(sample_rate);
        for c in self.chans.iter_mut() {
            c.update_coeffs(sample_rate, self.params.decay.value(), 0.0, 0.0);
        }
    }

    fn reset(&mut self) {
        for c in self.chans.iter_mut() {
            c.reset();
            c.update_coeffs(self.sample_rate, self.params.decay.value(), 0.0, 0.0);
        }
        self.ctrl_phase = 0;
        self.decay_pole = tone_decay_pole(self.sample_rate, self.params.tone.value());
    }

    fn process(&mut self, block: &mut Block<'_>) {
        let mut ramps = self.controls.ramp(block, &self.params);
        let mut seed = self.seed_steps.value().0 as f32 * 0.25;
        let mut seed_changes = self.seed_steps.changes(block, &self.params.seed);
        let mut next_seed = seed_changes.next();
        let sample_rate = self.sample_rate;
        let (gardens, ctrl_phase, cached_pole) =
            (&mut self.chans, &mut self.ctrl_phase, &mut self.decay_pole);
        // Makeup gain: only a handful of resonators ring at once and each is
        // normalised to ~unity peak, so the raw sum is quiet. Bring the wet
        // up to roughly dry level; soft-clip catches dense excitation.
        let norm = 14.0 / (N_RES as f32).sqrt();

        let frames = block.frames();
        let peaks = self.cost.measure(frames, || {
            block.lanes::<MAX_CHANS>().run(|frame| {
                while next_seed.is_some_and(|change| change.frame <= frame.index()) {
                    seed = next_seed.expect("checked seed step").value.0 as f32 * 0.25;
                    next_seed = seed_changes.next();
                }
                let v = ramps.next();
                let out_lin = db_to_amp(v.output);
                // Control-rate update: coefficients + tuning drift.
                if *ctrl_phase == 0 {
                    *cached_pole = tone_decay_pole(sample_rate, v.tone);
                    let depth = v.depth;
                    for (ci, c) in gardens.iter_mut().enumerate() {
                        c.update_coeffs(sample_rate, v.decay, v.motion, v.flux);
                        // DEPTH widens the image by detuning the gardens
                        // apart — a per-lane spread map (L/R the classic
                        // pair, rears wider, C/LFE anchored). The stereo
                        // entries reproduce the historical arithmetic
                        // bit-exactly (1 − x ≡ 1 + (−1)·x).
                        if depth > 0.0 {
                            const SPREAD: [f32; MAX_CHANS] = [-1.0, 1.0, 0.0, 0.0, -1.6, 1.6];
                            let widen = 1.0 + SPREAD[ci] * (depth * 0.004);
                            if SPREAD[ci] != 0.0 {
                                for d in c.detune.iter_mut() {
                                    *d *= widen;
                                }
                            }
                        }
                    }
                }
                *ctrl_phase = (*ctrl_phase + 1) % CTRL_INTERVAL;

                // Coupling/feedback gains, scaled so the network of
                // mutually-exciting resonators stays stable.
                let smear = v.smear * 0.35;
                let bloom = v.bloom * 0.5;
                let shimmer = v.shimmer * 0.4;
                let drive = v.drive;
                let drive_k = 1.0 + drive * 6.0;
                let exc_gain = seed * 0.6;
                let inv_drive_sqrt = if drive > 0.0 {
                    1.0 / drive_k.sqrt()
                } else {
                    1.0
                };
                let is_48k = (sample_rate - 48_000.0).abs() < 1.0;
                let decay_pole = if is_48k { v.tone * 0.9 } else { *cached_pole };
                let lp = 1.0 - decay_pole;

                for c in 0..frame.lanes() {
                    let dry = frame.input(c);
                    let g = &mut gardens[c];

                    let mut wet = 0.0f32;
                    for i in 0..N_RES {
                        // Sympathetic excitation: dry input + energy blooming in
                        // from neighbouring semitones (smear), an octave below
                        // (shimmer), and the resonator's own regeneration
                        // (bloom). Coupling reads the PREVIOUS sample's outputs.
                        let lo = if i > 0 { g.out_prev[i - 1] } else { 0.0 };
                        let hi = if i + 1 < N_RES {
                            g.out_prev[i + 1]
                        } else {
                            0.0
                        };
                        let oct = if i >= 12 { g.out_prev[i - 12] } else { 0.0 };
                        let mut exc = dry * exc_gain
                            + smear * (lo + hi)
                            + shimmer * oct
                            + bloom * g.out_prev[i];

                        // DRIVE — soft saturation in the excitation path adds
                        // warmth and tames the regenerative feedback.
                        if drive > 0.0 {
                            exc = (exc * drive_k).tanh() * inv_drive_sqrt;
                        }

                        let y = g.a1[i] * g.y1[i] - g.a2[i] * g.y2[i] + g.b0[i] * exc;
                        let y = y + DENORM - DENORM; // denormal guard
                        g.y2[i] = g.y1[i];
                        g.y1[i] = y;
                        g.out_cur[i] = y;
                        wet += y;
                    }
                    core::mem::swap(&mut g.out_prev, &mut g.out_cur);

                    let wet = soft_clip(wet * norm);

                    // TONE: one-pole HF damping (sample-rate invariant).
                    g.tone_state = g.tone_state * decay_pole + wet * lp;
                    let wet = g.tone_state;

                    frame.write(c, dry + (wet * out_lin - dry) * v.mix);
                }
            })
        });
        let db = |p: f32| 20.0 * f64::from(p.max(1e-6)).log10();
        self.taps.io_in.set(db(peaks.input));
        self.taps.io_out.set(db(peaks.output));
    }

    fn face(params: &SmearParams) -> Option<Face> {
        Some(crate::editor::face(params))
    }

    fn tail(&self) -> Tail {
        Tail::Infinite
    }
}
