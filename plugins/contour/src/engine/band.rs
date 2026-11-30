//! `Band` — one slot running: its stages on its part of the stereo
//! image, the dynamics that move its gain, and the fades that let it
//! switch in, out or change type without a click.
//!
//! * Frequency (in octaves), gain and Q glide toward the knobs at the
//!   control rate; the dynamic offset rides on the gain. Each control
//!   tick computes the stages for the glided shape and the per-sample
//!   coefficients are interpolated linearly to them across the tick, so
//!   a moving band never steps.
//! * The detector is a band-pass at the band's frequency on the band's
//!   own placement signal, its power followed with ATTACK/RELEASE; above
//!   THRESHOLD the gain moves toward RANGE (0.75 dB a dB, a 6 dB knee).
//! * A band fades its effect (`wet`) in and out over [`FADE_S`]; a type,
//!   slope or stereo change fades out, swaps and fades back in. A band
//!   fully out costs nothing and touches nothing.

use crate::response::{bandpass, Kind, Shape, Stage, MAX_STAGES};

/// The control tick, in samples.
pub(super) const CONTROL: usize = 16;
/// Switching fades.
pub(super) const FADE_S: f32 = 0.012;
/// The glide of frequency, gain and Q.
const GLIDE_S: f64 = 0.02;
/// Above threshold the gain moves this many dB per dB.
const SLOPE: f64 = 0.75;
/// The soft knee's width (dB).
const KNEE: f64 = 6.0;

/// Where in the stereo image a band works.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum Place {
    Stereo,
    Left,
    Right,
    Mid,
    Side,
}

impl Place {
    pub(super) fn from_index(i: u32) -> Place {
        [Place::Stereo, Place::Left, Place::Right, Place::Mid, Place::Side][(i as usize).min(4)]
    }
}

/// What the knobs say this block.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) struct Settings {
    /// Used and on.
    pub active: bool,
    pub kind: Kind,
    pub slope: usize,
    pub place: Place,
    pub freq: f64,
    pub gain: f64,
    pub q: f64,
    pub range: f64,
    pub threshold: f64,
    pub attack_ms: f64,
    pub release_ms: f64,
}

/// One stage's per-sample coefficients (Simper's a1..a3 and the mix).
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub(super) struct Coefs {
    a1: f32,
    a2: f32,
    a3: f32,
    m0: f32,
    m1: f32,
    m2: f32,
}

impl Coefs {
    pub(super) fn of(s: &Stage) -> Coefs {
        let a1 = 1.0 / (1.0 + s.g * (s.g + s.k));
        let a2 = s.g * a1;
        Coefs { a1: a1 as f32, a2: a2 as f32, a3: (s.g * a2) as f32, m0: s.m0 as f32, m1: s.m1 as f32, m2: s.m2 as f32 }
    }

    fn step_to(&self, to: &Coefs, n: f32) -> Coefs {
        Coefs {
            a1: (to.a1 - self.a1) / n,
            a2: (to.a2 - self.a2) / n,
            a3: (to.a3 - self.a3) / n,
            m0: (to.m0 - self.m0) / n,
            m1: (to.m1 - self.m1) / n,
            m2: (to.m2 - self.m2) / n,
        }
    }

    #[inline]
    fn advance(&mut self, by: &Coefs) {
        self.a1 += by.a1;
        self.a2 += by.a2;
        self.a3 += by.a3;
        self.m0 += by.m0;
        self.m1 += by.m1;
        self.m2 += by.m2;
    }
}

/// The two integrator states of a TPT state-variable filter.
#[derive(Copy, Clone, Debug, Default)]
pub(super) struct Svf {
    ic1: f32,
    ic2: f32,
}

impl Svf {
    #[inline]
    pub(super) fn tick(&mut self, c: &Coefs, v0: f32) -> f32 {
        let v3 = v0 - self.ic2;
        let v1 = c.a1 * self.ic1 + c.a2 * v3;
        let v2 = self.ic2 + c.a2 * self.ic1 + c.a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        c.m0 * v0 + c.m1 * v1 + c.m2 * v2
    }
}

