//! `Arrangement` — the pixel sort itself, on one window's grains: the
//! mask picks runs of consecutive grains whose MASK key lies in
//! [low, high]; each run (cut at STREAK grains) is re-laid by its SORT
//! key; everything outside stays put. The result is a permutation per
//! channel (`perm[slot] = source grain`) and, with glue, a resampling
//! rate per slot. Sorting is in place on preallocated arrays.

use stave::dsp::Xorshift32;

use super::keys::GrainKeys;

/// Glue never bends a grain further than this (3 semitones).
const GLUE_MAX: f32 = 1.189_207_1;

/// The sort's settings, read from the params when a window starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    /// Key indices (LOUD, BRIGHT, PITCH, NOISE).
    pub sort: usize,
    pub mask: usize,
    pub low: f32,
    pub high: f32,
    /// UP, DOWN, PEAK, RANDOM.
    pub direction: usize,
    /// Longest span, as a fraction of the window's grains.
    pub streak: f32,
    /// Right channel's mask shift, as a fraction of half a streak.
    pub angle: f32,
    pub glue: bool,
    pub seed: u32,
}

/// One window, arranged.
pub struct Arrangement {
    /// The window's grain keys in source order.
    pub keys: Vec<GrainKeys>,
    pub grains: usize,
    pub perm: [Vec<u32>; 2],
    pub rate: [Vec<f32>; 2],
    /// Left channel: which slots lie in a span; how many; the spans.
    pub inside: Vec<bool>,
    pub masked: usize,
    pub spans: usize,
    scratch: Vec<(f32, u32)>,
}

impl Arrangement {
    pub fn new() -> Self {
        Self {
            keys: Vec::new(),
            grains: 0,
            perm: [Vec::new(), Vec::new()],
            rate: [Vec::new(), Vec::new()],
            inside: Vec::new(),
            masked: 0,
            spans: 0,
            scratch: Vec::new(),
        }
    }

    /// Room for `max_grains` grains.
    pub fn prepare(&mut self, max_grains: usize) {
        self.keys = vec![GrainKeys::default(); max_grains];
        self.perm = [vec![0; max_grains], vec![0; max_grains]];
        self.rate = [vec![1.0; max_grains], vec![1.0; max_grains]];
        self.scratch = vec![(0.0, 0); max_grains];
        self.inside = vec![false; max_grains];
        self.grains = 0;
    }

    /// Re-lay the first `grains` keys (filled by the caller) under
    /// `rules`. `serial` varies RANDOM per window and per pass.
    pub fn arrange(&mut self, grains: usize, rules: &Rules, serial: u64) {
        let n = grains.min(self.keys.len());
        self.grains = n;
        let (lo, hi) = (rules.low.min(rules.high), rules.low.max(rules.high));
        let max_span = ((rules.streak * n as f32).round() as usize).max(1);
        let shift = (rules.angle * 0.5 * max_span as f32).round() as usize;
        self.masked = 0;
        self.spans = 0;
        for ch in 0..2 {
            let off = if ch == 0 { 0 } else { shift };
            let inside = |keys: &[GrainKeys], k: usize| {
                k >= off && {
                    let v = keys[k - off].key(rules.mask);
                    v >= lo && v <= hi
                }
            };
            let mut k = 0;
            while k < n {
                if !inside(&self.keys, k) {
                    if ch == 0 {
                        self.inside[k] = false;
                    }
                    self.perm[ch][k] = k as u32;
                    self.rate[ch][k] = 1.0;
                    k += 1;
                    continue;
                }
                let a = k;
                while k < n && k - a < max_span && inside(&self.keys, k) {
                    k += 1;
                }
                self.lay(ch, a, k, rules, serial);
                if ch == 0 {
                    self.inside[a..k].fill(true);
                    self.masked += k - a;
                    self.spans += 1;
                }
            }
        }
    }

    /// Sort span [a, b) of channel `ch`'s slots.
    fn lay(&mut self, ch: usize, a: usize, b: usize, rules: &Rules, serial: u64) {
        let len = b - a;
        let s = &mut self.scratch[..len];
        for (j, slot) in s.iter_mut().enumerate() {
            let g = a + j;
            *slot = (self.keys[g].key(rules.sort), g as u32);
        }
        // A total order (ties by position), so every run lays the same.
        s.sort_unstable_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
        let perm = &mut self.perm[ch][a..b];
        match rules.direction {
            1 => {
                for (j, p) in perm.iter_mut().enumerate() {
                    *p = s[len - 1 - j].1;
                }
            }
            2 => {
                // PEAK: the even ranks rise from the left, the odd ranks
                // fall to the right — the largest lands in the middle.
                let up = len.div_ceil(2);
                for j in 0..len {
                    let rank = if j < up { 2 * j } else { 2 * (len - 1 - j) + 1 };
                    perm[j] = s[rank].1;
                }
            }
            3 => {
                let mut rng = Xorshift32::new(mix(rules.seed, serial, ch, a));
                for j in 0..len {
                    perm[j] = s[j].1;
                }
                for j in (1..len).rev() {
                    let i = (rng.next_u32() as usize) % (j + 1);
                    perm.swap(i, j);
                }
            }
            _ => {
                for (j, p) in perm.iter_mut().enumerate() {
                    *p = s[j].1;
                }
            }
        }
        let rate = &mut self.rate[ch][a..b];
        rate.fill(1.0);
        if rules.glue && len >= 2 {
            glue(&self.keys, perm, rate);
        }
    }
}

