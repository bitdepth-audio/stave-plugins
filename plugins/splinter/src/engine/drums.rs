//! The voice pool: hits in, a stereo sum out. Owns what is shared across
//! hits: the round-robin memory per articulation, the choke groups, and
//! the steal policy.

use std::sync::Arc;

use super::{Hit, RoundRobin, SampleSet, SampleVoice, Variation, Voicing};

/// `V` voices over one shared [`SampleSet`].
pub struct Drums<const V: usize> {
    set: Arc<SampleSet>,
    voices: [SampleVoice; V],
    /// A hit waiting for its stolen voice's 2 ms fade to land.
    pending: [Option<Hit>; V],
    round_robin: Box<[RoundRobin]>,
    /// Choke group per articulation (0 = none): a hit in a group fades
    /// every other sounding hit of that group over 40 ms.
    groups: Box<[u8]>,
    voicing: Box<[Voicing]>,
    depth: f32,
    clock: u64,
}

impl<const V: usize> Drums<V> {
    /// A pool over `set`, with a choke group per articulation. Allocates.
    pub fn new(set: Arc<SampleSet>, groups: &[u8]) -> Self {
        let n = set.articulations.len();
        assert_eq!(groups.len(), n, "one choke group per articulation");
        Self {
            voices: core::array::from_fn(|_| SampleVoice::new()),
            pending: [None; V],
            round_robin: vec![RoundRobin::new(); n].into_boxed_slice(),
            groups: groups.to_vec().into_boxed_slice(),
            voicing: vec![Voicing::default(); n].into_boxed_slice(),
            depth: 1.0,
            clock: 0,
            set,
        }
    }

    pub fn set(&self) -> &SampleSet {
        &self.set
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        for v in &mut self.voices {
            v.prepare(sample_rate);
        }
        self.reset();
    }

    /// Silence, and forget the round-robin history: a reset instance
    /// plays exactly as a fresh one.
    pub fn reset(&mut self) {
        for v in &mut self.voices {
            v.reset();
        }
        self.pending = [None; V];
        for rr in self.round_robin.iter_mut() {
            rr.reset();
        }
        self.clock = 0;
    }

    /// How articulation `art` is voiced from now on; sounding hits of it
    /// glide to the new level and pan.
    pub fn set_voicing(&mut self, art: usize, voicing: Voicing) {
        if self.voicing[art] == voicing {
            return;
        }
        self.voicing[art] = voicing;
        for v in self.voices.iter_mut().filter(|v| v.active() && usize::from(v.articulation) == art) {
            v.set_voicing(voicing);
        }
    }

    /// Micro-variation depth, 0..=1.
    pub fn set_variation(&mut self, depth: f32) {
        self.depth = depth.clamp(0.0, 1.0);
    }

    /// Play `hit` now.
    pub fn trigger(&mut self, hit: Hit) {
        let art = usize::from(hit.articulation);
        if art >= self.set.articulations.len() || hit.velocity <= 0.0 {
            return;
        }
        let group = self.groups[art];
        if group != 0 {
            for v in self.voices.iter_mut() {
                if v.active() && self.groups[usize::from(v.articulation)] == group {
                    v.fade_out(false);
                }
            }
        }
        let slot = match self.voices.iter().position(|v| !v.active()) {
            Some(i) => i,
            None => {
                // The quietest sounding hit (oldest among equals) fades
                // over 2 ms and the new hit takes its slot.
                // A slot already waiting on a steal is skipped while
                // another can be taken, so a pending hit is never lost.
                let free = |i: &usize| self.pending[*i].is_none();
                let candidates = if (0..V).any(|i| free(&i)) { 0..V } else { 0..0 };
                let i = candidates
                    .filter(free)
                    .min_by(|&a, &b| {
                        let (va, vb) = (&self.voices[a], &self.voices[b]);
                        va.level().total_cmp(&vb.level()).then(va.age.cmp(&vb.age))
                    })
                    .unwrap_or(0);
                self.voices[i].fade_out(true);
                self.pending[i] = Some(hit);
                return;
            }
        };
        self.start(slot, hit);
    }

    /// Choke every sounding hit of articulation `art` (40 ms).
    pub fn choke(&mut self, art: usize) {
        for v in self.voices.iter_mut().filter(|v| v.active() && usize::from(v.articulation) == art) {
            v.fade_out(false);
        }
    }

    fn start(&mut self, slot: usize, hit: Hit) {
        let art = usize::from(hit.articulation);
        let a = &self.set.articulations[art];
        let takes = a.layers.iter().map(|l| l.takes.len()).max().unwrap_or(1);
        let take = self.round_robin[art].next(takes, hit.seed);
        self.clock += 1;
        let var = Variation::of(hit.seed, self.depth);
        self.voices[slot].start(&self.set, &hit, take, self.voicing[art], var, self.clock);
    }

    /// The next stereo frame of every sounding hit.
    #[inline]
    pub fn tick(&mut self) -> (f32, f32) {
        let (mut l, mut r) = (0.0, 0.0);
        for i in 0..V {
            let (a, b) = self.voices[i].tick(&self.set);
            l += a;
            r += b;
            if !self.voices[i].active() {
                if let Some(hit) = self.pending[i].take() {
                    self.start(i, hit);
                }
            }
        }
        (l, r)
    }

    /// Sounding hits now.
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.active()).count()
    }

    /// How loud articulation `art` is sounding now (meters).
    pub fn level(&self, art: usize) -> f32 {
        self.voices
            .iter()
            .filter(|v| usize::from(v.articulation) == art)
            .map(SampleVoice::level)
            .sum()
    }

    /// The take a hit of `art` played last.
    pub fn last_take(&self, art: usize) -> Option<usize> {
        self.round_robin[art].last()
    }
}
