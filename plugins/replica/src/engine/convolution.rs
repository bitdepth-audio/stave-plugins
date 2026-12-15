//! The IR stage: the loaded impulse response (a cabinet, a room, a
//! hall) by stave-dsp's partitioned convolver, mixed by IR MIX, faded by
//! IR on/off, crossfaded on a swap.
//!
//! Zero latency: the convolver's first 64 taps run in direct form and
//! the rest in partitions from 64 samples up to [`LARGEST`] (Gardner's
//! non-uniform scheme, sizes chosen for least cost; a response under a
//! few thousand taps is uniformly partitioned at 64). Up to ten seconds
//! of response. The larger partitions step on the audio thread at their
//! boundaries, so the block where one steps costs more than the average
//! (bounded by `LARGEST`; tests/convolution.rs measures both).

use stave::dsp::primitives::spectral::Head;
use stave::dsp::{Convolver, ImpulseResponse, Stage};

use super::swap::{glide, Exchange, Fader};
use super::Chunk;

/// The partition the direct head covers, and the smallest run.
pub const BLOCK: usize = 64;
/// The largest partition: bounds the worst block.
pub const LARGEST: usize = 8_192;

/// A loaded response, its convolver built and prepared off the audio
/// thread (none: the stage passes its input through).
pub struct IrPayload {
    pub conv: Option<Convolver>,
    pub rate: f32,
    pub serial: u64,
}

impl IrPayload {
    /// The convolver for `response` at `rate` (allocates).
    pub fn new(response: &ImpulseResponse, rate: f32, serial: u64) -> Self {
        let mut conv = Convolver::non_uniform(response, BLOCK, LARGEST, Head::Direct);
        conv.prepare(rate);
        Self { conv: Some(conv), rate, serial }
    }

    pub fn none(rate: f32, serial: u64) -> Self {
        Self { conv: None, rate, serial }
    }

    pub fn prepare(&mut self, rate: f32) {
        if let Some(c) = &mut self.conv {
            c.prepare(rate);
        }
        self.rate = rate;
    }

    /// The response of `bufs` in place (left and right; a mono track
    /// feeds its one lane to both and keeps the left).
    fn run(&mut self, bufs: &mut [Chunk; 2], n: usize, active: usize) {
        let Some(conv) = &mut self.conv else { return };
        if active >= 2 {
            let [l, r] = bufs;
            conv.process_stereo(&mut l[..n], &mut r[..n]);
        } else {
            for s in &mut bufs[0][..n] {
                *s = conv.tick_stereo(*s, *s).0;
            }
        }
    }
}

#[derive(Default)]
pub struct IrStage {
    fader: Fader<IrPayload>,
    /// IR on/off, glided.
    on: f32,
    on_step: f32,
    idle: bool,
    rate: f32,
}

impl IrStage {
    pub fn prepare(&mut self, rate: f32, fade_samples: usize, on: bool) {
        self.rate = rate;
        self.fader.set_fade(fade_samples);
        self.fader.each_mut(|p| p.prepare(rate));
        self.on_step = 1.0 / fade_samples.max(1) as f32;
        self.on = if on { 1.0 } else { 0.0 };
        self.idle = !on;
    }

    pub fn reset(&mut self) {
        self.fader.each_mut(|p| {
            if let Some(c) = &mut p.conv {
                c.reset();
            }
        });
    }

    /// As [`ModelStage::poll`](super::model::ModelStage::poll).
    pub fn poll(&mut self, exchange: &Exchange<IrPayload>) -> Option<bool> {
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

    pub fn serial(&self) -> Option<u64> {
        self.fader.current().filter(|p| p.conv.is_some()).map(|p| p.serial)
    }

    /// `x` through the response in place, mixed: `x + on·mix·(h∗x − x)`;
    /// `mix` per sample.
    pub fn process(&mut self, x: &mut [Chunk; 2], n: usize, active: usize, on: bool, mix: &[f32]) {
        let target = if on { 1.0 } else { 0.0 };
        if self.on == 0.0 && !on {
            self.idle = true;
            return;
        }
        if self.idle {
            // Back on: the convolvers start from silence, not from the
            // input they heard before they were switched off.
            self.reset();
            self.idle = false;
        }
        let (mut wet, mut incoming) = (*x, *x);
        let (current, next) = self.fader.both_mut();
        if let Some(p) = current {
            p.run(&mut wet, n, active);
        }
        let fading = next.is_some();
        if let Some(p) = next {
            p.run(&mut incoming, n, active);
        }
        let mut g_done = false;
        for i in 0..n {
            // Once the fade lands, the rest of the chunk is the incoming
            // payload's (the fader has already made it current).
            let g = if g_done { 1.0 } else if fading { self.fader.step() } else { 0.0 };
            g_done |= g >= 1.0;
            self.on = glide(self.on, target, self.on_step);
            let amount = self.on * mix[i];
            for ch in 0..active {
                let h = wet[ch][i] + g * (incoming[ch][i] - wet[ch][i]);
                x[ch][i] += amount * (h - x[ch][i]);
            }
        }
    }
}
