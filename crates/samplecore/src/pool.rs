//! The voice pool: hits and notes in, a stereo sum (or one per bus) out.
//! Owns what is shared across voices: round-robin memory, choke groups,
//! the steal policy, held notes (note-off, the sustain pedal, release
//! triggers) and the bend.
//!
//! Realtime contract: the [`Instrument`] is built and shared (`Arc`)
//! before the audio thread sees it; the pool allocates only in `new`;
//! every other call is allocation-, lock- and syscall-free.

use std::sync::Arc;

use crate::instrument::{Instrument, Layering, Slot, Trigger};
use crate::streaming::{self, Bank, Deadline};
use crate::voice::{SampleVoice, Shape, Voicing, ZoneStart};
use crate::{random_take, Hit, Note, NoteTag, RoundRobin, RrMode, Variation};

/// A voice waiting for its stolen slot's 2 ms fade to land.
#[derive(Copy, Clone, Debug)]
enum Pending {
    /// A drum hit; its take is chosen when it starts.
    Hit(Hit, NoteTag),
    /// One zone of a note, already chosen.
    Zone { zone: u32, start: ZoneStart, seed: u32, released: bool },
}

/// A key held down (for its release triggers).
#[derive(Copy, Clone, Debug)]
struct Held {
    down: bool,
    /// Released while the pedal held it.
    deferred: bool,
    velocity: f32,
    seed: u32,
    /// The pool's frame count at note-on.
    at: u64,
    tag: NoteTag,
}

const UP: Held = Held { down: false, deferred: false, velocity: 0.0, seed: 0, at: 0, tag: NoteTag::NONE };

/// `V` voices over one shared [`Instrument`].
pub struct Pool<const V: usize> {
    inst: Arc<Instrument>,
    /// The voices' streaming slots, when any sample streams.
    bank: Option<Arc<Bank>>,
    voices: [SampleVoice; V],
    pending: [Option<Pending>; V],
    /// One per slot; a [`Layering::Centres`] articulation uses its first
    /// slot's.
    round_robin: Box<[RoundRobin]>,
    voicing: Box<[Voicing]>,
    shape: Shape,
    depth: f32,
    clock: u64,
    frame: u64,
    sample_rate: f32,
    keys: [Held; 128],
    pedal: bool,
    bend: f32,
}

impl<const V: usize> Pool<V> {
    /// A pool over `inst`. Allocates.
    pub fn new(inst: Arc<Instrument>) -> Self {
        crate::interp::warm();
        let bank = inst.samples.iter().any(|s| s.file.is_some()).then(|| Bank::new(streaming::files_of(&inst), V, 2));
        let mut voices: [SampleVoice; V] = core::array::from_fn(|_| SampleVoice::new());
        if let Some(b) = bank.as_ref() {
            for (i, v) in voices.iter_mut().enumerate() {
                v.attach(Arc::clone(b), i);
            }
        }
        Self {
            bank,
            voices,
            pending: [None; V],
            round_robin: vec![RoundRobin::new(); inst.slots.len()].into_boxed_slice(),
            voicing: vec![Voicing::default(); inst.articulations.len()].into_boxed_slice(),
            shape: Shape::default(),
            depth: 1.0,
            clock: 0,
            frame: 0,
            sample_rate: 48_000.0,
            keys: [UP; 128],
            pedal: false,
            bend: 0.0,
            inst,
        }
    }

    pub fn instrument(&self) -> &Arc<Instrument> {
        &self.inst
    }

    /// Frames played as silence because the disk was late.
    pub fn underruns(&self) -> u64 {
        self.bank.as_ref().map_or(0, |b| b.underruns())
    }

    /// Late frames: silence (live) or a wait (offline bounces, tests).
    pub fn set_deadline(&self, d: Deadline) {
        if let Some(b) = self.bank.as_ref() {
            b.set_deadline(d);
        }
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate;
        for v in &mut self.voices {
            v.prepare(sample_rate);
        }
        self.reset();
    }

