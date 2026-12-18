//! A short fixed delay line (a mic a few feet further away). The buffer
//! is sized in `prepare`; ticking never allocates.

#[derive(Clone, Debug, Default)]
pub struct Delay {
    buf: Vec<f32>,
    pos: usize,
    len: usize,
}

impl Delay {
    /// Room for `max_s` seconds at `sample_rate`; the delay is set to
    /// `seconds` (≤ `max_s`).
    pub fn prepare(&mut self, seconds: f32, max_s: f32, sample_rate: f32) {
        let cap = ((max_s * sample_rate).ceil() as usize).max(1) + 1;
        self.buf = vec![0.0; cap];
        self.len = ((seconds * sample_rate).round() as usize).clamp(1, cap - 1);
        self.pos = 0;
    }

    /// Zero-allocation delay tap update within the capacity allocated in `prepare`.
    pub fn set_time(&mut self, seconds: f32, sample_rate: f32) {
        if self.buf.len() > 1 {
            let cap = self.buf.len();
            self.len = ((seconds * sample_rate).round() as usize).clamp(1, cap - 1);
        }
    }

    pub fn reset(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        if self.buf.is_empty() {
            return x;
        }
        let cap = self.buf.len();
        let read = (self.pos + cap - self.len) % cap;
        let y = self.buf[read];
        self.buf[self.pos] = x;
        self.pos = (self.pos + 1) % cap;
        y
    }
}
