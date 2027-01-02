//! The engine spine: `impl Plugin for Strata`.
//!
//! * `table.rs`   — AdaaTable: Hermite tables with exact antiderivatives
//! * `adaa.rs`    — the OFF / 1ST / 2ND evaluators, well-conditioned
//! * `devices.rs` — transistor stages and diode pairs as transfers
//! * `voicing.rs` — the five states' parts (and the circuit diagram)
//! * `core.rs`    — one channel's fuzz inside the oversampled region
//! * `align.rs`   — constant latency and the phase-aligned dry
//!
//! A QUALITY or STATE change fades the fuzz out over 6 ms, rebinds,
//! and fades back in, so switching mid-note never clicks.

mod adaa;
mod align;
mod core;
mod devices;
mod table;
mod voicing;

use stave::dsp::Oversampled;
use stave::prelude::*;

use self::adaa::Order;
use self::align::Delay;
use self::core::{Controls, Core, Tables};
use self::voicing::{voicing, Voicing};
use crate::params::{StrataParams, FACTOR_VALUES};


/// Volts at the core's output that read as 0 dBFS (a 9 V rail's swing).
const FULL_SCALE_V: f64 = 4.5;
/// Points in the face's transfer picture.
const CURVE_POINTS: usize = 97;
const FADE_MS: f32 = 6.0;
/// How long the circuit rings on after its input stops (the coupling caps
/// and the tone stack settling), to below −120 dBFS: ~0.24 s measured at
/// the worst state and gain, with margin.
const RING_S: f32 = 0.35;

#[derive(Taps)]
pub struct StrataTaps {
    /// How far the coupling caps have pushed the bias toward cutoff, 0..1.
    pub block: Tap,
    /// Supply sag, 0..1 of the rail.
    pub sag: Tap,
    /// Starvation from VOLTAGE, 0 (≥ 9 V) .. 1 (3 V).
    pub starve: Tap,
    /// Peak levels this block (dBFS).
    pub level_in: Tap,
    pub level_out: Tap,
    /// The input span (full-scale units) the published curve covers:
    /// where this state at this GAIN does its bending.
    pub span: Tap,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Config {
    state: usize,
    order: Order,
    factor: usize,
    phase: usize,
}

impl Config {
    fn os_index(self) -> usize {
        self.factor * 2 + self.phase
    }
}

struct Channel {
    in_hp: OnePole,
    pre: Biquad,
    pre_on: bool,
    /// Every factor × phase, built at construction so switching never
    /// allocates: index `factor·2 + phase`.
    os: Vec<Oversampled<()>>,
    core: Core,
    post_lp: Biquad,
    post: Biquad,
    post_on: bool,
    dc: DcBlocker,
    bass: Biquad,
    treble: Biquad,
    pad: Delay,
    dry: Delay,
}

impl Channel {
    fn new() -> Self {
        let mut os = Vec::with_capacity(FACTOR_VALUES.len() * 2);
        for f in FACTOR_VALUES {
            os.push(Oversampled::linear((), f));
            os.push(Oversampled::minimum((), f));
        }
        Channel {
            in_hp: OnePole::highpass(hz(80.0)),
            pre: Biquad::new(FilterSpec::Peak { frequency: hz(1000.0), gain: db(0.0), q: 0.7 }),
            pre_on: false,
            os,
            core: Core::new(),
            post_lp: Biquad::new(FilterSpec::Lowpass { frequency: hz(6000.0), q: 0.7 }),
            post: Biquad::new(FilterSpec::Peak { frequency: hz(1000.0), gain: db(0.0), q: 0.7 }),
            post_on: false,
            dc: DcBlocker::new(hz(8.0)),
            bass: Biquad::new(FilterSpec::LowShelfRbj { frequency: hz(110.0), gain: db(0.0) }),
            treble: Biquad::new(FilterSpec::HighShelfRbj { frequency: hz(1800.0), gain: db(0.0) }),
            pad: Delay::default(),
            dry: Delay::default(),
        }
    }
}

pub struct Strata {
    params: Arc<StrataParams>,
    output: Smoother,
    gain: Smoother,
    voltage: Smoother,
    bass: Smoother,
    treble: Smoother,
    volume: Smoother,
    mix: Smoother,
    bias: Smoother,
    voicings: Vec<Voicing>,
    tables: Vec<Tables>,
    ch: [Channel; 2],
    rate: f32,
    active: Config,
    /// Fuzz gain while switching: 1 settled, ramps to 0 and back.
    fade: f32,
    fade_step: f32,
    latency: u32,
    taps: StrataTaps,
    telemetry: Arc<Telemetry>,
    blocks: u32,
    shelves: (f32, f32),
}

/// The wet path's exact delay for a config, base samples.
fn wet_delay(os: &Oversampled<()>, stages: usize, c: Config) -> f64 {
    os.latency_exact() + stages as f64 * c.order.delay() / f64::from(FACTOR_VALUES[c.factor])
}

impl Strata {
    fn wanted(&self) -> Config {
        let p = &self.params;
        Config {
            state: (p.state.value().0 as usize).min(4),
            order: Order::from_index(p.adaa.value().0),
            factor: (p.oversampling.value().0 as usize).min(FACTOR_VALUES.len() - 1),
            phase: (p.filter.value().0 as usize).min(1),
        }
    }