    /// Silence, and forget the round-robin history and held notes: a
    /// reset pool plays exactly as a fresh one.
    pub fn reset(&mut self) {
        for v in &mut self.voices {
            v.reset();
        }
        self.pending = [None; V];
        for rr in self.round_robin.iter_mut() {
            rr.reset();
        }
        self.clock = 0;
        self.frame = 0;
        self.keys = [UP; 128];
        self.pedal = false;
        self.bend = 0.0;
    }

    /// How articulation `art` is voiced from now on; sounding voices of
    /// it glide to the new level and pan.
    pub fn set_voicing(&mut self, art: usize, voicing: Voicing) {
        if self.voicing[art] == voicing {
            return;
        }
        self.voicing[art] = voicing;
        for v in self.voices.iter_mut().filter(|v| v.active() && usize::from(v.articulation) == art) {
            v.set_voicing(voicing);
        }
    }

    /// The macros over melodic zones, for voices that start from now on.
    pub fn set_shape(&mut self, shape: Shape) {
        self.shape = shape;
    }

    /// Micro-variation depth, 0..=1.
    pub fn set_variation(&mut self, depth: f32) {
        self.depth = depth.clamp(0.0, 1.0);
    }

    /// Pitch bend, semitones, for every sounding melodic voice.
    pub fn set_bend(&mut self, semitones: f32) {
        if semitones == self.bend {
            return;
        }
        self.bend = semitones;
        for v in self.voices.iter_mut() {
            v.set_bend(semitones);
        }
    }

    /// Fade every voice whose `off_by` is `group` (0 = no group).
    fn choke_group(&mut self, group: u32) {
        if group == 0 {
            return;
        }
        let inst = &self.inst;
        for v in self.voices.iter_mut() {
            if v.active() && v.off_by == group {
                v.fade_out(inst, false);
            }
        }
    }

    /// A free slot, or a steal: the quietest sounding voice (oldest among
    /// equals) fades over 2 ms and `pending` takes its slot when it lands.
    /// A slot already waiting on a steal is skipped while another can be
    /// taken, so a pending voice is never lost.
    fn allocate(&mut self, pending: Pending) -> Option<usize> {
        if let Some(i) = self.voices.iter().position(|v| !v.active()) {
            return Some(i);
        }
        let free = |i: &usize| self.pending[*i].is_none();
        let candidates = if (0..V).any(|i| free(&i)) { 0..V } else { 0..0 };
        let i = candidates
            .filter(free)
            .min_by(|&a, &b| {
                let (va, vb) = (&self.voices[a], &self.voices[b]);
                va.level().total_cmp(&vb.level()).then(va.age.cmp(&vb.age))
            })
            .unwrap_or(0);
        self.voices[i].fade_out(&self.inst, true);
        self.pending[i] = Some(pending);
        None
    }

    /// Play drum `hit` now. A [`Layering::Centres`] articulation plays its
    /// velocity layers in one voice; a [`Layering::Ranges`] one plays every
    /// slot whose velocity range holds the hit.
    pub fn trigger(&mut self, hit: Hit, tag: NoteTag) {
        let art = usize::from(hit.articulation);
        if art >= self.inst.articulations.len() || hit.velocity <= 0.0 {
            return;
        }
        let inst = Arc::clone(&self.inst);
        let a = &inst.articulations[art];
        match a.layering {
            Layering::Centres => {
                let first = &inst.slots[a.slots.start as usize];
                let group = inst.zones[first.takes[0] as usize].group;
                self.choke_group(group);
                if let Some(slot) = self.allocate(Pending::Hit(hit, tag)) {
                    self.start(slot, Pending::Hit(hit, tag));
                }
            }
            Layering::Ranges => {
                let start = ZoneStart {
                    articulation: hit.articulation,
                    piece: hit.piece,
                    tag,
                    key: 60.0,
                    velocity: hit.velocity,
                    gain: 1.0,
                    bend: 0.0,
                };
                for s in a.slots.clone() {
                    let slot = &inst.slots[s as usize];
                    if slot.trigger == Trigger::Attack && slot.vel.0 <= hit.velocity && hit.velocity <= slot.vel.1 {
                        self.start_slot(s, start, hit.seed);
                    }
                }
            }
        }
    }

