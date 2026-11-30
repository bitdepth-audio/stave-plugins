//! The MODEL stage: the loaded network, one copy per channel (dual
//! mono: a stereo track hears the device twice, as two units would),
//! crossfaded on a swap, and faded in and out by MODEL on/off.
//!
//! The network is stave-dsp's `learned` inference (WaveNet, LSTM),
//! the implementation `replica-train`'s forward pass is written to
//! match; tests/golden.rs holds the two to 1e-5 on the trainer's own
//! test vectors.
//!
//! Sample rate: a network runs at its trained rate. An LSTM at any
//! other host rate keeps its trained time constants
//! (`RatePolicy::Interpolated`, Carson et al. 2024) from half to sixteen
//! times its rate. A WaveNet (or an LSTM outside that range) at
//! another rate runs there as is (`RatePolicy::Any`): its learned
//! filters move with the rate ratio (+8.8 % at 44.1 kHz for a 48 kHz
//! capture) — the face says so. Capture at the rate you mix at.

use stave::dsp::learned::nam::Network;
use stave::dsp::learned::RatePolicy;
use stave::dsp::Stage;

use super::swap::{glide, Exchange, Fader};
use super::{Chunk, CHUNK};

/// A loaded model, built off the audio thread: one prepared network per
/// channel (none: the stage passes its input through).
pub struct ModelPayload {
    pub nets: Vec<Network>,
    pub rate: f32,
    pub serial: u64,
}

/// The rate policy for running `network` at `rate` (see the module
/// docs); choosing it may allocate.
fn configure(network: &mut Network, rate: f32) {
    let policy = if (network.sample_rate() - rate).abs() <= 0.5 {
        RatePolicy::Strict
    } else if matches!(network, Network::Lstm(_)) && (0.5..=16.0).contains(&(rate / network.sample_rate())) {
        // Inside the half-to-sixteen-times range the delayed-state
        // interpolation covers; outside it, as is.
        RatePolicy::Interpolated
    } else {
        RatePolicy::Any
    };
    network.set_rate_policy(policy);
    network.prepare(rate);
}

impl ModelPayload {
    /// `network` for two channels at `rate` (allocates).
    pub fn new(network: Network, rate: f32, serial: u64) -> Self {
        let mut nets = vec![network.clone(), network];
        for n in &mut nets {
            configure(n, rate);
        }
        Self { nets, rate, serial }
    }

    /// Passthrough: no model.
    pub fn none(rate: f32, serial: u64) -> Self {
        Self { nets: Vec::new(), rate, serial }
    }

    /// At a new host rate (off the audio thread: may allocate).
    pub fn prepare(&mut self, rate: f32) {
        for n in &mut self.nets {
            configure(n, rate);
        }
        self.rate = rate;
    }

    fn run(&mut self, bufs: &mut [Chunk; 2], n: usize, active: usize) {
        for (net, buf) in self.nets.iter_mut().zip(bufs.iter_mut()).take(active) {
            net.process(&mut buf[..n]);
        }
    }
}

/// The audio thread's model stage.
#[derive(Default)]
pub struct ModelStage {
    fader: Fader<ModelPayload>,
    /// The stage's level against the dry input: MODEL on/off, glided.
    on: f32,
    on_step: f32,
    /// The networks sat out while off; they restart from rest.
    idle: bool,
    rate: f32,
}

impl ModelStage {
    pub fn prepare(&mut self, rate: f32, fade_samples: usize, on: bool) {
        self.rate = rate;
        self.fader.set_fade(fade_samples);
        self.fader.each_mut(|p| p.prepare(rate));
        self.on_step = 1.0 / fade_samples.max(1) as f32;
        self.on = if on { 1.0 } else { 0.0 };
        self.idle = !on;
    }

    pub fn reset(&mut self) {
        self.fader.each_mut(|p| p.nets.iter_mut().for_each(Stage::reset));
    }

    /// Take a newly loaded model, if one is waiting. A payload built for
    /// another rate is refused (returns `Some(false)`: ask for a rebuild).
    pub fn poll(&mut self, exchange: &Exchange<ModelPayload>) -> Option<bool> {
        let rate = self.rate;
        let mut stale = false;
        let arrived = self.fader.poll(exchange, |p| {
            stale = (p.rate - rate).abs() > 0.5;
            !stale
        });
        if stale {
            Some(false)
        } else {
            arrived.then_some(true)
        }
    }

    /// The serial of the model that sounds.
    pub fn serial(&self) -> Option<u64> {
        self.fader.current().filter(|p| !p.nets.is_empty()).map(|p| p.serial)
    }

    /// `dry` (per channel, the drive already applied in `driven`) through
    /// the model, in place in `driven`; the dry level returns while off.
    pub fn process(&mut self, dry: &[Chunk; 2], driven: &mut [Chunk; 2], n: usize, active: usize, on: bool) {
        debug_assert!(n <= CHUNK);
        let target = if on { 1.0 } else { 0.0 };
        if self.on == 0.0 && !on {
            // Off and settled: the networks sit out.
            self.idle = true;
            for ch in 0..active {
                driven[ch][..n].copy_from_slice(&dry[ch][..n]);
            }
            return;
        }
        if self.idle {
            self.reset();
            self.idle = false;
        }
        // No model (or the "none" payload) is the dry signal, undriven.
        let mut incoming = *driven;
        let (current, next) = self.fader.both_mut();
        match current {
            Some(p) if !p.nets.is_empty() => p.run(driven, n, active),
            _ => *driven = *dry,
        }
        let fading = next.is_some();
        match next {
            Some(p) if !p.nets.is_empty() => p.run(&mut incoming, n, active),
            _ => incoming = *dry,
        }
        let mut g_done = false;
        for i in 0..n {
            // Once the fade lands, the rest of the chunk is the incoming
            // payload's (the fader has already made it current).
            let g = if g_done { 1.0 } else if fading { self.fader.step() } else { 0.0 };
            g_done |= g >= 1.0;
            self.on = glide(self.on, target, self.on_step);
            for ch in 0..active {
                let wet = driven[ch][i] + g * (incoming[ch][i] - driven[ch][i]);
                driven[ch][i] = dry[ch][i] + self.on * (wet - dry[ch][i]);
            }
        }
    }
}