pub(super) struct Band {
    /// What the stages realize now (changes only while faded out).
    kind: Kind,
    slope: usize,
    place: Place,
    n: usize,
    /// How much of the band's effect is in (0 = none, untouched).
    wet: f32,
    fade: f32,
    target: Settings,
    /// The glided shape: log2 frequency, gain, ln Q.
    octave: f64,
    gain: f64,
    log_q: f64,
    primed: bool,
    cur: [Coefs; MAX_STAGES],
    step: [Coefs; MAX_STAGES],
    state: [[Svf; 2]; MAX_STAGES],
    /// The detector: its band-pass per channel and the followed power.
    detector: Coefs,
    det: [Svf; 2],
    power: f32,
    attack: f32,
    release: f32,
    /// The dynamic gain offset now (dB).
    offset: f64,
    glide: f64,
    sr: f64,
}

impl Band {
    pub(super) fn new(target: Settings) -> Band {
        Band {
            kind: target.kind,
            slope: target.slope,
            place: target.place,
            n: 1,
            wet: 0.0,
            fade: 1.0 / (FADE_S * 48_000.0),
            target,
            octave: target.freq.log2(),
            gain: target.gain,
            log_q: target.q.ln(),
            primed: false,
            cur: [Coefs::default(); MAX_STAGES],
            step: [Coefs::default(); MAX_STAGES],
            state: [[Svf::default(); 2]; MAX_STAGES],
            detector: Coefs::default(),
            det: [Svf::default(); 2],
            power: 0.0,
            attack: 1.0,
            release: 1.0,
            offset: 0.0,
            glide: 1.0,
            sr: 48_000.0,
        }
    }

    pub(super) fn prepare(&mut self, sr: f32) {
        self.sr = f64::from(sr);
        self.fade = 1.0 / (FADE_S * sr);
        self.glide = 1.0 - (-(CONTROL as f64) / (GLIDE_S * self.sr)).exp();
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        self.wet = 0.0;
        self.primed = false;
        self.state = [[Svf::default(); 2]; MAX_STAGES];
        self.det = [Svf::default(); 2];
        self.power = 0.0;
        self.offset = 0.0;
        self.step = [Coefs::default(); MAX_STAGES];
    }

    /// This block's knobs.
    pub(super) fn set(&mut self, s: Settings) {
        self.target = s;
        let ms = |t: f64| (1.0 - (-1.0 / (t.max(0.05) * 0.001 * self.sr)).exp()) as f32;
        self.attack = ms(s.attack_ms);
        self.release = ms(s.release_ms);
    }

    /// The band touches nothing now.
    #[inline]
    pub(super) fn idle(&self) -> bool {
        self.wet == 0.0 && !self.target.active
    }

    fn same_config(&self) -> bool {
        self.kind == self.target.kind && self.slope == self.target.slope && self.place == self.target.place
    }

    fn dynamic(&self) -> bool {
        self.kind.has_gain() && self.target.range != 0.0
    }

    /// The live shape now (glided, with the dynamic offset).
    pub(super) fn shape(&self) -> Shape {
        Shape { kind: self.kind, freq: self.octave.exp2(), gain: self.gain + self.offset, q: self.log_q.exp(), slope: self.slope }
    }

    /// The part of the image the band works on now.
    pub(super) fn place(&self) -> Place {
        self.place
    }

    /// The dynamic gain offset now (dB).
    pub(super) fn offset(&self) -> f64 {
        if self.idle() {
            0.0
        } else {
            self.offset
        }
    }