    /// Play melodic `note` on articulation 0 (its key decides the slots).
    pub fn note_on(&mut self, note: Note, tag: NoteTag) {
        if note.velocity <= 0.0 || self.inst.articulations.is_empty() {
            return;
        }
        let key = note.key.min(127);
        self.keys[usize::from(key)] =
            Held { down: true, deferred: false, velocity: note.velocity, seed: note.seed, at: self.frame, tag };
        let start = ZoneStart { articulation: 0, piece: 0, tag, key: f32::from(key), velocity: note.velocity, gain: 1.0, bend: self.bend };
        let inst = Arc::clone(&self.inst);
        for &s in inst.articulations[0].slots_for_key(key) {
            let slot = &inst.slots[s as usize];
            if slot.trigger == Trigger::Attack && slot.answers(key, note.velocity) {
                self.start_slot(s, start, note.seed);
            }
        }
    }

    /// Choose `s`'s take, choke its group, and start (or queue) it.
    fn start_slot(&mut self, s: u32, mut start: ZoneStart, seed: u32) {
        let inst = Arc::clone(&self.inst);
        let slot: &Slot = &inst.slots[s as usize];
        let take = match slot.rr {
            RrMode::NoRepeat => Some(self.round_robin[s as usize].next(slot.takes.len(), seed)),
            RrMode::Cycle => Some(self.round_robin[s as usize].cycle(slot.takes.len())),
            RrMode::Random => {
                let t = random_take(&slot.rand, seed);
                if let Some(t) = t {
                    self.round_robin[s as usize].chose(t);
                }
                t
            }
        };
        let Some(take) = take else { return };
        start.gain *= slot.xfade.gain(start.velocity);
        if start.gain <= 0.0 {
            return;
        }
        let zone = slot.takes[take];
        self.choke_group(inst.zones[zone as usize].group);
        let p = Pending::Zone { zone, start, seed, released: false };
        if let Some(i) = self.allocate(p) {
            self.start(i, p);
        }
    }

    fn start(&mut self, slot: usize, p: Pending) {
        let depth = self.depth;
        let var = |seed| Variation::of(seed, depth);
        match p {
            Pending::Hit(hit, tag) => {
                let art = usize::from(hit.articulation);
                let slots = self.inst.slots_of(art);
                let takes = slots.iter().map(|l| l.takes.len()).max().unwrap_or(1);
                let rr = self.inst.articulations[art].slots.start as usize;
                let take = self.round_robin[rr].next(takes, hit.seed);
                self.clock += 1;
                let v = var(hit.seed);
                self.voices[slot].start_hit(&self.inst, &hit, tag, take, self.voicing[art], v, self.clock);
            }
            Pending::Zone { zone, start, seed, released } => {
                self.clock += 1;
                let v = var(seed);
                let voicing = self.voicing[usize::from(start.articulation)];
                self.voices[slot].start_zone(&self.inst, zone, &start, voicing, &self.shape, v, self.clock);
                self.voices[slot].set_bend(self.bend);
                if released {
                    self.voices[slot].release(&self.inst);
                }
            }
        }
    }

    /// Note-off for `tag`: its voices release (or wait for the pedal), and
    /// its key's release triggers play.
    pub fn note_off(&mut self, tag: NoteTag) {
        let inst = &self.inst;
        for (v, p) in self.voices.iter_mut().zip(self.pending.iter_mut()) {
            if let Some(Pending::Zone { start, released, .. }) = p.as_mut() {
                if start.tag.matches(&tag) {
                    *released = true;
                }
            }
            if v.active() && v.held && v.tag.matches(&tag) {
                if self.pedal {
                    v.held = false;
                    v.sustained = true;
                } else {
                    v.release(inst);
                }
            }
        }
        for k in 0..128 {
            let h = self.keys[k];
            if h.down && h.tag.matches(&tag) {
                if self.pedal {
                    self.keys[k].deferred = true;
                } else {
                    self.keys[k].down = false;
                    self.release_triggers(k as u8, h);
                }
            }
        }
    }