    /// Bind `c` to every channel: filters, the core at its inner rate,
    /// and the alignment delays. Clears the signal memory (we are faded).
    fn bind(&mut self, c: Config) {
        bind_channels(&mut self.ch, &self.voicings, &self.tables, self.latency, self.rate, c);
        self.active = c;
    }
}

impl Plugin for Strata {
    const INFO: Info = Info {
        id: "audio.bitdepth.strata.vst3",
        name: "Strata",
        vendor: "Bitdepth Audio",
        url: "",
        features: &[Feature::AudioEffect, Feature::Stereo],
        ..Info::EFFECT
    };
    type Params = StrataParams;

    fn new(params: &Arc<StrataParams>, telemetry: &Telemetry) -> Self {
        let voicings: Vec<Voicing> = (0..5).map(voicing).collect();
        let tables = voicings.iter().map(Tables::of).collect();
        Strata {
            params: params.clone(),
            output: Smoother::new(&params.output),
            gain: Smoother::new(&params.gain),
            voltage: Smoother::new(&params.voltage),
            bass: Smoother::new(&params.bass),
            treble: Smoother::new(&params.treble),
            volume: Smoother::new(&params.volume),
            mix: Smoother::new(&params.mix),
            bias: Smoother::new(&params.bias),
            voicings,
            tables,
            ch: [Channel::new(), Channel::new()],
            rate: 48_000.0,
            active: Config { state: 0, order: Order::First, factor: 2, phase: 0 },
            fade: 1.0,
            fade_step: 1.0 / (FADE_MS * 48.0),
            latency: 0,
            taps: StrataTaps::new(telemetry),
            telemetry: telemetry.shared(),
            blocks: 0,
            shelves: (f32::NAN, f32::NAN),
        }
    }

    fn prepare(&mut self, env: &Environment) {
        self.rate = env.sample_rate;
        for s in [
            &mut self.output,
            &mut self.gain,
            &mut self.voltage,
            &mut self.bass,
            &mut self.treble,
            &mut self.volume,
            &mut self.mix,
            &mut self.bias,
        ] {
            s.prepare(env);
        }
        let mut worst: f64 = 0.0;
        for ch in &mut self.ch {
            ch.in_hp.prepare(env.sample_rate);
            ch.pre.prepare(env.sample_rate);
            for os in &mut ch.os {
                os.prepare(env.sample_rate);
            }
            ch.post_lp.prepare(env.sample_rate);
            ch.post.prepare(env.sample_rate);
            ch.dc.prepare(env.sample_rate);
            ch.bass.prepare(env.sample_rate);
            ch.treble.prepare(env.sample_rate);
        }
        // The slowest setting fixes the reported latency: the largest
        // resampler delay plus three second-order kernels.
        for (i, os) in self.ch[0].os.iter().enumerate() {
            let c = Config { state: 0, order: Order::Second, factor: i / 2, phase: i % 2 };
            worst = worst.max(wet_delay(os, 3, c));
        }
        self.latency = worst.ceil() as u32;
        self.fade_step = 1.0 / (FADE_MS * 1e-3 * self.rate).max(1.0);
        self.shelves = (f32::NAN, f32::NAN);
        let c = self.wanted();
        self.bind(c);
        self.fade = 1.0;
    }

    fn reset(&mut self) {
        let c = self.wanted();
        self.bind(c);
        for ch in &mut self.ch {
            ch.bass.reset();
            ch.treble.reset();
            ch.dry.reset();
        }
        self.fade = 1.0;
    }

