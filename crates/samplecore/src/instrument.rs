//! What an instrument is: samples, the zones that play them, the slots
//! that group zones as round-robin takes over a key and velocity range,
//! and the articulations that own slots (docs/sampler/design.md §1).
//! Built and validated off the audio thread; immutable afterwards.

use std::ops::Range;

use crate::envelope::Ahdsr;
use crate::sample::Sample;
use crate::velocity::{VelCurve, VelXfade};
use crate::RrMode;

/// The choke fade of a drum kit's articulations, seconds.
pub const KIT_CHOKE_S: f32 = 0.04;

/// A zone's loop, in frames of its sample.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Loop {
    pub start: u32,
    /// Exclusive.
    pub end: u32,
    /// Crossfade length: the last `xfade` frames before `end` blend into
    /// the `xfade` frames before `start` (ARIA's `loop_crossfade`).
    pub xfade: u32,
    /// Loops only while the note is held (`loop_sustain`); otherwise
    /// for the whole note, release included (`loop_continuous`).
    pub sustain: bool,
}

impl Loop {
    pub fn len(&self) -> u32 {
        self.end - self.start
    }

    pub fn is_empty(&self) -> bool {
        self.end <= self.start
    }
}

/// What makes a zone's level over time.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Amp {
    /// A drum's: the take rings as recorded, under an exponential decay
    /// the articulation's `Voicing::decay` sets.
    Decay,
    /// A melodic zone's: an envelope, released by note-off.
    Envelope(Ahdsr),
}

/// The filter types a zone may have (SFZ `fil_type`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FilterKind {
    Lowpass1,
    Lowpass2,
    Highpass2,
    Bandpass2,
}

/// A zone's filter as authored.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ZoneFilter {
    pub kind: FilterKind,
    pub cutoff_hz: f32,
    /// Resonance peak, dB (0 = Butterworth).
    pub resonance_db: f32,
    /// Cents per key from key 60.
    pub keytrack: f32,
    /// Cents at full velocity.
    pub veltrack: f32,
    pub env: Ahdsr,
    /// Cents at full envelope.
    pub env_depth: f32,
}

/// How a choked voice stops.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Off {
    /// A linear fade, seconds.
    Fade(f32),
    /// Through its envelope's release (SFZ `off_mode=normal`).
    Release,
}

/// One sample, mapped: how it is pitched, looped, shaped and routed.
#[derive(Clone, Debug, PartialEq)]
pub struct Zone {
    pub sample: u32,
    /// The key at which the sample plays at its recorded pitch.
    pub root: f32,
    /// Cents per key (100 = chromatic, 0 = fixed pitch).
    pub keytrack: f32,
    /// Cents.
    pub tune: f32,
    pub offset: u32,
    /// Exclusive; at most the sample's length.
    pub end: u32,
    pub looping: Option<Loop>,
    /// Plays to its end whatever note-off does.
    pub one_shot: bool,
    /// Linear.
    pub gain: f32,
    /// −1..=1.
    pub pan: f32,
    pub amp: Amp,
    pub vel_curve: VelCurve,
    pub filter: Option<ZoneFilter>,
    /// The output bus the zone renders to.
    pub bus: u8,
    /// Starting this zone chokes every voice whose `off_by` equals its
    /// group (0 = no group).
    pub group: u32,
    pub off_by: u32,
    pub off: Off,
}

impl Zone {
    /// A drum take: one-shot, unpitched by key, under the decay control.
    pub fn one_shot(sample: u32, len: u32) -> Self {
        Self {
            sample,
            root: 60.0,
            keytrack: 0.0,
            tune: 0.0,
            offset: 0,
            end: len,
            looping: None,
            one_shot: true,
            gain: 1.0,
            pan: 0.0,
            amp: Amp::Decay,
            vel_curve: VelCurve::default(),
            filter: None,
            bus: 0,
            group: 0,
            off_by: 0,
            off: Off::Fade(KIT_CHOKE_S),
        }
    }
}

/// What starts a slot's zones.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Trigger {
    Attack,
    /// On note-off, attenuated by `decay_db` per second the note was
    /// held (SFZ `trigger=release`, `rt_decay`).
    Release { decay_db: f32 },
}

/// Zones that answer the same key and velocity range: one plays per
/// trigger, chosen by the round robin.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    /// Inclusive MIDI keys.
    pub keys: (u8, u8),
    /// Inclusive, 0..=1.
    pub vel: (f32, f32),
    pub xfade: VelXfade,
    pub trigger: Trigger,
    pub rr: RrMode,
    /// Zone indices, in take order.
    pub takes: Box<[u32]>,
    /// For [`RrMode::Random`]: each take's `[lo, hi)` range of the draw.
    pub rand: Box<[(f32, f32)]>,
}

impl Slot {
    pub fn answers(&self, key: u8, velocity: f32) -> bool {
        (self.keys.0..=self.keys.1).contains(&key) && self.vel.0 <= velocity && velocity <= self.vel.1
    }
}