/// Bend each pitched grain so the span's pitch runs as a straight line
/// (in octaves) between its first and last pitched grains.
fn glue(keys: &[GrainKeys], perm: &[u32], rate: &mut [f32]) {
    let pitched = |j: usize| keys[perm[j] as usize].pitched();
    let Some(j0) = (0..perm.len()).find(|&j| pitched(j)) else { return };
    let Some(j1) = (0..perm.len()).rev().find(|&j| pitched(j)) else { return };
    if j1 <= j0 {
        return;
    }
    let (l0, l1) = (keys[perm[j0] as usize].f0.log2(), keys[perm[j1] as usize].f0.log2());
    for j in j0..=j1 {
        if pitched(j) {
            let t = (j - j0) as f32 / (j1 - j0) as f32;
            let target = l0 + (l1 - l0) * t;
            rate[j] = (target - keys[perm[j] as usize].f0.log2()).exp2().clamp(1.0 / GLUE_MAX, GLUE_MAX);
        }
    }
}

/// A well-stirred nonzero seed for one span's shuffle.
fn mix(seed: u32, serial: u64, ch: usize, at: usize) -> u32 {
    let mut h = u64::from(seed).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ serial.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= ((ch as u64) << 32 | at as u64).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^= h >> 31;
    h = h.wrapping_mul(0xD6E8_FEB8_6659_FD93);
    h ^= h >> 32;
    (h as u32) | 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_keys(vals: &[f32]) -> Arrangement {
        let mut a = Arrangement::new();
        a.prepare(vals.len());
        for (k, v) in a.keys.iter_mut().zip(vals) {
            k.keys = [*v; 4];
        }
        a
    }

    fn rules(direction: usize) -> Rules {
        Rules { sort: 0, mask: 0, low: 0.2, high: 0.8, direction, streak: 1.0, angle: 0.0, glue: false, seed: 7 }
    }

    #[test]
    fn spans_sort_and_the_rest_stays_put() {
        // 0.9 and 0.1 are outside [0.2, 0.8]: they split the spans.
        let vals = [0.9, 0.5, 0.3, 0.7, 0.1, 0.6, 0.4, 0.95];
        let mut a = with_keys(&vals);
        a.arrange(vals.len(), &rules(0), 0);
        assert_eq!(&a.perm[0][..8], &[0, 2, 1, 3, 4, 6, 5, 7]);
        assert_eq!((a.spans, a.masked), (2, 5));
        a.arrange(vals.len(), &rules(1), 0);
        assert_eq!(&a.perm[0][..8], &[0, 3, 1, 2, 4, 5, 6, 7]);
    }

    #[test]
    fn peak_rises_then_falls_and_random_is_a_permutation() {
        let vals = [0.3, 0.5, 0.7, 0.4, 0.6, 0.35];
        let mut a = with_keys(&vals);
        a.arrange(6, &rules(2), 0);
        let laid: Vec<f32> = a.perm[0][..6].iter().map(|&p| vals[p as usize]).collect();
        let top = laid.iter().enumerate().max_by(|x, y| x.1.total_cmp(y.1)).unwrap().0;
        assert!(laid[..=top].windows(2).all(|w| w[0] <= w[1]), "{laid:?}");
        assert!(laid[top..].windows(2).all(|w| w[0] >= w[1]), "{laid:?}");
        a.arrange(6, &rules(3), 1);
        let mut p: Vec<u32> = a.perm[0][..6].to_vec();
        p.sort();
        assert_eq!(p, [0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn streak_cuts_spans_and_angle_shifts_the_right_mask() {
        let vals = [0.5; 8];
        let mut a = with_keys(&vals);
        a.arrange(8, &Rules { streak: 0.25, ..rules(0) }, 0);
        assert_eq!(a.spans, 4);
        a.arrange(8, &Rules { angle: 1.0, streak: 0.5, ..rules(1) }, 0);
        // Spans of 4; the right mask starts 2 grains late.
        assert_eq!(&a.perm[0][..8], &[3, 2, 1, 0, 7, 6, 5, 4]);
        assert_eq!(&a.perm[1][..8], &[0, 1, 5, 4, 3, 2, 7, 6]);
    }
}
