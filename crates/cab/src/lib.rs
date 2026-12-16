//! CAB: an amp head's output through a cabinet impulse response — one
//! of the head's three factory cabinets or the user's own file — after
//! the power amp, before OUTPUT. One implementation for every head
//! (Anvil, Halo); each brings its cabinets and its parameters.
//!
//! ```text
//! lib.rs       the audio thread's stage: convolver, cuts, mix, on/off
//! library.rs   what the stage, the loader and the face share; the session state
//! loader.rs    the loader thread: file reads and the user's convolver
//! impulse.rs   a response decoded, cut and measured (loudness, curve)
//! aiff.rs      the AIFF reader (WAV is stave-wav's)
//! cabinet.rs   a factory cabinet (its embedded file)
//! face.rs      the CAB page's parts: the cabinet window and LOAD, the response
//! ```
//!
//! Zero latency: stave-dsp's partitioned convolver with its first 64 taps
//! in direct form. A new response swaps in through its crossfading
//! wrapper (warmed on the live input for its length, then a 30 ms
//! raised-cosine fade), so a change never clicks; every response is
//! loudness-matched when it is built, so a change never jumps in level.
//!
//! Nothing on the audio thread allocates, locks or reads a file. The
//! factory cabinets (and the unit impulse USER plays without a file) are
//! built in `prepare`, two of each, so the selector swaps between them at
//! once and the same way every time; the user's response is built by the
//! loader at the engine's rate and offered, and a convolver the stage no
//! longer needs goes back to the loader to be dropped.

mod aiff;
pub mod cabinet;
pub mod face;
pub mod impulse;
pub mod library;
mod loader;

use stave::dsp::primitives::spectral::Crossfade;
use stave::prelude::*;

pub use cabinet::{Cabinet, FACTORY};
pub use library::{CabLibrary, Status, UserIr, USER};
pub use loader::Loader;

use library::{Payload, UNIT};
use stave::dsp::Convolver;

/// Every swap and the on/off move over this long.
const FADE_SECONDS: f32 = 0.03;
/// The cut filters' corners move this often while their knobs glide.
const CUT_INTERVAL: usize = 16;
/// The high cut's corner stays under this fraction of the rate.
const HIGH_CUT_LIMIT: f32 = 0.45;

/// What a convolver plays.
#[derive(Copy, Clone, Debug, PartialEq)]
enum Source {
    /// A factory cabinet, or [`UNIT`]: an entry of the pool.
    Pool(usize),
    /// The user's response of this serial.
    User(u64),
}

/// The cab's audio-thread side.
pub struct CabStage {
    /// The convolver and its swap; built in `prepare`.
    convolver: Option<Crossfade>,
    /// Two convolvers of each cabinet and of the unit impulse, built in
    /// `prepare` (one may sound while the other is swapped in).
    pool: Vec<[Option<Box<Convolver>>; 2]>,
    /// What the crossfade's sounding slot and its other slot hold.
    current: Option<Source>,
    previous: Option<Source>,
    /// The newest user convolver not sounding, and the newest serial.
    user: Option<(Box<Convolver>, u64)>,
    user_latest: u64,
    /// An empty shell, kept to carry a convolver back to the loader.
    shell: Option<Box<Payload>>,
    /// A shell on its way back, waiting for the exchange's return slot.
    retiring: Option<Box<Payload>>,
    /// A stale user convolver waiting for a shell.
    stale: Option<Box<Convolver>>,
    low_cut: [Biquad; 2],
    high_cut: [Biquad; 2],
    cuts: (f32, f32),
    /// The cab's share of the output, gliding on and off.
    on: f32,
    on_step: f32,
    /// Off and settled: the convolver is not run.
    idle: bool,
    rate: f32,
    counter: usize,
}

impl Default for CabStage {
    fn default() -> Self {
        Self {
            convolver: None,
            pool: Vec::new(),
            current: None,
            previous: None,
            user: None,
            user_latest: 0,
            shell: None,
            retiring: None,
            stale: None,
            low_cut: [Biquad::passthrough(), Biquad::passthrough()],
            high_cut: [Biquad::passthrough(), Biquad::passthrough()],
            cuts: (0.0, 0.0),
            on: 1.0,
            on_step: 1.0,
            idle: false,
            rate: 48_000.0,
            counter: 0,
        }
    }
}