/// How an articulation's velocity picks among its slots.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Layering {
    /// The slots are layers ordered by measured loudness; velocity walks
    /// them, crossfading neighbours at equal power ([`layer_mix`]).
    /// Every take of every layer is a one-shot; round robin is per
    /// articulation.
    ///
    /// [`layer_mix`]: crate::layer_mix
    Centres,
    /// Every slot whose key and velocity range holds the trigger plays
    /// (SFZ regions).
    Ranges,
}

/// Something a player triggers: a drum articulation, or a melodic
/// instrument's whole keyboard.
#[derive(Clone, Debug, PartialEq)]
pub struct Articulation {
    pub name: Box<str>,
    /// The physical body struck (drums).
    pub piece: u16,
    pub layering: Layering,
    /// Into [`Instrument::slots`].
    pub slots: Range<u32>,
    /// `key_slots[key_start[k]..key_start[k + 1]]`: the slots whose key
    /// range holds key `k` ([`Layering::Ranges`]).
    key_start: Box<[u32]>,
    key_slots: Box<[u32]>,
}

impl Articulation {
    /// The slots that answer key `key`, without allocating.
    pub fn slots_for_key(&self, key: u8) -> &[u32] {
        let k = usize::from(key.min(127));
        &self.key_slots[self.key_start[k] as usize..self.key_start[k + 1] as usize]
    }
}

/// A playable instrument.
#[derive(Clone, Debug, PartialEq)]
pub struct Instrument {
    pub name: Box<str>,
    pub samples: Box<[Sample]>,
    pub zones: Box<[Zone]>,
    pub slots: Box<[Slot]>,
    pub articulations: Box<[Articulation]>,
    /// Output buses the zones address (at least 1).
    pub buses: u8,
}

/// One articulation as a builder states it.
#[derive(Clone, Debug)]
pub struct ArticulationSpec {
    pub name: String,
    pub piece: u16,
    pub layering: Layering,
    pub slots: Vec<Slot>,
}

/// One drum articulation from takes: layers softest first, each a list
/// of round-robin takes ([`Instrument::kit`]).
#[derive(Clone, Debug)]
pub struct KitArticulation {
    pub name: String,
    pub piece: u16,
    /// 0 = none; strokes in one group damp each other.
    pub choke: u8,
    pub layers: Vec<Vec<Sample>>,
}

/// Why an instrument cannot be built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildError(pub String);

impl core::fmt::Display for BuildError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BuildError {}

impl Instrument {
    /// Build and validate. Every reference must resolve and every range
    /// must hold; the first violation is the error, naming where it is.
    pub fn build(name: &str, samples: Vec<Sample>, zones: Vec<Zone>, articulations: Vec<ArticulationSpec>) -> Result<Self, BuildError> {
        let err = |s: String| Err(BuildError(s));
        if articulations.is_empty() {
            return err("an instrument needs an articulation".into());
        }
        for (i, s) in samples.iter().enumerate() {
            if s.channels == 0 || s.channels > 2 {
                return err(format!("sample {i}: {} channels (mono or stereo only)", s.channels));
            }
            if s.is_empty() {
                return err(format!("sample {i}: no audio"));
            }
            if !(8_000.0..=384_000.0).contains(&s.rate) {
                return err(format!("sample {i}: sample rate {}", s.rate));
            }
        }
        let mut buses = 1u8;
        for (i, z) in zones.iter().enumerate() {
            let Some(s) = samples.get(z.sample as usize) else {
                return err(format!("zone {i}: no sample {}", z.sample));
            };
            let len = s.len() as u32;
            if z.offset >= z.end || z.end > len {
                return err(format!("zone {i}: offset {} / end {} outside the sample's {len} frames", z.offset, z.end));
            }
            if let Some(l) = z.looping {
                if l.is_empty() || l.start < z.offset || l.end > z.end {
                    return err(format!("zone {i}: loop {}..{} outside the zone's {}..{}", l.start, l.end, z.offset, z.end));
                }
                if l.xfade > l.len() || l.xfade > l.start {
                    return err(format!("zone {i}: loop crossfade of {} frames needs that much loop and lead-in", l.xfade));
                }
            }
            if !(z.gain.is_finite() && z.pan.is_finite() && z.root.is_finite() && z.tune.is_finite() && z.keytrack.is_finite()) {
                return err(format!("zone {i}: a non-finite gain, pan or pitch"));
            }
            buses = buses.max(z.bus.saturating_add(1));
        }
        let mut slots = Vec::new();
        let mut arts = Vec::with_capacity(articulations.len());
        for a in articulations {
            if a.slots.is_empty() {
                return err(format!("{}: no slots", a.name));
            }
            let first = slots.len() as u32;
            for (j, s) in a.slots.iter().enumerate() {
                let at = format!("{} slot {j}", a.name);
                if s.takes.is_empty() {
                    return err(format!("{at}: no takes"));
                }
                if let Some(&z) = s.takes.iter().find(|&&z| z as usize >= zones.len()) {
                    return err(format!("{at}: no zone {z}"));
                }
                if s.keys.0 > s.keys.1 || s.keys.1 > 127 || s.vel.0 > s.vel.1 {
                    return err(format!("{at}: empty key or velocity range"));
                }
                if s.rr == RrMode::Random && s.rand.len() != s.takes.len() {
                    return err(format!("{at}: a random range per take"));
                }
                if a.layering == Layering::Centres {
                    for &z in s.takes.iter() {
                        let zone = &zones[z as usize];
                        if zone.looping.is_some() || zone.amp != Amp::Decay || !zone.one_shot {
                            return err(format!("{at}: a layered (Centres) take must be a one-shot drum take"));
                        }
                    }
                }
            }
            if a.layering == Layering::Centres {
                let group = zones[a.slots[0].takes[0] as usize].group;
                if a.slots.iter().flat_map(|s| s.takes.iter()).any(|&z| zones[z as usize].group != group) {
                    return err(format!("{}: every layer of an articulation shares its choke group", a.name));
                }
            }
            let mut key_start = Vec::with_capacity(129);
            let mut key_slots = Vec::new();
            for k in 0..128u8 {
                key_start.push(key_slots.len() as u32);
                for (j, s) in a.slots.iter().enumerate() {
                    if (s.keys.0..=s.keys.1).contains(&k) {
                        key_slots.push(first + j as u32);
                    }
                }
            }
            key_start.push(key_slots.len() as u32);
            slots.extend(a.slots);
            arts.push(Articulation {
                name: a.name.into_boxed_str(),
                piece: a.piece,
                layering: a.layering,
                slots: first..slots.len() as u32,
                key_start: key_start.into_boxed_slice(),
                key_slots: key_slots.into_boxed_slice(),
            });
        }
        Ok(Self {
            name: name.into(),
            samples: samples.into_boxed_slice(),
            zones: zones.into_boxed_slice(),
            slots: slots.into_boxed_slice(),
            articulations: arts.into_boxed_slice(),
            buses,
        })
    }

