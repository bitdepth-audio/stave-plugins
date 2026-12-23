//! The meridian ENGINE. The engine is its COMPONENTS; `process` below
//! is the whole dance:
//! * `image.rs` — `Settings` → the fourteen coefficients of the image.
//! * `side_filter.rs` — `SideFilter`: MONO BELOW's high-pass on the side.
//! * `meters.rs` — `MeridianTaps`, `Meters`: speaker levels, correlation
//!   and the vectorscope's capture.
//!
//! Per sample: polarity and swap; M/S, the side high-passed (crossfaded
//! in) and scaled by the width; the pan matrix; the far channel delayed
//! (TIME PAN, fractional); output gain; the mono check. The continuous
//! params ramp sample-accurately, the coefficients are re-aimed every
//! few frames and glide there, so a law or a swap crossfades too. At the
//! defaults the input is passed through bit-exact.

use stave::prelude::*;

use crate::params::{MeridianParams, MONO_BELOW_MIN_HZ};

pub mod image;
mod meters;
mod side_filter;

use self::image::{Coeffs, Settings, BASS, DELAY_L, DELAY_R, IDENTITY, MATRIX, MONO, N, OUT, PRE, SIDE};
pub use self::meters::{MeridianTaps, SCOPE_RATE};
use self::meters::Meters;
use self::side_filter::SideFilter;

/// The coefficients are re-aimed every this many frames.
const CONTROL_FRAMES: usize = 16;
/// How fast the coefficients glide to their aim (time constant, s).
const GLIDE_S: f64 = 0.008;
/// A coefficient this close to its aim lands on it.
const LAND: f64 = 1e-7;
/// The delay lines: 2 ms at 768 kHz fits.
const DELAY_LEN: usize = 2048;
const DELAY_MASK: usize = DELAY_LEN - 1;

#[derive(Smoothers)]
#[smoothers(params = MeridianParams)]
struct Controls {
    pan: Smoother,
    width: Smoother,
    time_pan: Smoother,
    mono_below: Smoother,
    output: Smoother,
}

pub struct Meridian {
    params: Arc<MeridianParams>,
    controls: Controls,
    sample_rate: f64,
    /// The coefficients now, and where they are gliding.
    now: Coeffs,
    aim: Coeffs,
    glide: f64,
    /// `now` is the identity: the input passes through untouched.
    clear: bool,
    side: SideFilter,
    delay: [[f32; DELAY_LEN]; 2],
    write: usize,
    meters: Meters,
}

impl Meridian {
    /// The settings the params ask for, with the continuous ones at the
    /// smoothers' current values.
    fn settings(p: &MeridianParams, pan: f32, width: f32, time_pan: f32, mono_below: f32, out_db: f32) -> Settings {
        Settings {
            pan: f64::from(pan),
            width: f64::from(width),
            law: p.law.value().0,
            balance: p.mode.value().0 == 1,
            time_pan: f64::from(time_pan),
            mono_bass: f64::from(mono_below) >= MONO_BELOW_MIN_HZ,
            swap: p.swap.value(),
            flip_l: p.flip_l.value(),
            flip_r: p.flip_r.value(),
            // Unity is exact: no dB round trip at 0.
            out: if out_db == 0.0 { 1.0 } else { f64::from(db_to_amp(out_db)) },
            mono_check: p.mono_check.value(),
        }
    }

    /// Land on the params' values at once (prepare, reset): the
    /// smoothers start there too.
    fn snap(&mut self) {
        let p = &*self.params;
        let s = Self::settings(p, p.pan.value(), p.width.value(), p.time_pan.value(), p.mono_below.value(), p.output.value());
        self.aim = image::target(&s, self.sample_rate);
        self.now = self.aim;
        self.clear = self.now == IDENTITY;
        self.side.tune(f64::from(p.mono_below.value()).max(MONO_BELOW_MIN_HZ));
    }
}

/// Read `buf` `d` samples (fractional) behind `write`.
#[inline]
fn read(buf: &[f32; DELAY_LEN], write: usize, d: f64) -> f32 {
    let whole = d.floor();
    let frac = (d - whole) as f32;
    let i = (write + DELAY_LEN - whole as usize) & DELAY_MASK;
    let j = (i + DELAY_LEN - 1) & DELAY_MASK;
    buf[i] + (buf[j] - buf[i]) * frac
}

impl Plugin for Meridian {
    const INFO: Info = Info {
        id: "audio.bitdepth.meridian.vst3",
        name: "Meridian",
        vendor: "Bitdepth Audio",
        url: "",
        description: "Pan and stereo image: drag the sound between two speakers and pull its ends to set its width.",
        features: &[Feature::AudioEffect, Feature::Stereo],
        ..Info::EFFECT
    };
    type Params = MeridianParams;

    fn controls(params: &Self::Params) -> stave::Controls {
        stave::Controls::from_params(params)
    }

