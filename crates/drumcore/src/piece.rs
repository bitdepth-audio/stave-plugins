//! The `Piece` contract, piece identifiers, articulations, and the unified
//! three-tier voicing (`Voicing`: white-box physics ↔ analogue circuit morph,
//! gray-box Wiener–Hammerstein punch, and black-box MLE neural residual).

use samplecore::{bipolar, stream, Hit};

pub mod clap;
pub mod crash;
pub mod hihat;
pub mod kick;
pub mod ride;
pub mod sidestick;
pub mod snare;
pub mod tom;

pub use clap::Clap;
pub use crash::Crash;
pub use hihat::HiHat;
pub use kick::Kick;
pub use ride::Ride;
pub use sidestick::Sidestick;
pub use snare::Snare;
pub use tom::{Tom, TomSize};

/// The ten bodies in a full drum kit (`DrumKit`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum PieceId {
    Kick = 0,
    Snare = 1,
    Sidestick = 2,
    TomLow = 3,
    TomMid = 4,
    TomHigh = 5,
    HiHat = 6,
    Ride = 7,
    Crash = 8,
    Clap = 9,
}

impl PieceId {
    pub const COUNT: usize = 10;

    pub const ALL: [PieceId; Self::COUNT] = [
        Self::Kick,
        Self::Snare,
        Self::Sidestick,
        Self::TomLow,
        Self::TomMid,
        Self::TomHigh,
        Self::HiHat,
        Self::Ride,
        Self::Crash,
        Self::Clap,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Kick => "kick",
            Self::Snare => "snare",
            Self::Sidestick => "rim",
            Self::TomLow => "tomlo",
            Self::TomMid => "tommid",
            Self::TomHigh => "tomhi",
            Self::HiHat => "hihat",
            Self::Ride => "ride",
            Self::Crash => "crash",
            Self::Clap => "clap",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Kick => "KICK",
            Self::Snare => "SNARE",
            Self::Sidestick => "RIM / STICK",
            Self::TomLow => "LOW TOM",
            Self::TomMid => "MID TOM",
            Self::TomHigh => "HIGH TOM",
            Self::HiHat => "HI-HAT",
            Self::Ride => "RIDE",
            Self::Crash => "CRASH",
            Self::Clap => "CLAP",
        }
    }

    /// Natural drummer/audience stereo perspective pan (-1 left .. +1 right).
    pub const fn default_pan(self) -> f32 {
        match self {
            Self::Kick => 0.0,
            Self::Snare => -0.08,
            Self::Sidestick => -0.10,
            Self::TomLow => 0.38,
            Self::TomMid => 0.10,
            Self::TomHigh => -0.18,
            Self::HiHat => -0.42,
            Self::Ride => 0.46,
            Self::Crash => -0.34,
            Self::Clap => 0.06,
        }
    }
}

/// Snare articulations.
pub mod snare_art {
    pub const HEAD: u16 = 0;
    pub const RIMSHOT: u16 = 1;
    pub const BUZZ: u16 = 2;
}

/// Hi-hat articulations.
pub mod hihat_art {
    pub const CLOSED: u16 = 0;
    pub const TIGHT: u16 = 1;
    pub const HALF: u16 = 2;
    pub const OPEN: u16 = 3;
    pub const PEDAL: u16 = 4;
    pub const SHANK: u16 = 5;
}

/// Ride articulations.
pub mod ride_art {
    pub const BOW: u16 = 0;
    pub const BELL: u16 = 1;
    pub const EDGE: u16 = 2;
}

/// Crash articulations.
pub mod crash_art {
    pub const EDGE: u16 = 0;
    pub const BOW: u16 = 1;
}

/// Real-time voicing for one kit piece.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Voicing {
    /// Linear output level (`0.0` = muted, `1.0` = 0 dB).
    pub gain: f32,
    /// Pitch ratio (`1.0` = default MLE-fitted fundamental).
    pub tune: f32,
    /// Decay multiplier (`1.0` = default MLE-fitted T60).
    pub decay: f32,
    /// Stereo placement (`-1.0` left .. `+1.0` right).
    pub pan: f32,
    /// Piece character (`0..=1`: beater click / snare wires / tom bend / cymbal sizzle / clap spread).
    pub character: f32,
    /// White-box morph (`0.0` = pure physical acoustic body, `1.0` = pure analogue circuit).
    pub circuit_mix: f32,
    /// Gray-box Wiener–Hammerstein drive/punch (`0.0` = linear bypass, `1.0` = MLE-fitted curve).
    pub gray_punch: f32,
    /// Black-box MLE neural transient/residual blend (`0.0` = off, `1.0` = MLE-fitted level).
    pub black_neural: f32,
    /// Per-hit human micro-variation depth (`0.0` = locked, `1.0` = natural human scatter).
    pub variation: f32,
}

impl Default for Voicing {
    fn default() -> Self {
        Self {
            gain: 1.0,
            tune: 1.0,
            decay: 1.0,
            pan: 0.0,
            character: 0.55,
            circuit_mix: 0.15,
            gray_punch: 1.0,
            black_neural: 1.0,
            variation: 0.6,
        }
    }
}

/// Seeded micro-variation coordinates for a strike:
/// `(strike_radius_jitter, strike_angle, rr_latent_a, rr_latent_b, force_jitter)`.
#[inline]
pub fn scatter(seed: u32, variation: f32) -> (f32, f32, f32, f32, f32) {
    let v = variation.clamp(0.0, 1.5);
    let r_jit = 0.09 * v * bipolar(stream(seed, 0x101));
    let theta = core::f32::consts::PI * (0.25 + 0.35 * v * bipolar(stream(seed, 0x202)));
    let rr_a = v * bipolar(stream(seed, 0x303));
    let rr_b = v * bipolar(stream(seed, 0x404));
    let f_jit = 1.0 + 0.055 * v * bipolar(stream(seed, 0x505));
    (r_jit, theta, rr_a, rr_b, f_jit)
}

/// Equal-power stereo panner on a stereo body signal.
#[inline]
pub fn apply_pan(l: f32, r: f32, pan: f32, gain: f32) -> (f32, f32) {
    let p = pan.clamp(-1.0, 1.0);
    let angle = (p + 1.0) * (core::f32::consts::FRAC_PI_4);
    let (s, c) = angle.sin_cos();
    // Preserve natural stereo body width while steering balance.
    let mid = 0.5 * (l + r);
    let side = 0.5 * (l - r) * (1.0 - 0.5 * p.abs());
    let pl = mid * c * core::f32::consts::SQRT_2 + side;
    let pr = mid * s * core::f32::consts::SQRT_2 - side;
    (pl * gain, pr * gain)
}

/// Every drum piece implements this allocation-free real-time interface.
pub trait Piece {
    fn prepare(&mut self, sample_rate: f32);
    fn reset(&mut self);
    fn set_voicing(&mut self, voicing: Voicing);
    fn strike(&mut self, hit: Hit);
    fn choke(&mut self) {}
    fn tick(&mut self) -> (f32, f32);
    fn awake(&self) -> bool;
}