impl CabStage {
    /// Ready at `rate` (allocates, as `prepare` may): the pool, the user's
    /// response if one is loaded, and the response `step` names sounding
    /// from the first block.
    pub fn prepare(&mut self, rate: f32, library: &CabLibrary, step: u32, on: bool) {
        self.rate = rate;
        let fade = ((FADE_SECONDS * rate) as usize).max(1);
        self.pool = (0..=UNIT)
            .map(|i| {
                let impulse = library.impulse_for(i);
                [Some(CabLibrary::convolver(&impulse, rate)), Some(CabLibrary::convolver(&impulse, rate))]
            })
            .collect();
        let (present, serial, _) = library.user_state();
        self.user = present
            .then(|| library.user())
            .flatten()
            .map(|u| (CabLibrary::convolver(&u.impulse, rate), serial));
        self.user_latest = if self.user.is_some() { serial } else { 0 };
        // Anything in flight was built for the old rate: dropped here, and
        // the loader builds the user's response again at this one.
        drop(library.exchange.take());
        library.request_rebuild();
        self.retiring = None;
        self.stale = None;
        let first = self.wanted(library, step).unwrap_or(Source::Pool(UNIT));
        let conv = self.take(first).unwrap_or_else(|| CabLibrary::convolver(&library.impulse_for(UNIT), rate));
        self.convolver = Some(Crossfade::new(*conv, fade));
        self.current = Some(first);
        self.previous = None;
        library.set_rate(rate);
        for filter in self.low_cut.iter_mut().chain(&mut self.high_cut) {
            filter.prepare(rate);
            filter.reset();
        }
        self.cuts = (0.0, 0.0);
        self.on_step = 1.0 / fade as f32;
        self.on = if on { 1.0 } else { 0.0 };
        self.idle = !on;
        self.counter = 0;
    }

    /// Back to silence. A swap in progress is abandoned (the crossfade
    /// keeps its sounding slot), so the next block swaps again.
    pub fn reset(&mut self, library: &CabLibrary) {
        if let Some(conv) = &mut self.convolver {
            if conv.swapping() {
                core::mem::swap(&mut self.current, &mut self.previous);
                // A user convolver left in the other slot is out of reach:
                // the loader builds it again.
                library.request_rebuild();
            }
            conv.reset();
        }
        for filter in self.low_cut.iter_mut().chain(&mut self.high_cut) {
            filter.reset();
        }
    }

    /// What should sound for `step`; `None` holds what sounds (a chosen
    /// file is still being read or built).
    fn wanted(&self, library: &CabLibrary, step: u32) -> Option<Source> {
        if (step as usize) < FACTORY {
            return Some(Source::Pool(step as usize));
        }
        let (present, serial, pending) = library.user_state();
        if present {
            (self.user_latest == serial).then_some(Source::User(serial))
        } else if pending {
            None
        } else {
            Some(Source::Pool(UNIT))
        }
    }

    /// A convolver for `source`, out of the pool or the user's spare.
    fn take(&mut self, source: Source) -> Option<Box<Convolver>> {
        match source {
            Source::Pool(i) => self.pool.get_mut(i)?.iter_mut().find_map(Option::take),
            Source::User(serial) => match self.user.take() {
                Some((conv, s)) if s == serial => Some(conv),
                other => {
                    self.user = other;
                    None
                }
            },
        }
    }

    /// `conv` (which played `source`) back where it came from; a user
    /// convolver a newer one replaced goes back to the loader.
    fn put_back(&mut self, source: Source, conv: Box<Convolver>) {
        match source {
            Source::Pool(i) => {
                if let Some(slot) = self.pool.get_mut(i).and_then(|p| p.iter_mut().find(|c| c.is_none())) {
                    *slot = Some(conv);
                }
            }
            Source::User(serial) if serial == self.user_latest && self.user.is_none() => self.user = Some((conv, serial)),
            Source::User(_) => self.stale = Some(conv),
        }
    }