    fn new(params: &Arc<MeridianParams>, telemetry: &Telemetry) -> Self {
        Self {
            controls: Controls::new(params),
            params: params.clone(),
            sample_rate: 48_000.0,
            now: IDENTITY,
            aim: IDENTITY,
            glide: 0.003,
            clear: true,
            side: SideFilter::new(),
            delay: [[0.0; DELAY_LEN]; 2],
            write: 0,
            meters: Meters::new(telemetry),
        }
    }

    fn prepare(&mut self, env: &Environment) {
        self.sample_rate = f64::from(env.sample_rate);
        self.controls.prepare(env);
        self.glide = 1.0 - (-1.0 / (GLIDE_S * self.sample_rate)).exp();
        self.side.prepare(self.sample_rate);
        self.meters.prepare(env.sample_rate);
        self.reset();
    }

    fn reset(&mut self) {
        self.side.reset();
        self.delay = [[0.0; DELAY_LEN]; 2];
        self.write = 0;
        self.meters.reset();
        self.snap();
    }

    fn process(&mut self, block: &mut Block<'_>) {
        let p = &*self.params;
        let ControlsRamps {
            pan: mut pan_ramp,
            width: mut width_ramp,
            time_pan: mut time_ramp,
            mono_below: mut bass_ramp,
            output: mut out_ramp,
        } = self.controls.ramp(block, p);
        let sample_rate = self.sample_rate;
        let glide = self.glide;
        let (now, aim, clear) = (&mut self.now, &mut self.aim, &mut self.clear);
        let (side, delay, write, meters) = (&mut self.side, &mut self.delay, &mut self.write, &mut self.meters);
        let mut frame = 0usize;

        let lanes = block.lanes::<2>();
        let active = lanes.active();
        lanes.run(|fr| {
            let (pan, width, time_pan, bass, out_db) =
                (pan_ramp.next(), width_ramp.next(), time_ramp.next(), bass_ramp.next(), out_ramp.next());
            if frame.is_multiple_of(CONTROL_FRAMES) {
                *aim = image::target(&Self::settings(p, pan, width, time_pan, bass, out_db), sample_rate);
                side.tune(f64::from(bass).max(MONO_BELOW_MIN_HZ));
            }
            frame += 1;

            // Glide; a coefficient close enough lands exactly.
            let mut moved = false;
            for j in 0..N {
                if now[j] != aim[j] {
                    let next = now[j] + (aim[j] - now[j]) * glide;
                    now[j] = if (aim[j] - next).abs() < LAND { aim[j] } else { next };
                    moved = true;
                }
            }
            if moved {
                *clear = *now == IDENTITY;
            }
            let c = &*now;

            let (l, r) = if active >= 2 { (fr.input(0), fr.input(1)) } else { (fr.input(0), fr.input(0)) };
            let (lf, rf) = (f64::from(l), f64::from(r));
            let a = lf * c[PRE] + rf * c[PRE + 1];
            let b = lf * c[PRE + 2] + rf * c[PRE + 3];
            // The side's change, so the mid is never rebuilt: at the
            // identity the change is exactly 0.
            let s = (a - b) * 0.5;
            let hp = side.tick(s);
            let sg = c[SIDE];
            let change = s * (sg - 1.0) + sg * c[BASS] * (hp - s);
            let (a, b) = (a + change, b - change);
            let w = *write;
            delay[0][w] = (a * c[MATRIX] + b * c[MATRIX + 1]) as f32;
            delay[1][w] = (a * c[MATRIX + 2] + b * c[MATRIX + 3]) as f32;
            let g = c[OUT] as f32;
            let mut ol = read(&delay[0], w, c[DELAY_L]) * g;
            let mut or = read(&delay[1], w, c[DELAY_R]) * g;
            *write = (w + 1) & DELAY_MASK;
            let mono = c[MONO] as f32;
            let mid = (ol + or) * 0.5;
            ol += (mid - ol) * mono;
            or += (mid - or) * mono;
            if *clear {
                (ol, or) = (l, r);
            }

            meters.write(ol, or);
            if active >= 2 {
                fr.write(0, ol);
                fr.write(1, or);
            } else if active == 1 {
                fr.write(0, 0.5 * (ol + or));
            }
        });

        self.meters.publish();
    }

    /// The far channel's delay and the side's high-pass ring out quickly.
    fn tail(&self) -> Tail {
        Tail::Samples((0.05 * self.sample_rate) as u32)
    }

    fn face(params: &MeridianParams) -> Option<Face> {
        Some(crate::editor::face(params))
    }

    fn presets(params: &MeridianParams) -> Vec<Preset> {
        crate::presets::presets(params)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_integer_delay_reads_exactly() {
        let mut buf = [0.0f32; DELAY_LEN];
        buf[100] = 1.0;
        assert_eq!(read(&buf, 110, 10.0), 1.0);
        assert_eq!(read(&buf, 110, 9.0), 0.0);
        assert_eq!(read(&buf, 110, 9.5), 0.5);
    }
}
