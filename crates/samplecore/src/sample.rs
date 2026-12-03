//! Decoded audio, organised the way hits address it.

/// One recorded stroke: mono frames at the recording's rate.
#[derive(Clone, Debug, PartialEq)]
pub struct Take {
    pub rate: f32,
    pub frames: Box<[f32]>,
}

impl Take {
    pub fn new(rate: f32, frames: Vec<f32>) -> Self {
        Self { rate, frames: frames.into_boxed_slice() }
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// The take at fractional frame `pos`, Catmull-Rom (cubic Hermite)
    /// interpolated; silence outside the recording.
    #[inline]
    pub fn at(&self, pos: f64) -> f32 {
        let i = pos.floor();
        let t = (pos - i) as f32;
        let i = i as isize;
        let x = |k: isize| -> f32 {
            let j = i + k;
            if j < 0 || j as usize >= self.frames.len() {
                0.0
            } else {
                self.frames[j as usize]
            }
        };
        let (xm, x0, x1, x2) = (x(-1), x(0), x(1), x(2));
        let c1 = 0.5 * (x1 - xm);
        let c2 = xm - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
        let c3 = 0.5 * (x2 - xm) + 1.5 * (x0 - x1);
        ((c3 * t + c2) * t + c1) * t + x0
    }
}

/// The takes recorded at one dynamic.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub takes: Box<[Take]>,
}

/// One articulation's layers, softest first.
#[derive(Clone, Debug, PartialEq)]
pub struct Articulation {
    pub name: &'static str,
    pub layers: Box<[Layer]>,
}

impl Articulation {
    /// Its longest take, seconds.
    pub fn longest_s(&self) -> f32 {
        self.layers
            .iter()
            .flat_map(|l| l.takes.iter())
            .map(|t| t.len() as f32 / t.rate)
            .fold(0.0, f32::max)
    }
}

/// Every articulation an instrument can play, indexed by `Hit::articulation`.
#[derive(Clone, Debug, PartialEq)]
pub struct SampleSet {
    pub articulations: Box<[Articulation]>,
}

impl SampleSet {
    /// The longest take in the set, seconds (what a tail must cover).
    pub fn longest_s(&self) -> f32 {
        self.articulations.iter().map(Articulation::longest_s).fold(0.0, f32::max)
    }
}