    fn process(&mut self, block: &mut Block<'_>) {
        let want = self.wanted();
        let mut output = self.output.ramp(block, &self.params.output);
        let mut gain = self.gain.ramp(block, &self.params.gain);
        let mut voltage = self.voltage.ramp(block, &self.params.voltage);
        let mut bass = self.bass.ramp(block, &self.params.bass);
        let mut treble = self.treble.ramp(block, &self.params.treble);
        let mut volume = self.volume.ramp(block, &self.params.volume);
        let mut mix = self.mix.ramp(block, &self.params.mix);
        let mut bias = self.bias.ramp(block, &self.params.bias);

        let mut peak_in = 0.0f32;
        let mut peak_out = 0.0f32;
        let mut n = 0usize;
        // The closure needs disjoint pieces of self.
        let Strata {
            ch, tables, voicings, active, fade, fade_step, shelves, latency, rate, taps, telemetry, blocks, ..
        } = self;
        let mut held = Controls { drive: 1.0, rail: 4.5, starve: 0.0, bias: 0.0 };
        let mut rebind: Option<Config> = None;
        block.lanes::<2>().run(|frame| {
            let (o_db, g, v, b_db, t_db, vol_db, m, bi) = (
                output.next(),
                gain.next_f64(),
                voltage.next_f64(),
                bass.next(),
                treble.next(),
                volume.next(),
                mix.next(),
                bias.next_f64(),
            );
            // Switching: fade out, rebind at silence, fade in.
            if want != *active && rebind.is_none() {
                *fade -= *fade_step;
                if *fade <= 0.0 {
                    *fade = 0.0;
                    rebind = Some(want);
                }
            } else if *fade < 1.0 && rebind.is_none() {
                *fade = (*fade + *fade_step).min(1.0);
            }
            if let Some(c) = rebind.take() {
                bind_channels(ch, voicings, tables, *latency, *rate, c);
                *active = c;
            }
            // Shelves move at most every 32 frames (smoothed values).
            if n.is_multiple_of(32) && (b_db != shelves.0 || t_db != shelves.1) {
                *shelves = (b_db, t_db);
                for c in ch.iter_mut() {
                    c.bass.set(FilterSpec::LowShelfRbj { frequency: hz(110.0), gain: db(b_db) });
                    c.treble.set(FilterSpec::HighShelfRbj { frequency: hz(1800.0), gain: db(t_db) });
                }
            }
            n += 1;
            let cfg = *active;
            let vc = &voicings[cfg.state];
            let (lo, hi) = vc.gain_db;
            let k = Controls {
                drive: 10f64.powf((lo + (hi - lo) * g) / 20.0),
                rail: v * 0.5,
                starve: ((9.0 - v) / 6.0).clamp(0.0, 1.0),
                bias: bi,
            };
            held = k;
            let t = &tables[cfg.state];
            let out_gain = (db_to_amp(vc.trim_db as f32 + vol_db) as f64 / FULL_SCALE_V) as f32;
            let fz = *fade;
            for lane in 0..frame.lanes().min(2) {
                let c = &mut ch[lane];
                let x = frame.input(lane);
                peak_in = peak_in.max(x.abs());
                let mut s = c.in_hp.tick(x);
                if c.pre_on {
                    s = c.pre.tick(s);
                }
                let Channel { os, core, .. } = c;
                let y = os[cfg.os_index()].tick_with(s, |(), u| core.tick(t, cfg.order, &k, f64::from(u)) as f32);
                let mut w = c.post_lp.tick(y);
                if c.post_on {
                    w = c.post.tick(w);
                }
                w = c.dc.tick(w);
                w = c.treble.tick(c.bass.tick(w));
                let wet = c.pad.tick(w * out_gain * fz);
                let dry = c.dry.tick(x);
                let mut out = dry + m * (wet - dry);
                if o_db != 0.0 {
                    out *= db_to_amp(o_db);
                }
                peak_out = peak_out.max(out.abs());
                frame.write(lane, out);
            }
        });
        taps.level_in.set(f64::from(amp_to_db(peak_in.max(1e-6))));
        taps.level_out.set(f64::from(amp_to_db(peak_out.max(1e-6))));
        *blocks = blocks.wrapping_add(1);
        if blocks.is_multiple_of(4) {
            publish(telemetry, taps, &ch[0].core, &tables[active.state], &held);
        }
    }

    /// Constant across every QUALITY setting (the slowest one's), so a
    /// host never compensates a stale value.
    fn latency(&self) -> u32 {
        self.latency
    }

    fn tail(&self) -> Tail {
        Tail::Samples(self.latency + (self.rate * RING_S) as u32)
    }

    fn face(params: &StrataParams) -> Option<Face> {
        Some(crate::editor::face(params))
    }