    /// A drum kit: each articulation's layers become [`Layering::Centres`]
    /// slots of one-shot takes, round-robin [`RrMode::NoRepeat`], choked by
    /// group over [`KIT_CHOKE_S`].
    pub fn kit(name: &str, articulations: Vec<KitArticulation>) -> Result<Self, BuildError> {
        let mut samples = Vec::new();
        let mut zones = Vec::new();
        let mut specs = Vec::with_capacity(articulations.len());
        for a in articulations {
            let mut slots = Vec::with_capacity(a.layers.len());
            for layer in a.layers {
                let mut takes = Vec::with_capacity(layer.len());
                for s in layer {
                    let mut z = Zone::one_shot(samples.len() as u32, s.len() as u32);
                    z.group = u32::from(a.choke);
                    z.off_by = u32::from(a.choke);
                    takes.push(zones.len() as u32);
                    zones.push(z);
                    samples.push(s);
                }
                slots.push(Slot {
                    keys: (0, 127),
                    vel: (0.0, 1.0),
                    xfade: VelXfade::NONE,
                    trigger: Trigger::Attack,
                    rr: RrMode::NoRepeat,
                    takes: takes.into_boxed_slice(),
                    rand: Box::new([]),
                });
            }
            specs.push(ArticulationSpec { name: a.name, piece: a.piece, layering: Layering::Centres, slots });
        }
        Self::build(name, samples, zones, specs)
    }

    /// The slots of articulation `art`.
    pub fn slots_of(&self, art: usize) -> &[Slot] {
        let r = &self.articulations[art].slots;
        &self.slots[r.start as usize..r.end as usize]
    }

    /// The longest sample of articulation `art`, seconds.
    pub fn longest_of(&self, art: usize) -> f32 {
        self.slots_of(art)
            .iter()
            .flat_map(|s| s.takes.iter())
            .map(|&z| self.samples[self.zones[z as usize].sample as usize].seconds())
            .fold(0.0, f32::max)
    }

    /// Bytes of audio the instrument holds in memory.
    pub fn resident_bytes(&self) -> usize {
        self.samples.iter().map(Sample::resident_bytes).sum()
    }

    /// The longest release any zone has, seconds (a melodic tail).
    pub fn longest_release_s(&self) -> f32 {
        self.zones
            .iter()
            .map(|z| match z.amp {
                Amp::Envelope(e) => e.release,
                Amp::Decay => 0.0,
            })
            .fold(0.0, f32::max)
    }

    /// The longest sample in the instrument, seconds (what a tail must
    /// cover).
    pub fn longest_s(&self) -> f32 {
        (0..self.articulations.len()).map(|a| self.longest_of(a)).fold(0.0, f32::max)
    }
}
