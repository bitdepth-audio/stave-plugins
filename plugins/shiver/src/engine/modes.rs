//! `Modes` — the seven ways the wave moves the sound, each one frame at
//! a time from the same [`Ctx`] (where every channel's wave is, and the
//! knobs now). Every gain a mode computes glides to its target over
//! [`GLIDE_S`], so a jump in the wave (a sync switch, a host locate, a
//! square's corner) is never a click. With DEPTH 0 every mode but BIAS
//! passes its input bit for bit.
//!
//! | mode      | what the wave moves                                        |
//! |-----------|------------------------------------------------------------|
//! | AMPLITUDE | the level, `1 − d·(1 − wave)`; OPTICAL through a photocell  |
//! | BIAS      | an EL84 pair's grid bias (see `tube.rs`)                    |
//! | HARMONIC  | low and high bands in antiphase, equal power                |
//! | PAN       | left against right, equal power                             |
//! | SPIRAL    | five bands, each a fifth of a cycle behind the one under it |
//! | CHOP      | the level, a 16-step pattern of held levels                 |
//! | WARBLE    | the level, and the pitch (a delay that sags as it dips)     |

use crate::params::{AMPLITUDE, BIAS, CHOP, HARMONIC, MODE_COUNT, PAN, SPIRAL, WARBLE};

use super::bands::{Harmonic, Spiral, SPIRAL_BANDS};
use super::feed::TRACES;
use super::photocell::Photocell;
use super::tube::Tube;
use super::warble::Warble;
use super::wave::{chop, periodic, swung, EDGE_S, LOOP};

/// How fast every modulated gain glides to its target (time constant, s).
const GLIDE_S: f64 = 0.0015;
/// A glide this close to its target lands on it.
const LAND: f64 = 1e-9;

/// Everything a frame's modes read.
pub(super) struct Ctx {
    /// Each channel's clock position (cycles; the right one STEREO behind).
    pub pos: [f64; 2],
    pub hz: f64,
    pub depth: f64,
    pub shape: f64,
    pub lean: f64,
    pub swing: f64,
    pub thump: f64,
    /// OPTICAL's blend, 0..1.
    pub optical: f64,
    /// SPIRAL's turn, −1 (DOWN) .. 1 (UP), gliding between.
    pub turn: f64,
}

impl Ctx {
    /// Channel `c`'s periodic wave, `lag` cycles behind.
    #[inline]
    fn wave(&self, c: usize, lag: f64) -> f64 {
        let (_, phase, speed) = swung((self.pos[c] - lag).rem_euclid(LOOP), self.swing);
        periodic(phase, self.shape, self.lean, EDGE_S * self.hz * speed)
    }

    #[inline]
    fn chop(&self, c: usize) -> f64 {
        let (k, phase, speed) = swung(self.pos[c], self.swing);
        chop(k, phase, self.shape, self.lean, EDGE_S * self.hz * speed)
    }

    /// A level at depth: 1 at the top of the wave, 1 − depth at the dip.
    #[inline]
    fn gain(&self, wave: f64) -> f64 {
        1.0 - self.depth * (1.0 - wave)
    }
}

/// One-pole glide that lands exactly on its target.
#[derive(Clone, Copy)]
struct Glide {
    y: f64,
    fresh: bool,
}

impl Glide {
    const REST: Glide = Glide { y: 1.0, fresh: true };

    #[inline]
    fn go(&mut self, target: f64, k: f64) -> f64 {
        if self.fresh {
            self.fresh = false;
            self.y = target;
        } else if self.y != target {
            let next = self.y + (target - self.y) * k;
            self.y = if (target - next).abs() < LAND { target } else { next };
        }
        self.y
    }
}

pub(super) struct Modes {
    pub tube: Tube,
    pub harmonic: Harmonic,
    pub spiral: Spiral,
    pub warble: Warble,
    photo: [Photocell; 2],
    glides: [[[Glide; TRACES]; 2]; MODE_COUNT],
    /// WARBLE's delay swing (samples at 100% depth), gliding.
    warble_swing: Glide,
    k: f64,
    k_slow: f64,
}

impl Modes {
    pub(super) fn new() -> Self {
        Self {
            tube: Tube::new(),
            harmonic: Harmonic::default(),
            spiral: Spiral::default(),
            warble: Warble::new(),
            photo: [Photocell::new(); 2],
            glides: [[[Glide::REST; TRACES]; 2]; MODE_COUNT],
            warble_swing: Glide::REST,
            k: 1.0,
            k_slow: 1.0,
        }
    }