    /// Once a block: hand back what is done with, take the user's newest
    /// response, and start a swap to what `step` names.
    pub fn poll(&mut self, library: &CabLibrary, step: u32) {
        if let Some(shell) = self.retiring.take() {
            if let Err(shell) = library.exchange.retire(shell) {
                self.retiring = Some(shell);
                return;
            }
        }
        if let (Some(conv), Some(mut shell)) = (self.stale.take(), self.shell.take()) {
            shell.conv = Some(conv);
            self.retiring = Some(shell);
            return;
        }
        if let Some(mut payload) = library.exchange.take() {
            let fresh = (payload.rate - self.rate).abs() <= 0.5;
            match payload.conv.take() {
                Some(conv) if fresh => {
                    self.user_latest = payload.serial;
                    payload.conv = self.user.replace((conv, payload.serial)).map(|(old, _)| old);
                }
                stale => payload.conv = stale,
            }
            if payload.conv.is_some() || self.shell.is_some() {
                self.retiring = Some(payload);
            } else {
                self.shell = Some(payload);
            }
        }
        let Some(wanted) = self.wanted(library, step) else { return };
        if Some(wanted) == self.current || self.convolver.as_ref().is_none_or(Crossfade::swapping) {
            return;
        }
        let Some(next) = self.take(wanted) else { return };
        let Some(crossfade) = self.convolver.as_mut() else { return };
        match crossfade.load(next) {
            Ok(displaced) => {
                if let (Some(conv), Some(source)) = (displaced, self.previous) {
                    self.put_back(source, conv);
                }
                self.previous = self.current;
                self.current = Some(wanted);
            }
            Err(next) => self.put_back(wanted, next),
        }
    }

    /// One frame of the head's output through the cab: `mix` of the
    /// cabinet against the head, `low`/`high` the cut corners (Hz). Off
    /// and settled, `inputs` come back untouched, bit for bit.
    #[inline]
    pub fn process_frame(&mut self, inputs: [f32; 2], channels: usize, on: bool, mix: f32, low: f32, high: f32) -> [f32; 2] {
        let target = if on { 1.0 } else { 0.0 };
        let swapping = self.convolver.as_ref().is_some_and(Crossfade::swapping);
        if self.on == 0.0 && !on && !swapping {
            self.idle = true;
            return inputs;
        }
        if self.idle {
            // Back on: the convolver starts from silence, not from what it
            // heard before it was switched off.
            if let Some(conv) = &mut self.convolver {
                conv.reset();
            }
            for filter in self.low_cut.iter_mut().chain(&mut self.high_cut) {
                filter.reset();
            }
            self.idle = false;
        }
        if self.counter.is_multiple_of(CUT_INTERVAL) {
            self.set_cuts(low, high);
        }
        self.counter = self.counter.wrapping_add(1);
        let (left, right) = (inputs[0], if channels > 1 { inputs[1] } else { inputs[0] });
        let (wet_left, wet_right) = match &mut self.convolver {
            Some(conv) => conv.tick_stereo(left, right),
            None => (left, right),
        };
        self.on = if self.on < target { (self.on + self.on_step).min(target) } else { (self.on - self.on_step).max(target) };
        let amount = self.on * mix;
        let mut outputs = inputs;
        for (channel, wet) in [wet_left, wet_right].into_iter().enumerate().take(channels.min(2)) {
            let cut = self.high_cut[channel].tick(self.low_cut[channel].tick(wet));
            outputs[channel] = inputs[channel] + amount * (cut - inputs[channel]);
        }
        outputs
    }

    fn set_cuts(&mut self, low: f32, high: f32) {
        let high = high.min(HIGH_CUT_LIMIT * self.rate);
        if (low, high) == self.cuts {
            return;
        }
        self.cuts = (low, high);
        for filter in &mut self.low_cut {
            filter.set(FilterSpec::Highpass { frequency: hz(low), q: 0.71 });
        }
        for filter in &mut self.high_cut {
            filter.set(FilterSpec::Lowpass { frequency: hz(high), q: 0.71 });
        }
    }

    /// The longest the cab rings after its input stops, samples.
    pub fn tail(&self) -> u32 {
        (impulse::MAX_SECONDS * self.rate) as u32
    }
}