    /// The sustain pedal: down holds note-offs, up lets them go.
    pub fn sustain(&mut self, down: bool) {
        if self.pedal == down {
            return;
        }
        self.pedal = down;
        if down {
            return;
        }
        let inst = &self.inst;
        for v in self.voices.iter_mut() {
            if v.active() && v.sustained {
                v.sustained = false;
                v.release(inst);
            }
        }
        for k in 0..128 {
            let h = self.keys[k];
            if h.down && h.deferred {
                self.keys[k] = UP;
                self.release_triggers(k as u8, h);
            }
        }
    }

    fn release_triggers(&mut self, key: u8, h: Held) {
        let Some(a) = self.inst.articulations.first() else { return };
        if a.layering != Layering::Ranges {
            return;
        }
        let held_s = (self.frame - h.at) as f32 / self.sample_rate;
        let inst = Arc::clone(&self.inst);
        for &s in inst.articulations[0].slots_for_key(key) {
            let slot = &inst.slots[s as usize];
            if let Trigger::Release { decay_db } = slot.trigger {
                if slot.answers(key, h.velocity) {
                    let gain = 10f32.powf(-decay_db * held_s / 20.0);
                    let start = ZoneStart {
                        articulation: 0,
                        piece: 0,
                        tag: NoteTag::NONE,
                        key: f32::from(key),
                        velocity: h.velocity,
                        gain,
                        bend: self.bend,
                    };
                    self.start_slot(s, start, h.seed ^ 0x5245_4C53);
                }
            }
        }
    }

    /// Choke every sounding voice of articulation `art`.
    pub fn choke(&mut self, art: usize) {
        let inst = &self.inst;
        for v in self.voices.iter_mut().filter(|v| v.active() && usize::from(v.articulation) == art) {
            v.fade_out(inst, false);
        }
    }

    /// Choke every voice of the note `tag` names.
    pub fn choke_note(&mut self, tag: NoteTag) {
        let inst = &self.inst;
        for v in self.voices.iter_mut().filter(|v| v.active() && v.tag.matches(&tag)) {
            v.fade_out(inst, false);
        }
    }

    #[inline]
    fn advance(&mut self, i: usize) {
        if !self.voices[i].active() {
            if let Some(p) = self.pending[i].take() {
                self.start(i, p);
            }
        }
    }

    /// The next stereo frame of every sounding voice, summed.
    #[inline]
    pub fn tick(&mut self) -> (f32, f32) {
        let (mut l, mut r) = (0.0, 0.0);
        for i in 0..V {
            let (a, b) = self.voices[i].tick(&self.inst);
            l += a;
            r += b;
            self.advance(i);
        }
        self.frame += 1;
        (l, r)
    }

    /// The next frame of every sounding voice, each added to its zone's
    /// bus in `out` (cleared first); buses past `out` are dropped.
    #[inline]
    pub fn tick_buses(&mut self, out: &mut [[f32; 2]]) {
        for b in out.iter_mut() {
            *b = [0.0; 2];
        }
        for i in 0..V {
            let (a, b) = self.voices[i].tick(&self.inst);
            if let Some(o) = out.get_mut(usize::from(self.voices[i].bus)) {
                o[0] += a;
                o[1] += b;
            }
            self.advance(i);
        }
        self.frame += 1;
    }

    /// Sounding voices now.
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.active()).count()
    }

    /// How loud articulation `art` is sounding now (meters).
    pub fn level(&self, art: usize) -> f32 {
        self.voices.iter().filter(|v| usize::from(v.articulation) == art).map(SampleVoice::level).sum()
    }

    /// The take a hit of [`Layering::Centres`] articulation `art` played
    /// last.
    pub fn last_take(&self, art: usize) -> Option<usize> {
        let rr = self.inst.articulations[art].slots.start as usize;
        self.round_robin[rr].last()
    }

    /// The take slot `s` played last.
    pub fn last_take_of_slot(&self, s: usize) -> Option<usize> {
        self.round_robin[s].last()
    }
}
