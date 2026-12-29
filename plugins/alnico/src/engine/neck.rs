//! The neck: six (or four, or five) strings, the fretting hand, the
//! controllers and the pickup circuit — everything the audio loop
//! touches. MIDI arrives here as events; a sample of DI voltage leaves.

use super::fretboard::{
    tuning_offsets, Build, Hand, Placement, StringState, KEYSWITCH_TOP, KEY_HAMMER, KEY_PALM_MUTE, KEY_SLIDE,
    MAX_STRINGS,
};
use super::pickup::{flux, Circuit, CircuitFilter};
use super::stiffness::Stiffness;
use super::string::{Damping, Pluck, Setting};
use super::voice::{Pending, Voice};
use super::{build_of, AlnicoTaps};

use stave::prelude::*;
use stave::{EventKind, NoteKind};

use crate::params::{AlnicoParams, Attack, Coil, Legato};

/// Samples between refits of a sliding string's filters to where the
/// finger is.
const SLIDE_REFIT: u64 = 32;
/// The finger vibrato's rate (Hz) and full-wheel depth (semitones).
const VIBRATO_HZ: f32 = 5.5;
const VIBRATO_ST: f32 = 0.6;
/// Notes struck within this of each other are one chord (strummed).
const CHORD_WINDOW_S: f64 = 0.03;
/// Volts to full scale: a mezzo-forte bridge-humbucker pick on the low
/// string peaks near −18 dBFS, a hard six-string strum near 0.
const OUT_GAIN: f32 = 3.5;
/// A string below this (displacement, pluck units) and not held is
/// silent.
const SILENT: f32 = 2e-6;
/// A full palm mute leaves the fundamental this T60 (s).
const MUTED_T60: f64 = 3.5;
/// Samples between circuit redesigns while tone or cable glide.
const GLIDE_EVERY: u64 = 8;

/// The pickup's points as fractions of the vibrating length, for a
/// string on `fret` with `slide_st` semitones of a slide still to go.
/// A slide moves the finger, so the length (and where the coils sit
/// along it) moves with the pitch; a bend or vibrato is tension and
/// leaves both where they are. A point that stepped would step the
/// coil's flux, and the coil hears that as a click.
#[inline]
fn pickup_points(pickup_mm: [f64; 2], scale_mm: f64, fret: i16, slide_st: f32) -> [f32; 2] {
    let len = scale_mm * (-(f64::from(fret) + f64::from(slide_st)) / 12.0).exp2();
    [(pickup_mm[0] / len) as f32, (pickup_mm[1] / len) as f32]
}

/// Everything the knobs decide, read once a block.
#[derive(Copy, Clone, Debug, PartialEq)]
struct Voicing {
    instrument: usize,
    tuning: usize,
    position: usize,
    humbucker: bool,
}

/// The instrument itself: the strings, the hand and the pickup — all
/// the state the audio loop touches (the plugin holds it beside its
/// output trim).
pub(super) struct Neck {
    params: Arc<AlnicoParams>,
    pub(super) fs: f64,
    pub(super) voices: [Voice; MAX_STRINGS],
    hand: Hand,
    expression: Expression,
    circuit: CircuitFilter,
    voicing: Option<Voicing>,
    /// The tone and cable the circuit is designed at (gliding).
    tone_now: f32,
    cable_now: f32,
    /// Open-string keys as tuned.
    open: [i16; MAX_STRINGS],
    /// Pickup sensing points (fractions of the open length from the
    /// bridge; a fretted string's are rescaled per string), and coils.
    pickup_mm: [f64; 2],
    coils: usize,
    /// Semitones each string is tuned down from standard.
    drop: [i16; MAX_STRINGS],
    /// The stiffness coefficients, fitted in `prepare`.
    stiffness: Arc<Stiffness>,
    /// Samples since start (the hand's clock).
    now: u64,
    last_on: u64,
    chord_rank: u32,
    /// Keyswitches held.
    ks_mute: bool,
    ks_hammer: bool,
    ks_slide: bool,
    /// The palm mute last applied.
    mute: f32,
    /// Bend (semitones) glided, and the vibrato's phase.
    bend_st: f32,
    vibrato_phase: f32,
    /// Round-robin randomness.
    seed: u32,
    taps: AlnicoTaps,
}