    /// Once a control tick: glide, follow the detector, aim the stages.
    pub(super) fn control(&mut self) {
        if self.wet == 0.0 && !self.same_config() {
            // Faded out: take the new configuration and start clean.
            self.kind = self.target.kind;
            self.slope = self.target.slope;
            self.place = self.target.place;
            self.state = [[Svf::default(); 2]; MAX_STAGES];
            self.det = [Svf::default(); 2];
            self.power = 0.0;
            self.primed = false;
        }
        if self.idle() {
            self.primed = false;
            return;
        }
        let t = self.target;
        let (octave, log_q) = (t.freq.log2(), t.q.ln());
        if self.primed {
            self.octave += (octave - self.octave) * self.glide;
            self.gain += (t.gain - self.gain) * self.glide;
            self.log_q += (log_q - self.log_q) * self.glide;
        } else {
            (self.octave, self.gain, self.log_q) = (octave, t.gain, log_q);
        }
        self.offset = if self.dynamic() {
            // The followed power is a sine's mean square: ×2 is its peak².
            let level = 10.0 * (2.0 * f64::from(self.power)).max(1e-12).log10();
            let over = level - t.threshold;
            let soft = if over <= -KNEE / 2.0 {
                0.0
            } else if over < KNEE / 2.0 {
                (over + KNEE / 2.0).powi(2) / (2.0 * KNEE)
            } else {
                over
            };
            t.range.signum() * (soft * SLOPE).min(t.range.abs())
        } else {
            0.0
        };
        let shape = self.shape();
        self.n = shape.sections();
        let stages = shape.stages(self.sr);
        for i in 0..self.n {
            let to = Coefs::of(&stages[i]);
            if self.primed {
                self.step[i] = self.cur[i].step_to(&to, CONTROL as f32);
            } else {
                self.cur[i] = to;
                self.step[i] = Coefs::default();
            }
        }
        self.detector = Coefs::of(&bandpass(shape.freq, shape.q.max(0.7), self.sr));
        self.primed = true;
    }

    /// One frame through the band.
    #[inline]
    pub(super) fn tick(&mut self, l: f32, r: f32) -> (f32, f32) {
        if !self.primed {
            return (l, r);
        }
        let on = self.target.active && self.same_config();
        self.wet = if on { (self.wet + self.fade).min(1.0) } else { (self.wet - self.fade).max(0.0) };
        if self.wet == 0.0 {
            return (l, r);
        }
        if self.dynamic() {
            let e = match self.place {
                Place::Stereo => {
                    let a = self.det[0].tick(&self.detector, l);
                    let b = self.det[1].tick(&self.detector, r);
                    (a * a).max(b * b)
                }
                Place::Left => self.det[0].tick(&self.detector, l).powi(2),
                Place::Right => self.det[0].tick(&self.detector, r).powi(2),
                Place::Mid => self.det[0].tick(&self.detector, 0.5 * (l + r)).powi(2),
                Place::Side => self.det[0].tick(&self.detector, 0.5 * (l - r)).powi(2),
            };
            self.power += (e - self.power) * if e > self.power { self.attack } else { self.release };
        }
        for i in 0..self.n {
            self.cur[i].advance(&self.step[i]);
        }
        let (cur, state, n) = (&self.cur, &mut self.state, self.n);
        let run = |st: &mut [[Svf; 2]; MAX_STAGES], ch: usize, mut x: f32| {
            for i in 0..n {
                x = st[i][ch].tick(&cur[i], x);
            }
            x
        };
        let (yl, yr) = match self.place {
            Place::Stereo => (run(state, 0, l), run(state, 1, r)),
            Place::Left => (run(state, 0, l), r),
            Place::Right => (l, run(state, 1, r)),
            Place::Mid => {
                let (m, s) = (0.5 * (l + r), 0.5 * (l - r));
                let m = run(state, 0, m);
                (m + s, m - s)
            }
            Place::Side => {
                let (m, s) = (0.5 * (l + r), 0.5 * (l - r));
                let s = run(state, 0, s);
                (m + s, m - s)
            }
        };
        if self.wet < 1.0 {
            (l + self.wet * (yl - l), r + self.wet * (yr - r))
        } else {
            (yl, yr)
        }
    }
}