    pub(super) fn prepare(&mut self, sample_rate: f64) {
        self.k = 1.0 - (-1.0 / (GLIDE_S * sample_rate)).exp();
        self.k_slow = 1.0 - (-1.0 / (0.05 * sample_rate)).exp();
        self.tube.prepare(sample_rate);
        self.warble.prepare(sample_rate);
        for p in &mut self.photo {
            p.prepare(sample_rate);
        }
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        for m in 0..MODE_COUNT {
            self.enter(m);
        }
        self.warble.reset();
        self.warble_swing = Glide::REST;
    }

    /// Mode `m` is coming in: its state starts clean, its glides start
    /// where the wave is.
    pub(super) fn enter(&mut self, m: usize) {
        self.glides[m] = [[Glide::REST; TRACES]; 2];
        match m {
            AMPLITUDE => self.photo.iter_mut().for_each(Photocell::reset),
            BIAS => self.tube.reset(),
            HARMONIC => self.harmonic.reset(),
            SPIRAL => self.spiral.reset(),
            _ => {}
        }
    }

    /// The frame's input, into WARBLE's tape (every frame, whatever the
    /// mode); `swing` is the delay swing the rate now asks for.
    #[inline]
    pub(super) fn write(&mut self, x: [f32; 2], swing: f64) {
        self.warble.write(x);
        self.warble_swing.go(swing, self.k_slow);
    }

    /// Mode `m`'s output for input `x`; `show` gets the gains it moved.
    #[inline]
    pub(super) fn frame(&mut self, m: usize, x: [f32; 2], cx: &Ctx, show: &mut [f64; TRACES]) -> [f32; 2] {
        let k = self.k;
        let g = &mut self.glides[m];
        let mut y = x;
        match m {
            AMPLITUDE => {
                for c in 0..2 {
                    let w = g[c][0].go(cx.wave(c, 0.0), k);
                    let lit = self.photo[c].tick(w);
                    let gain = cx.gain(w + (lit - w) * cx.optical);
                    y[c] = (f64::from(x[c]) * gain) as f32;
                    show[c] = gain;
                }
            }
            BIAS => {
                for c in 0..2 {
                    let gain = cx.gain(g[c][0].go(cx.wave(c, 0.0), k));
                    let volts = self.tube.volts_for(gain);
                    y[c] = self.tube.tick(c, x[c], volts, cx.thump);
                    show[c] = gain;
                }
            }
            HARMONIC => {
                for c in 0..2 {
                    let s = g[c][0].go(cx.depth * (2.0 * cx.wave(c, 0.0) - 1.0), k);
                    let (low, high) = ((1.0 + s).sqrt(), (1.0 - s).sqrt());
                    y[c] = self.harmonic.tick(c, f64::from(x[c]), low, high) as f32;
                    if c == 0 {
                        (show[0], show[1]) = (low * core::f64::consts::FRAC_1_SQRT_2, high * core::f64::consts::FRAC_1_SQRT_2);
                    }
                }
            }
            PAN => {
                let s = g[0][0].go(cx.depth * (2.0 * cx.wave(0, 0.0) - 1.0), k);
                let (left, right) = ((1.0 + s).sqrt(), (1.0 - s).sqrt());
                y = [(f64::from(x[0]) * left) as f32, (f64::from(x[1]) * right) as f32];
                (show[0], show[1]) = (left * core::f64::consts::FRAC_1_SQRT_2, right * core::f64::consts::FRAC_1_SQRT_2);
            }
            SPIRAL => {
                for c in 0..2 {
                    let gains: [f64; SPIRAL_BANDS] = core::array::from_fn(|b| {
                        let lag = cx.turn * b as f64 / SPIRAL_BANDS as f64;
                        cx.gain(g[c][b].go(cx.wave(c, lag), k))
                    });
                    y[c] = self.spiral.tick(c, f64::from(x[c]), &gains) as f32;
                    if c == 0 {
                        show[..SPIRAL_BANDS].copy_from_slice(&gains);
                    }
                }
            }
            CHOP => {
                for c in 0..2 {
                    let gain = cx.gain(g[c][0].go(cx.chop(c), k));
                    y[c] = (f64::from(x[c]) * gain) as f32;
                    show[c] = gain;
                }
            }
            WARBLE => {
                let swing = self.warble_swing.y;
                for c in 0..2 {
                    let w = g[c][0].go(cx.wave(c, 0.0), k);
                    let gain = cx.gain(w);
                    let delay = cx.depth * swing * (1.0 - w);
                    y[c] = (f64::from(self.warble.read(c, delay)) * gain) as f32;
                    show[c] = gain;
                }
            }
            _ => {}
        }
        y
    }
}