    fn presets(params: &StrataParams) -> Vec<Preset> {
        crate::presets::presets(params)
    }
}

/// Bind `c` to every channel: filters, the core at its inner rate, and
/// the alignment delays. Clears the signal memory (callers are faded).
fn bind_channels(ch: &mut [Channel; 2], voicings: &[Voicing], tables: &[Tables], latency: u32, rate: f32, c: Config) {
    let v = &voicings[c.state];
    let inner = f64::from(rate) * f64::from(FACTOR_VALUES[c.factor]);
    let stages = tables[c.state].stages();
    for ch in ch.iter_mut() {
        ch.in_hp.set_frequency(hz(v.in_hp));
        ch.in_hp.reset();
        ch.pre_on = v.pre.is_some();
        if let Some(spec) = v.pre {
            ch.pre.set(spec);
        }
        ch.pre.reset();
        let os = &mut ch.os[c.os_index()];
        os.reset();
        let w = wet_delay(os, stages, c);
        ch.core.configure(v, inner);
        ch.post_lp.set(FilterSpec::Lowpass { frequency: hz(v.post_lp), q: v.post_q });
        ch.post_lp.reset();
        ch.post_on = v.post.is_some();
        if let Some(spec) = v.post {
            ch.post.set(spec);
        }
        ch.post.reset();
        ch.dc.reset();
        let pad = (f64::from(latency) - w).floor().max(0.0);
        ch.pad.set_samples(pad as usize);
        ch.pad.reset();
        ch.dry.set_exact(w + pad);
    }
}

/// The face's picture: the static transfer at the held controls and the
/// current blocking, normalized to its peak, plus the probes.
fn publish(telemetry: &Telemetry, taps: &StrataTaps, core: &Core, t: &Tables, k: &Controls) {
    // Three times the input where the whole chain reaches 90 % of its
    // swing: the knee sits inside the picture at every state and GAIN.
    let full = core.transfer(t, k, 1.0).abs().max(1e-9);
    let mut knee = 1.0;
    for i in 0..48 {
        let x = 1e-4 * 10f64.powf(4.0 * f64::from(i) / 47.0);
        if core.transfer(t, k, x).abs() >= 0.9 * full {
            knee = x;
            break;
        }
    }
    let span = (3.0 * knee).clamp(1e-3, 1.0);
    let mut raw = [0.0f64; CURVE_POINTS];
    let mut peak = 1e-9f64;
    for (i, r) in raw.iter_mut().enumerate() {
        let x = span * (2.0 * i as f64 / (CURVE_POINTS - 1) as f64 - 1.0);
        *r = core.transfer(t, k, x);
        peak = peak.max(r.abs());
    }
    let mut ys = [0.0f32; CURVE_POINTS];
    for (y, r) in ys.iter_mut().zip(raw.iter()) {
        *y = (r / peak) as f32;
    }
    telemetry.publish_curve(&ys);
    let probe = core.probe();
    taps.block.set(probe.block);
    taps.sag.set(probe.sag);
    taps.starve.set(k.starve);
    taps.span.set(span);
}

#[cfg(test)]
mod tests {
    use super::table::AdaaTable;
    use super::*;

    /// The dry's alignment rests on `wet_delay` being the wet path's true
    /// delay: measure it (the impulse response's centroid is the group
    /// delay at DC) through the real resamplers and kernels with linear
    /// curves, at every factor, phase and order.
    #[test]
    fn wet_delay_is_the_measured_group_delay() {
        let line = AdaaTable::build(-4.0, 4.0, 64, 0.0, |x| (x, 1.0));
        for factor in 0..FACTOR_VALUES.len() {
            for phase in 0..2 {
                for order in [Order::Off, Order::First, Order::Second] {
                    let c = Config { state: 0, order, factor, phase };
                    let mut os = if phase == 0 {
                        Oversampled::linear((), FACTOR_VALUES[factor])
                    } else {
                        Oversampled::minimum((), FACTOR_VALUES[factor])
                    };
                    os.prepare(48_000.0);
                    let mut k = [adaa::Adaa::default(); 3];
                    let h: Vec<f64> = (0..4096)
                        .map(|i| {
                            let x = if i == 0 { 1.0 } else { 0.0 };
                            f64::from(os.tick_with(x, |(), u| {
                                let mut v = f64::from(u);
                                for a in &mut k {
                                    v = a.tick(&line, order, v);
                                }
                                v as f32
                            }))
                        })
                        .collect();
                    let s: f64 = h.iter().sum();
                    let m: f64 = h.iter().enumerate().map(|(i, v)| i as f64 * v).sum::<f64>() / s;
                    let want = wet_delay(&os, 3, c);
                    assert!((m - want).abs() < 0.05, "{c:?}: measured {m}, computed {want}");
                }
            }
        }
    }
}