impl Neck {
    pub(super) fn build(&self) -> &'static Build {
        build_of(self.params.instrument.value())
    }

    fn rand(&mut self) -> f32 {
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Re-read the knobs that rebuild the instrument; returns true when
    /// the fretboard changed (strings retuned or swapped).
    pub(super) fn revoice(&mut self) -> bool {
        let p = &*self.params;
        let v = Voicing {
            instrument: p.instrument.value().to_index() as usize,
            tuning: p.tuning.value().to_index() as usize,
            position: p.position.value().to_index() as usize,
            humbucker: p.coil.value() == Coil(1),
        };
        if self.voicing == Some(v) {
            return false;
        }
        let old = self.voicing.replace(v);
        let build = build_of(p.instrument.value());
        self.design_circuit();
        let centre = build.pickups_mm[v.position];
        if v.humbucker {
            let half = 0.5 * build.coil_spacing_mm;
            self.pickup_mm = [centre - half, centre + half];
            self.coils = 2;
        } else {
            self.pickup_mm = [centre, centre];
            self.coils = 1;
        }
        let neck_changed = old.is_none_or(|o| o.instrument != v.instrument || o.tuning != v.tuning);
        if neck_changed {
            let (all, drop) = tuning_offsets(v.tuning);
            for (s, spec) in build.strings.iter().enumerate() {
                self.drop[s] = all + if s == 0 { drop } else { 0 };
                self.open[s] = spec.open_key - self.drop[s];
            }
            for voice in &mut self.voices {
                voice.reset();
            }
            self.hand.reset();
        }
        neck_changed
    }

    /// The circuit for the coil at the gliding tone and cable.
    fn design_circuit(&mut self) {
        let p = &*self.params;
        let build = build_of(p.instrument.value());
        let coil = if p.coil.value() == Coil(1) { &build.humbucker } else { &build.single };
        self.circuit.design(&Circuit::new(coil, f64::from(self.cable_now), f64::from(self.tone_now)), self.fs);
    }

    /// Tone and cable glide (~10 ms) so turning them never clicks: the
    /// circuit is redesigned every [`GLIDE_EVERY`] samples while they move.
    fn glide_circuit(&mut self) {
        let (tone, cable) = (self.params.tone.value(), self.params.cable.value());
        if tone == self.tone_now && cable == self.cable_now {
            return;
        }
        let k = 1.0 - (-(GLIDE_EVERY as f64) / (0.01 * self.fs)).exp() as f32;
        let step = |now: f32, to: f32, eps: f32| if (to - now).abs() < eps { to } else { now + k * (to - now) };
        self.tone_now = step(self.tone_now, tone, 1e-3);
        self.cable_now = step(self.cable_now, cable, 1e-3);
        self.design_circuit();
    }

    /// String `s`'s stiffness coefficient stopped at `fret` (fractional
    /// mid-slide).
    fn dispersion_at(&self, s: usize, fret: f32) -> f32 {
        let build = self.params.instrument.value().to_index() as usize;
        self.stiffness.coefficient(build, s, self.drop[s], fret)
    }

    /// The ring times (T60 of fundamental and the 2 kHz region) for
    /// string `s` at `hz`, as the hand has it now.
    fn ring_times(&self, s: usize, hz: f64, fret: i16, released: bool) -> Damping {
        let p = &*self.params;
        let build = self.build();
        let spec = &build.strings[s];
        let age = f64::from(p.age.value());
        let open_hz = 440.0 * (f64::from(self.open[s] - 69) / 12.0).exp2();
        let mut t_lo = spec.t60_low * (open_hz / hz).sqrt() * (1.0 - 0.45 * age);
        let mut t_hi = spec.t60_high * (1.0 - 0.65 * age);
        let m = f64::from(self.mute);
        // A palm near the bridge damps the partials it sits under: the
        // mids go first, the fundamental lingers (measured on a real
        // palm-muted Strat: ~15 dB/s at the fundamental, ~95 above 400 Hz).
        let mut f_hi = 2_000.0;
        if m > 0.0 {
            f_hi = 2_000.0 + (700.0 - 2_000.0) * m;
            let lerp = |a: f64, b: f64| (a.ln() + (b.ln() - a.ln()) * m).exp();
                        t_lo = lerp(t_lo, MUTED_T60.min(t_lo));
            t_hi = lerp(t_hi, 0.6f64.min(t_hi));
        }
        if released {
            let rel = f64::from(p.release.value()) * 0.001 * if fret == 0 { 2.5 } else { 1.0 };
            t_lo = t_lo.min(rel);
            t_hi = t_hi.min(0.5 * rel);
        }
        Damping { t_lo, t_hi: t_hi.min(t_lo * 0.98), f_hi }
    }

    fn hz_of(&self, s: usize, fret: i16) -> f64 {
        440.0 * (f64::from(self.open[s] + fret - 69) / 12.0).exp2()
    }

    /// Put string `s` on `fret` (pitch, stiffness, damping).
    fn fret_string(&mut self, s: usize, fret: i16, detune_cents: f32) {
        let hz = self.hz_of(s, fret);
        let dispersion = self.dispersion_at(s, f32::from(fret));
        let damping = self.ring_times(s, hz, fret, false);
        let v = &mut self.voices[s];
        v.hz = hz;
        v.fret = fret;
        v.released = false;
        v.sliding = false;
        v.string.set(&Setting { hz, dispersion, damping, detune_cents });
    }

    /// Move the finger on string `s` to `fret` with no pick (a hammer,
    /// a pull-off, a slide): the note changes now, and the length the
    /// string vibrates over glides there from wherever the finger was,
    /// in `samples`. The pitch, the pickup points and the filters all
    /// follow the length, so nothing steps.
    fn finger_to(&mut self, s: usize, fret: i16, samples: f64) {
        let hz = self.hz_of(s, fret);
        let v = &mut self.voices[s];
        let sounding = v.hz * f64::from((v.slide_st / 12.0).exp2());
        v.hz = hz;
        v.fret = fret;
        v.released = false;
        v.sliding = true;
        v.string.retune(hz);
        v.slide_st = (12.0 * (sounding / hz).log2()) as f32;
        v.slide_step = v.slide_st / samples.max(1.0) as f32;
        self.follow_slide(s);
    }

    /// Refit sliding string `s`'s filters to where the finger is now.
    fn follow_slide(&mut self, s: usize) {
        let v = &self.voices[s];
        let (fret, slide_st, released) = (v.fret, v.slide_st, v.released);
        let hz = v.hz * f64::from((slide_st / 12.0).exp2());
        let dispersion = self.dispersion_at(s, f32::from(fret) + slide_st);
        let damping = self.ring_times(s, hz, fret, released);
        let v = &mut self.voices[s];
        v.string.follow(hz, dispersion, damping, SLIDE_REFIT as u32);
        v.sliding = slide_st != 0.0;
    }

    /// Strike string `s` (already fretted) at `velocity`.
    fn pick(&mut self, s: usize, velocity: f32) {
        let p = &*self.params;
        let (vary, finger, bite) = (p.vary.value(), p.attack.value() == Attack(1), p.bite.value());
        let pluck_mm = f64::from(p.pluck.value());
        let build = self.build();
        let mute = self.mute;
        let fret = self.voices[s].fret;
        let wound = build.strings[s].wound;
        let r: [f32; 6] = core::array::from_fn(|_| self.rand());
        let vib_len = build.scale_mm * (-f64::from(fret) / 12.0).exp2();
        let beta = ((pluck_mm / vib_len) as f32 * (1.0 + 0.4 * vary * r[0])).clamp(0.02, 0.5);
        let v = velocity.clamp(0.0, 1.0);
        let amplitude = (0.1 + 0.9 * v.powf(1.3)) * (0.45 * vary * r[1]).exp() * (1.0 - 0.15 * mute);
        let period = (self.fs / self.voices[s].hz) as f32;
        let contact_mm = if finger { 16.0 } else { 3.2 - 2.4 * bite };
        let spatial = contact_mm / vib_len as f32 * period * 0.5;
        let release_s = if finger { 0.0018 * (2.0 - 1.6 * v) } else { (0.0009 - 0.0008 * bite) * (2.6 - 2.5 * v) };
        let width = (spatial + release_s * self.fs as f32) * (1.2 * vary * r[2]).exp() * (1.0 + 0.8 * mute);
        let angle = if finger { 1.0 } else { 0.55 } + 0.3 * vary * r[3];
        let ringing = self.voices[s].active && self.voices[s].level > 1e-4;
        // Fast picking alternates down and up: an upstroke meets the
        // string from the other side, a little lighter and nearer the
        // bridge's edge of the pick.
        let up = !finger
            && !self.voices[s].up
            && self.voices[s].picked_at > 0
            && self.now.saturating_sub(self.voices[s].picked_at) < (0.3 * self.fs) as u64;
        let (beta, amplitude, width) = if up { (beta * 0.85, amplitude * 0.85, width * 0.7) } else { (beta, amplitude, width) };
        let angle = if up { -angle } else { angle };
        let keep = if ringing { if finger { 0.12 } else { 0.06 } } else { 1.0 };
        let scrape = if wound && !finger { 0.05 * v * (0.3 + bite) * (1.0 + 0.5 * vary * r[4]) } else { 0.0 };
        let glide = build.attack_glide_cents * v * v * (1.0 + 0.3 * vary * r[5]);
        let voice = &mut self.voices[s];
        voice.string.pluck(&Pluck { beta, amplitude, width, angle, keep, scrape });
        voice.attack_cents = glide;
        voice.active = true;
        voice.velocity = v;
        voice.picked_at = self.now.max(1);
        voice.up = up;
        self.settle(s);
    }

    /// A softer strike with no stop: a hammer-on, a pull-off, the
    /// string leaving a fret.
    fn tap(&mut self, s: usize, amplitude: f32, beta: f32) {
        let period = (self.fs / self.voices[s].hz) as f32;
        let voice = &mut self.voices[s];
        voice.string.pluck(&Pluck {
            beta,
            amplitude,
            width: 0.02 * period + 0.0008 * self.fs as f32,
            angle: 0.3,
            keep: 1.0,
            scrape: 0.0,
        });
        voice.active = true;
        self.settle(s);
    }

    /// After a pick or tap: the coils' flux as the string now lies (the
    /// pick pushed the string there slowly; only its release, and what
    /// follows, makes a voltage).
    fn settle(&mut self, s: usize) {
        let build = self.build();
        let v = &mut self.voices[s];
        let gammas = pickup_points(self.pickup_mm, build.scale_mm, v.fret, v.slide_st);
        let d = v.string.sense(&gammas, self.coils);
        for c in 0..self.coils {
            v.last_flux[c] = flux(d[c], build.reach);
        }
    }

    fn note_on(&mut self, key: i16, velocity: f32) {
        let p = &*self.params;
        let (vary, strum_ms) = (p.vary.value(), p.strum.value());
        let legato = if self.ks_slide {
            Legato(2)
        } else if self.ks_hammer {
            Legato(1)
        } else {
            p.legato.value()
        };
        let build = self.build();
        let n = build.strings.len();
        let frets = build.frets;
        // Legato: a key pressed while another is held a few frets away
        // on a string it fits on plays on that string without a new
        // pick (a hammer reaches four frets, a slide twelve; anything
        // farther, or a held chord note, is a new pick elsewhere).
        if legato != Legato(0) {
            let reach: i16 = if legato == Legato(2) { 12 } else { 4 };
            let mut best: Option<(u64, usize)> = None;
            for s in 0..n {
                let v = &self.voices[s];
                if let Some(held) = v.held() {
                    let fret = key - self.open[s];
                    if (0..=frets).contains(&fret)
                        && (1..=reach).contains(&(key - held).abs())
                        && v.pending.is_none()
                        && v.active
                        && best.is_none_or(|(t, _)| v.started > t)
                    {
                        best = Some((v.started, s));
                    }
                }
            }
            if let Some((_, s)) = best {
                self.legato_to(s, key, legato == Legato(2), velocity);
                return;
            }
        }
        let states: [StringState; MAX_STRINGS] = core::array::from_fn(|s| StringState {
            held: self.voices[s].held(),
            started: self.voices[s].started,
            level: self.voices[s].level,
        });
        let window = (CHORD_WINDOW_S * self.fs) as u64;
        let Some(Placement { string: s, fret }) =
            self.hand.place(key, &self.open[..n], frets, &states[..n], self.now, window)
        else {
            return;
        };
        // Strum: notes landing together spread out like a downstroke.
        if self.now.saturating_sub(self.last_on) < window && self.now >= window.min(self.last_on + window) {
            self.chord_rank += 1;
        } else {
            self.chord_rank = 0;
        }
        self.last_on = self.now;
        let jitter = 1.0 + 0.3 * vary * self.rand();
        let strum = (f64::from(strum_ms) * 0.001 * self.fs) as f32 * jitter;
        let countdown = (self.chord_rank as f32 * strum).max(0.0) as u32;
        let detune = (0.5 + 1.5 * (0.5 + 0.5 * self.rand())) * if self.rand() > 0.0 { 1.0 } else { -1.0 };
        let v = &mut self.voices[s];
        // The new note owns the string: whatever it held is let go.
        v.depth = 0;
        v.push(key);
        v.started = self.now;
        v.slide_st = 0.0;
        v.slide_step = 0.0;
        if countdown == 0 {
            self.fret_string(s, fret, detune);
            self.pick(s, velocity);
        } else {
            v.pending = Some(Pending { countdown, velocity });
            v.fret = fret;
            v.velocity = velocity;
            // Retuned when the pick lands (the old note rings until then).
            self.voices[s].string.hz = self.voices[s].hz;
            let _ = detune;
        }
    }

    /// Hammer (or slide) string `s` to `key`.
    fn legato_to(&mut self, s: usize, key: i16, slide: bool, velocity: f32) {
        let fret = key - self.open[s];
        let up = fret > self.voices[s].fret;
        // A slide takes `glide`; a hammer's finger lands on the fret in
        // a couple of milliseconds: the length changes fast, not in one
        // sample.
        let seconds = if slide { f64::from(self.params.glide.value()) * 0.001 } else { 0.002 };
        self.finger_to(s, fret, seconds * self.fs);
        let v = &mut self.voices[s];
        v.push(key);
        v.started = self.now;
        if !slide {
            let amp = if up { 0.08 + 0.18 * velocity } else { 0.1 + 0.2 * v.velocity };
            self.tap(s, amp, 0.06);
        }
    }

    fn note_off(&mut self, key: i16) {
        let n = self.build().strings.len();
        for s in 0..n {
            if !self.voices[s].stack[..self.voices[s].depth].contains(&key) {
                continue;
            }
            let was_top = self.voices[s].remove(key);
            if !was_top {
                continue;
            }
            if let Some(under) = self.voices[s].held() {
                // A pull-off back to the note still fretted beneath.
                let fret = under - self.open[s];
                let vel = self.voices[s].velocity;
                self.finger_to(s, fret, 0.002 * self.fs);
                self.tap(s, 0.1 + 0.2 * vel, 0.06);
            } else {
                self.release(s);
            }
        }
    }

    fn release(&mut self, s: usize) {
        let (hz, fret) = (self.voices[s].hz, self.voices[s].fret);
        let damping = self.ring_times(s, hz, fret, true);
        let v = &mut self.voices[s];
        v.released = true;
        v.string.set_damping(damping);
    }

    fn keyswitch(&mut self, key: i16, down: bool) {
        match key {
            KEY_PALM_MUTE => self.ks_mute = down,
            KEY_HAMMER => self.ks_hammer = down,
            KEY_SLIDE => self.ks_slide = down,
            _ => {}
        }
    }

    fn handle(&mut self, event: &stave::Event) {
        match event.kind {
            EventKind::Note(note) => {
                if note.key <= KEYSWITCH_TOP {
                    self.keyswitch(note.key, note.kind == NoteKind::On);
                    return;
                }
                match note.kind {
                    NoteKind::On => {
                        self.expression.note_on(note.key);
                        self.note_on(note.key, note.velocity as f32);
                    }
                    NoteKind::Off => {
                        if self.expression.note_off(note.key) {
                            self.note_off(note.key);
                        }
                    }
                    NoteKind::Choke => {
                        self.expression.note_off(note.key);
                        self.note_off(note.key);
                    }
                }
            }
            EventKind::Expression(x) => {
                let mut released = [0i16; 16];
                let mut count = 0;
                self.expression.apply(&x, |key| {
                    if count < released.len() {
                        released[count] = key;
                        count += 1;
                    }
                });
                for &key in &released[..count] {
                    self.note_off(key);
                }
            }
            // Per-note expression (and any kind to come): Alnico has no
            // voice for it.
            _ => {}
        }
    }

    /// Re-damp every sounding string (the mute moved).
    fn redamp(&mut self) {
        let n = self.build().strings.len();
        for s in 0..n {
            if !self.voices[s].active || self.voices[s].pending.is_some() {
                continue;
            }
            let (hz, fret, rel) = (self.voices[s].hz, self.voices[s].fret, self.voices[s].released);
            let damping = self.ring_times(s, hz, fret, rel);
            self.voices[s].string.set_damping(damping);
        }
    }

    /// Fire any strummed picks due this sample.
    fn due(&mut self, n: usize) {
        for s in 0..n {
            let Some(mut pending) = self.voices[s].pending else { continue };
            if pending.countdown > 0 {
                pending.countdown -= 1;
                self.voices[s].pending = Some(pending);
                continue;
            }
            self.voices[s].pending = None;
            let fret = self.voices[s].fret;
            let detune = 0.5 + 1.5 * (0.5 + 0.5 * self.rand());
            self.fret_string(s, fret, detune);
            self.pick(s, pending.velocity);
            if self.voices[s].depth == 0 {
                self.release(s);
            }
        }
    }

    /// One sample of every sounding string: the coils' summed voltage.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn tick(
        &mut self,
        n: usize,
        reach: f32,
        scale: f64,
        coils: usize,
        pickup_mm: [f64; 2],
        vib_inc: f32,
        glide: f32,
        attack_decay: f32,
    ) -> f32 {
        self.due(n);
        if self.now.is_multiple_of(SLIDE_REFIT) {
            for s in 0..n {
                if self.voices[s].active && self.voices[s].sliding {
                    self.follow_slide(s);
                }
            }
        }
        let bend_target = self.expression.bend_semitones(f64::from(self.params.bend.value().round())) as f32;
        self.bend_st += glide * (bend_target - self.bend_st);
        if (bend_target - self.bend_st).abs() < 1e-5 {
            self.bend_st = bend_target;
        }
        let depth = self.expression.mod_wheel.max(self.expression.pressure) as f32;
        let vib = if depth > 0.0 {
            self.vibrato_phase = (self.vibrato_phase + vib_inc) % core::f32::consts::TAU;
            depth * VIBRATO_ST * 0.5 * (1.0 - self.vibrato_phase.cos())
        } else {
            0.0
        };
        let shared_st = self.bend_st + vib;
        let mut emf = 0.0f32;
        for v in &mut self.voices[..n] {
            if !v.active {
                continue;
            }
            if v.slide_st != 0.0 {
                v.slide_st -= v.slide_step;
                if v.slide_st * v.slide_step <= 0.0 {
                    v.slide_st = 0.0;
                }
            }
            v.attack_cents *= attack_decay;
            let st = shared_st + v.slide_st + v.attack_cents * 0.01;
            let ratio = if st == 0.0 { 1.0 } else { (st / 12.0).exp2() };
            let gammas = pickup_points(pickup_mm, scale, v.fret, v.slide_st);
            let d = v.string.tick(ratio, &gammas, coils);
            for c in 0..coils {
                let f = flux(d[c], reach);
                emf += f - v.last_flux[c];
                v.last_flux[c] = f;
            }
            let mag = d[0].abs();
            v.level = if mag > v.level { mag } else { v.level * 0.9995 };
            if v.released && v.level < SILENT && v.pending.is_none() {
                v.string.clear();
                v.active = false;
                v.level = 0.0;
                v.last_flux = [0.0; 2];
            }
        }
        emf
    }

    pub(super) fn new(params: &Arc<AlnicoParams>, telemetry: &Telemetry) -> Self {
        Self {
            params: params.clone(),
            fs: 48_000.0,
            voices: core::array::from_fn(Voice::new),
            hand: Hand::default(),
            expression: Expression::new(),
            circuit: CircuitFilter::default(),
            voicing: None,
            tone_now: params.tone.value(),
            cable_now: params.cable.value(),
            open: [40, 45, 50, 55, 59, 64],
            pickup_mm: [42.0, 42.0],
            coils: 1,
            drop: [0; MAX_STRINGS],
            stiffness: Stiffness::at(48_000.0),
            now: 0,
            last_on: 0,
            chord_rank: 0,
            ks_mute: false,
            ks_hammer: false,
            ks_slide: false,
            mute: 0.0,
            bend_st: 0.0,
            vibrato_phase: 0.0,
            seed: 0x2545_F491,
            taps: AlnicoTaps::new(telemetry),
        }
    }

    pub(super) fn prepare(&mut self, fs: f64) {
        self.fs = fs;
        self.stiffness = Stiffness::at(fs);
        for v in &mut self.voices {
            v.string.prepare(fs);
        }
        self.reset();
    }

    pub(super) fn reset(&mut self) {
        for v in &mut self.voices {
            v.reset();
        }
        self.voicing = None;
        self.tone_now = self.params.tone.value();
        self.cable_now = self.params.cable.value();
        self.revoice();
        self.hand.reset();
        self.expression.reset();
        self.circuit.reset();
        self.now = 0;
        self.last_on = 0;
        self.chord_rank = 0;
        self.ks_mute = false;
        self.ks_hammer = false;
        self.ks_slide = false;
        self.mute = 0.0;
        self.bend_st = 0.0;
        self.vibrato_phase = 0.0;
        self.seed = 0x2545_F491;
    }

    /// One output sample (the circuit's voltage, before the trim),
    /// after the events due at it.
    #[inline]
    pub(super) fn sample(&mut self, events: &[stave::Event], next: &mut usize, i: usize, active: &mut bool) -> f32 {
        while *next < events.len() && events[*next].frame <= i {
            let e = events[*next];
            self.handle(&e);
            *next += 1;
            *active = true;
        }
        // The palm, from the knob or the keyswitch.
        let mute = if self.ks_mute { 1.0 } else { self.params.mute.value() };
        if (mute - self.mute).abs() > 0.01 {
            self.mute = mute;
            self.redamp();
        }
        self.now += 1;
        if self.now.is_multiple_of(GLIDE_EVERY) {
            self.glide_circuit();
        }
        if !*active {
            return 0.0;
        }
        let build = self.build();
        let n = build.strings.len();
        let fs = self.fs as f32;
        let emf = self.tick(
            n,
            build.reach,
            build.scale_mm,
            self.coils,
            self.pickup_mm,
            core::f32::consts::TAU * VIBRATO_HZ / fs,
            1.0 - (-1.0 / (0.005 * fs)).exp(),
            (-1.0 / (0.06 * fs)).exp(),
        );
        let y = self.circuit.tick(emf * 48_000.0 / fs * OUT_GAIN * build.level);
        let sounding = self.voices[..n].iter().any(|v| v.active || v.pending.is_some());
        if !sounding && self.circuit.quiet() {
            self.circuit.reset();
            *active = false;
        }
        y
    }

    /// The face's feed: each string's fret and level.
    pub(super) fn publish(&self) {
        let n = self.build().strings.len();
        for s in 0..MAX_STRINGS {
            let (fret, level) = if s < n && self.voices[s].active {
                (f64::from(self.voices[s].fret) / 24.0, f64::from((self.voices[s].level * 2.0).min(1.0)))
            } else {
                (0.0, 0.0)
            };
            self.taps.frets()[s].set(fret);
            self.taps.levels()[s].set(level);
        }
    }
}

