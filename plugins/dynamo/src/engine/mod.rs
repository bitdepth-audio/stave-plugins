//! The dynamo ENGINE — [`Dynamo`], the plugin: sixteen
//! [`DynamoVoice`]s under a
//! quietest-steal [`VoiceRack`] (the Voice form's first shipping
//! consumer). The engine's own job is exactly the
//! BRIDGE the form's layering law prescribes: host note events →
//! `VoiceEvent` (hz resolved here — tuning is engine business, not
//! kernel business), dispatched at their sample offsets so a note
//! landing mid-block sounds mid-block (a law test).
//!
//! THE MOD MATRIX: routes
//! are ordinary PARAMS (7 per slot × 4), evaluated per block per
//! voice and applied as DISPLACE-FROM-BASE: knobs set the base,
//! routes displace, they never fight. Per-voice targets glide over
//! ~5 ms inside the voice (block-rate application without
//! block-rate zipper).
//!
//! SOURCES (all composition over dsp cells, per the kernel rule):
//! * LFO — shaped (dsp basis; S&H/DRIFT are RandomWalk recipes), tempo-
//!   syncable, NOTE-retriggerable (per-voice phase), with an onset
//!   RISE ramp per note (a player's vibrato fades in);
//! * VEL / KEY / ENV / SPREAD — per-voice: the note's velocity and
//!   key, the voice's own envelope, and a stable per-note random
//!   (unison detune generalized to any target);
//! * HEAT — a fatigue integrator of playing intensity (components
//!   warming up: hit it harder and longer, it drifts);
//! * SYMP — the OTHER voices' energy bleeding in (sympathetic
//!   strings; a lone voice hears none).
//!
//! EXPRESSION (docs/controls.md): the sustain pedal holds released
//! notes; pitch bend moves every voice ±2 semitones (the rotor and the
//! wires it drives); the mod wheel leans on FORCE — from the knob up to
//! full drive at full wheel — and aftertouch leans the same way (the
//! harder of the two wins): play into the machine.

use core::sync::atomic::{AtomicU32, Ordering as AtomicOrdering};

use stave::dsp::{
    hz_of_key, mod_lfo_rate, rise, standard_sources, sympathy, tau_coeff, Adsr, AdsrConfig,
    Ensemble, ModLfo, ModLfoShape, NoteSources, Steal, Voice, VoiceEvent, VoiceRack, Xorshift32,
};
use stave::expression::DEFAULT_BEND_SEMITONES;
use stave::prelude::*;
use stave::NoteExpressionKind as X;

mod expression;
mod rotor;
mod wire;

pub use expression::keys_timbre;
use expression::{keys_expression, lean, timbre_damp, VALVE_HOLD_MS};

use rotor::Rotor;
use wire::Wire;

use crate::params::{DynamoParams, ExprSource};

const MAX_VOICES: usize = 16;

/// Every voice's machine-noise generator starts from here.
const NOISE_SEED: u32 = 0x51DE_CA57;

/// Voice-sum headroom: −12 dB per voice, so a four-voice fortissimo
/// chord sums to unity and a full 16-voice storm stays inside +12
/// dBFS BEFORE the output trim (the validation suite's param_sweep
/// caught the unscaled sum at +37 dBFS with the trim maxed).
const VOICE_GAIN: f32 = 0.25;

mod matrix;
use matrix::Routes;

/// One note: an oscillator through its envelope, velocity-scaled,
/// displaced by the matrix.
pub struct DynamoVoice {
    rotor: Rotor,
    /// The body: a detuned wire pair the rotor drives. The machine
    /// is ONE unit — its only voice is this body (no parallel dry
    /// path; the field read a blend knob as two circuits).
    wires: [Wire; 2],
    /// Stereo width: the pair splits mid/side. Glides to its target.
    width: f32,
    width_target: f32,
    /// Contact mode (0 GRIND, 1 STRIKE, 2 BOW) + its gate state.
    contact: usize,
    strike_gate: f32,
    strike_decay: f32,
    /// Machine noise into the wires (arcing + bearing).
    grit: f32,
    noise_rng: Xorshift32,
    /// The seed of this voice's per-note randoms (SPREAD): `reset`
    /// re-draws from it, so a reset machine plays as it did fresh.
    seed: u32,
    /// FORCE: how hard the machine is driven (macro; 0.5 = unity).
    force: f32,
    /// Key held? The escapement engages only while held (an EBow
    /// you lift off — without this, chaotic voices never died and
    /// transport stop/start layered old drones under new notes).
    held: bool,
    /// THE LIFE SYSTEM: hum, bearing, clank, crackle, tension
    /// dials plus their state — every involuntary sound is a
    /// function of machine state, voiced through the wires.
    life: (f32, f32, f32, f32, f32),
    hum_phase: f32,
    hum_inc: f32,
    heat_now: f32,
    bearing_lp: f32,
    clank_amp: f32,
    clank_ph: [f32; 3],
    clank_inc: [f32; 3],
    crackle_wait: u32,
    tension_st: f32,
    /// The last body sample (the BOW's friction sense).
    last_body: f32,
    /// THE BRIDGE: the shared rail every voice reads (previous
    /// sample's ensemble body — the one-sample lag every feedback
    /// observes) and feeds its own body back into.
    bridge: Arc<AtomicU32>,
    couple: f32,
    /// The voice's own share of the rail (subtracted from what it
    /// receives — sympathy is for OTHERS; the passivity law caught
    /// self-regeneration droning at full couple, tail > body).
    own_rail: f32,
    /// THE SUPPLY: boiler pressure (engine-set, block rate).
    supply: f32,
    /// THE ESCAPEMENT: engagement (the CHAOS axis), the pending
    /// tick, and the crossing detector's previous sample.
    chaos: f32,
    /// A tooth in flight: samples remaining, its length, its push.
    esc_run: u32,
    esc_len: u32,
    esc_amp: f32,
    /// Pallet refractory: one tooth per swing (without it the
    /// pallet fired on every crossing and locked partial 2).
    esc_refract: u32,
    /// The pallet's INERTIA: it senses the low-passed swing, not
    /// the jangle (raw-body crossings locked partial 3 — the
    /// winner-take-all of whichever mode dominates the sum).
    esc_sense: f32,
    esc_sense_k: f32,
    esc_prev: f32,
    /// (ring_s, stiff) the wires are tuned for, gliding to the knobs'
    /// target; note-ons tune to it.
    wire_voicing: (f32, f32),
    wire_target: (f32, f32),
    /// False until the first voicing after prepare, which snaps.
    voiced: bool,
    /// Load-sag pitch multiplier target (the ensemble bogs the
    /// machine down; glided like every displacement).
    sag_mult_target: f32,
    sag_mult: f32,
    env: Adsr,
    /// What this note offers the matrix (velocity, key, spread, age,
    /// its LFO phase).
    sources: NoteSources<1>,
    hz: f32,
    /// Route displacement TARGETS (block rate) and their ~5 ms
    /// glides (frame rate) — displace-from-base without zipper.
    pitch_st_target: f32,
    level_db_target: f32,
    pitch_st: f32,
    level_db: f32,
    /// The player's bend (semitones): target per frame from the
    /// engine, glided like the matrix's; and the bend the wires were
    /// last tuned to.
    expr_st_target: f32,
    expr_st: f32,
    tuned_st: f32,
    note_pitch: f32,
    note_timbre: Option<f32>,
    tuned_timbre: Option<f32>,
    note_pressure: Option<f32>,
    /// PRESSURE is this note's steam valve onto the shared boiler: its
    /// floor (`press valve`, as gain), how far it is open now (1 until
    /// the note's pressure is touched), and the frames since note on
    /// (the valve takes hold over [`VALVE_HOLD_MS`] after the attack).
    valve_floor: f32,
    valve: f32,
    since_on: u32,
    /// `timbre bright`: how far TIMBRE moves the wire's damping.
    timbre_depth: f32,
    glide: f32,
    /// Base envelope knobs (the mod scales DECAY from these).
    base_env: AdsrConfig,
    decay_scale: f32,
    sr: f32,
    /// Per-slot lag states (the shaping chain's memory).
    lags: [f32; matrix::SLOTS],
}

impl DynamoVoice {
    fn new(bridge: Arc<AtomicU32>) -> Self {
        Self {
            rotor: Rotor::new(),
            wires: [Wire::new(), Wire::new()],
            width: 0.8,
            width_target: 0.8,
            contact: 0,
            strike_gate: 0.0,
            strike_decay: 0.999,
            grit: 0.15,
            noise_rng: Xorshift32::new(NOISE_SEED),
            seed: 0x9E37_79B9,
            force: 0.5,
            held: false,
            life: (0.0, 0.0, 0.0, 0.0, 0.0),
            hum_phase: 0.0,
            hum_inc: 0.0,
            heat_now: 0.0,
            bearing_lp: 0.0,
            clank_amp: 0.0,
            clank_ph: [0.0; 3],
            clank_inc: [0.0; 3],
            crackle_wait: 4_800,
            tension_st: 0.0,
            last_body: 0.0,
            bridge,
            couple: 0.15,
            own_rail: 0.0,
            supply: 1.0,
            chaos: 0.0,
            esc_run: 0,
            esc_len: 1,
            esc_amp: 0.0,
            esc_refract: 0,
            esc_sense: 0.0,
            esc_sense_k: 0.05,
            esc_prev: 0.0,
            wire_voicing: (0.8, 0.15),
            wire_target: (0.8, 0.15),
            voiced: false,
            sag_mult_target: 1.0,
            sag_mult: 1.0,
            env: Adsr::new(),
            sources: NoteSources::new(0x9E37_79B9),
            hz: 0.0,
            pitch_st_target: 0.0,
            level_db_target: 0.0,
            pitch_st: 0.0,
            level_db: 0.0,
            expr_st_target: 0.0,
            expr_st: 0.0,
            tuned_st: 0.0,
            note_pitch: 0.0,
            note_timbre: None,
            tuned_timbre: None,
            note_pressure: None,
            valve_floor: 0.125,
            valve: 1.0,
            since_on: 0,
            timbre_depth: 1.0,
            glide: 1.0,
            base_env: AdsrConfig {
                attack_ms: 5.0,
                decay_ms: 800.0,
                sustain: 0.0,
                release_ms: 1_200.0,
            },
            decay_scale: 1.0,
            sr: 48_000.0,
            lags: [0.0; matrix::SLOTS],
        }
    }

    fn with_seed(seed: u32, bridge: Arc<AtomicU32>) -> Self {
        let mut v = Self::new(bridge);
        v.seed = seed;
        v.sources = NoteSources::new(seed);
        v
    }

    /// The voice's own envelope level (the ENV source).
    fn env_level(&self) -> f32 {
        self.env.level()
    }

    /// Envelope voicing — WATCH-gated (env.set restates the ADSR).
    /// The envelope with the matrix's decay displacement applied.
    fn scaled_env(&self) -> AdsrConfig {
        AdsrConfig {
            decay_ms: self.base_env.decay_ms * self.decay_scale,
            ..self.base_env
        }
    }

    fn set_env(&mut self, env: AdsrConfig) {
        self.base_env = env;
        self.env.set(&self.scaled_env());
    }

    /// The MACHINE's build sheet — applied EVERY BLOCK (macros
    /// are modulated globally; setters are cheap and idempotent).
    #[allow(clippy::too_many_arguments)]
    fn set_machine(
        &mut self,
        mass_ms: f32,
        poles: f32,
        wheel: u16,
        wires: (f32, f32, f32, f32), // (ring_s, stiff, memory, width)
        touch: (usize, f32, f32, f32, f32), // (contact, grit, couple, chaos, force)
        sr: f32,
    ) {
        self.rotor.set(mass_ms, poles, wheel, sr);
        let (ring_s, stiff, memory, width) = wires;
        self.width_target = width;
        self.wire_target = (ring_s, stiff);
        if !self.voiced {
            self.width = width;
            self.voiced = true;
        }
        self.contact = touch.0;
        self.grit = touch.1;
        self.couple = touch.2;
        self.chaos = touch.3;
        self.force = touch.4;
        // STRIKE contact: ~20 ms exponential release.
        self.strike_decay = (-1.0 / (0.020 * sr)).exp();
        self.wires[0].set_memory(memory);
        self.wires[1].set_memory(memory);
    }

    /// Glide ring and stiffness toward the knobs, retuning the sounding
    /// wires as they move (knobs bend a live note). Snaps when unvoiced.
    fn glide_wires(&mut self) {
        let (ring, stiff) = self.wire_voicing;
        let (ring_to, stiff_to) = self.wire_target;
        let next = if ring.is_nan() {
            (ring_to, stiff_to)
        } else {
            (
                ring + self.glide * (ring_to - ring),
                stiff + self.glide * (stiff_to - stiff),
            )
        };
        if next != self.wire_voicing {
            self.wire_voicing = next;
            self.tune_wires();
        }
    }

    /// Tune the wires to the note, bent by the player, at the current
    /// voicing.
    fn tune_wires(&mut self) {
        if self.hz <= 0.0 {
            return;
        }
        let (ring_s, stiff) = if self.wire_voicing.0.is_nan() {
            self.wire_target
        } else {
            self.wire_voicing
        };
        let hz = self.hz * (self.tuned_st / 12.0).exp2();
        self.wires[0].tune(hz, -wire::PAIR_CENTS, ring_s, stiff, self.sr);
        self.wires[1].tune(hz, wire::PAIR_CENTS, ring_s, stiff, self.sr);
    }

    /// The LIFE dials + shared-supply hum clock, per block. The
    /// hum PHASE is engine-mastered so all voices hum coherently
    /// (one supply); heat rides along for the crackle rate.
    fn set_life(
        &mut self,
        life: (f32, f32, f32, f32, f32),
        hum_inc: f32,
        hum_phase: f32,
        heat: f32,
    ) {
        self.life = life;
        self.hum_inc = hum_inc;
        self.hum_phase = hum_phase;
        self.heat_now = heat;
    }

    /// The ensemble's load, applied as a pitch-flattening multiplier
    /// (the supply sags — forge physics as pitch behavior). A
    /// drooping boiler flattens further AND is handed to the drive.
    fn set_load(&mut self, load: f32, sag: f32, pressure: f32) {
        let starved = (1.0 - pressure) * 0.6;
        self.sag_mult_target = (-(sag * (load + starved) * rotor::SAG_RANGE_ST) / 12.0).exp2();
        self.supply = pressure;
    }

    /// Block rate: the expression depths (`press valve` as gain,
    /// `timbre bright`). A new depth re-damps on the next tick.
    fn set_expression_depths(&mut self, valve_floor: f32, timbre_depth: f32) {
        self.valve_floor = valve_floor;
        if timbre_depth != self.timbre_depth {
            self.timbre_depth = timbre_depth;
            self.tuned_timbre = None;
        }
    }

    /// This note's draw on the boiler: its level through its valve
    /// (leaning on one note starves its neighbours).
    fn draw(&self) -> f32 {
        self.level() * self.valve
    }

    /// Evaluate the routes for THIS voice (per-voice sources read
    /// the voice's own state) and set the displacement targets.
    fn apply_routes(&mut self, routes: &Routes, sv: &matrix::SrcValues) {
        let mut lags = self.lags;
        let d = matrix::evaluate(routes, sv, &mut lags);
        self.lags = lags;
        self.pitch_st_target = d.pitch_st;
        self.level_db_target = d.level_db;
        let scale = d.decay_oct.exp2();
        if (scale - self.decay_scale).abs() > 1e-3 {
            self.decay_scale = scale;
            self.env.set(&self.scaled_env());
        }
    }
}

impl Voice for DynamoVoice {
    fn prepare(&mut self, sample_rate: f32) {
        self.sr = sample_rate;
        // ~5 ms displacement glide (block-rate targets, no zipper).
        self.glide = tau_coeff(ms(5.0), sample_rate);
        self.env.prepare(sample_rate);
        self.wires[0].prepare(sample_rate);
        self.wires[1].prepare(sample_rate);
        self.reset();
    }
    fn reset(&mut self) {
        // Everything a note leaves behind goes, down to the noise and
        // spread draws: a reset machine plays exactly as it did fresh.
        self.voiced = false;
        self.wire_voicing = (f32::NAN, f32::NAN);
        self.noise_rng = Xorshift32::new(NOISE_SEED);
        self.sources = NoteSources::new(self.seed);
        self.lags = [0.0; matrix::SLOTS];
        self.decay_scale = 1.0;
        self.env.set(&self.base_env);
        self.env.reset();
        self.rotor.reset();
        self.wires[0].reset();
        self.wires[1].reset();
        self.strike_gate = 0.0;
        self.last_body = 0.0;
        self.own_rail = 0.0;
        self.esc_run = 0;
        self.esc_amp = 0.0;
        self.esc_refract = 0;
        self.esc_sense = 0.0;
        self.esc_prev = 0.0;
        self.held = false;
        self.hum_phase = 0.0;
        self.bearing_lp = 0.0;
        self.clank_amp = 0.0;
        self.clank_ph = [0.0; 3];
        self.crackle_wait = 4_800;
        self.tension_st = 0.0;
        self.sag_mult_target = 1.0;
        self.sag_mult = 1.0;
        self.sources.velocity = 0.0;
        self.pitch_st = 0.0;
        self.level_db = 0.0;
        self.pitch_st_target = 0.0;
        self.level_db_target = 0.0;
        self.expr_st_target = 0.0;
        self.expr_st = 0.0;
        self.tuned_st = 0.0;
        self.note_pitch = 0.0;
        self.note_timbre = None;
        self.tuned_timbre = None;
        self.note_pressure = None;
        self.valve = 1.0;
        self.since_on = 0;
        self.rotor.set_torque(1.0);
    }
    fn note_on(&mut self, hz: f32, velocity: f32) {
        self.note_pitch = 0.0;
        self.note_timbre = None;
        self.tuned_timbre = None;
        self.note_pressure = None;
        self.valve = 1.0;
        self.since_on = 0;
        self.rotor.set_torque(1.0);
        self.wires[0].set_damp(wire::DAMP);
        self.wires[1].set_damp(wire::DAMP);
        self.hz = hz;
        // Tuned to the note itself; a held bend retunes it next tick.
        self.tuned_st = 0.0;
        // The rotor is COMMANDED, not set: it spins up from
        // wherever the shaft currently sits (0 from silence, the
        // previous note's speed on a reused voice — the machine
        // keeps spinning; reproducible because reset() stops it).
        self.rotor.command(hz);
        // The wires retune to the note; their STATE persists — a
        // struck body keeps ringing through a retune (reset() is
        // the only silence).
        let (ring_s, stiff) = if self.wire_voicing.0.is_nan() {
            self.wire_target
        } else {
            self.wire_voicing
        };
        self.wires[0].tune(hz, -wire::PAIR_CENTS, ring_s, stiff, self.sr);
        self.wires[1].tune(hz, wire::PAIR_CENTS, ring_s, stiff, self.sr);
        self.strike_gate = 1.0;
        self.held = true;
        // THE CLANK: contact collision modes — the joint's own
        // inharmonic partials, mostly independent of the note (a
        // hammer sounds like a hammer), lightly keyed.
        self.clank_amp = velocity;
        let base = 620.0 + hz * 0.35;
        for (i, r) in [1.0f32, 1.83, 3.19].iter().enumerate() {
            self.clank_inc[i] = core::f32::consts::TAU * base * r / self.sr;
            self.clank_ph[i] = 0.0;
        }
        // The pallet's inertia tracks THIS note's swing.
        self.esc_sense_k = 1.0 - (-core::f32::consts::TAU * hz * 1.2 / self.sr).exp();
        self.env.gate_on();
        self.sources.note_on(Hz::new(hz), velocity);
    }
    fn note_off(&mut self) {
        self.env.gate_off();
        self.held = false;
    }
    fn choke(&mut self) {
        self.env.choke();
    }
    fn active(&self) -> bool {
        // A struck body: alive while the envelope gates the exciter
        // OR any wire still holds energy.
        self.env.active() || self.wires[0].alive() || self.wires[1].alive()
    }
    fn level(&self) -> f32 {
        self.env.level() * self.sources.velocity
    }
    fn tick(&mut self) -> (f32, f32) {
        self.sources.tick();
        // Displacements glide toward their block-rate targets; the
        // glide is the anti-zipper, not the modulation (routes are
        // the modulation).
        self.pitch_st += self.glide * (self.pitch_st_target - self.pitch_st);
        self.level_db += self.glide * (self.level_db_target - self.level_db);
        self.sag_mult += self.glide * (self.sag_mult_target - self.sag_mult);
        self.width += self.glide * (self.width_target - self.width);
        self.expr_st += self.glide * (self.expr_st_target - self.expr_st);
        let total_pitch = self.expr_st + self.note_pitch;
        let bent = if total_pitch.abs() > 1e-4 {
            total_pitch
        } else {
            0.0
        };
        if bent != self.tuned_st {
            self.tuned_st = bent;
            self.tune_wires();
        }
        if let Some(t) = self.note_timbre.filter(|t| {
            self.tuned_timbre
                .is_none_or(|old| (old - *t).abs() > 1.0 / 1024.0)
        }) {
            let damp = wire::DAMP + self.timbre_depth * (timbre_damp(t) - wire::DAMP);
            self.wires[0].set_damp(damp);
            self.wires[1].set_damp(damp);
            self.tuned_timbre = Some(t);
            self.tune_wires();
        }
        self.glide_wires();
        {
            // TENSION: a loud body bends its own pitch sharp and
            // settles as it decays (the real-string nonlinearity —
            // glided like every displacement).
            let (.., tension_dial) = self.life;
            let energy = (self.wires[0].energy() + self.wires[1].energy()).min(1.2);
            let target_st = tension_dial * energy * 0.9;
            self.tension_st += self.glide * (target_st - self.tension_st);
            // Commanded speed = note × matrix displacement × sag ×
            // tension; the rotor's own inertia does the rest.
            let mut hz = self.hz * self.sag_mult;
            let bend = self.pitch_st + self.tension_st + self.tuned_st;
            if bend.abs() > 1e-4 {
                hz *= (bend / 12.0).exp2();
            }
            // The MOTOR is powered while the envelope runs; when it
            // closes the rotor freewheels DOWN (command 0). Without
            // this the shaft spun at the stale note's speed forever
            // and the speed-scaled bearing noise kept the wires
            // above the alive floor — the field's everlasting drone.
            if self.env.active() {
                self.rotor.command(hz / self.sr);
            } else {
                self.rotor.command(0.0);
            }
        }
        let g = if self.level_db.abs() > 1e-4 {
            db_to_amp(self.level_db)
        } else {
            1.0
        };
        // The envelope gates the EXCITER, not the output: the body
        // rings on after the note ends. HOW the exciter touches the
        // wire is the contact mode — a machine that never lets go
        // is a supersaw; one that strikes and listens is not.
        let env = self.env.next();
        let gate = match self.contact {
            1 => {
                // STRIKE: ~20 ms of contact, then the body sings.
                self.strike_gate *= self.strike_decay;
                env * self.strike_gate
            }
            2 => {
                // BOW: stick-slip — the faster the wire already
                // moves with the bow, the less energy transfers.
                env * (1.0 - (2.5 * self.last_body).abs().min(0.9))
            }
            _ => env, // GRIND
        };
        // A drooping boiler starves the exciter (breathy under
        // chords); at pressure 1 the factor is exactly 1.0.
        // THE ESCAPEMENT's tooth re-opens the machine's OWN
        // exciter for a quarter period (a raw push into the wires
        // sounded like a second oscillator — field report: the
        // sustained tone must wear the commutation's timbre).
        let mut tooth = 0.0;
        if self.esc_run > 0 {
            self.esc_run -= 1;
            // Half-cosine: smooth in, smooth out (square edges
            // read as broadband buzz, measured).
            let progress = 1.0 - self.esc_run as f32 / self.esc_len as f32;
            tooth = self.esc_amp * (core::f32::consts::PI * progress).sin();
        }
        let mut drive = self.rotor.tick()
            * (gate + tooth)
            * self.sources.velocity
            * g
            * (0.4 + 0.6 * self.supply)
            * self.valve
            * (2.0 * self.force);
        // One white draw feeds every noise mouth this sample.
        let (hum, bearing, clank, crackle, _) = self.life;
        let hammering = self.contact == 1 && self.strike_gate > 1e-4;
        let noisy = self.grit > 1e-3 || hammering || bearing > 1e-3 || crackle > 1e-3;
        let white = if noisy {
            self.noise_rng.next_bipolar()
        } else {
            0.0
        };
        if self.grit > 1e-3 {
            drive += white * self.grit * 0.9 * env * self.sources.velocity;
        }
        // The HAMMER is mechanically separate from the motor: a
        // strike on a stopped rotor still speaks.
        if hammering {
            drive += white * self.strike_gate * env * self.sources.velocity * 1.6;
        }
        // THE LIFE SYSTEM — involuntary sounds, every one a
        // function of machine STATE, all through the wires:
        // HUM: the shared supply's ripple — AM on the drive plus an
        // electrical leak, both deepening as the boiler strains.
        if hum > 1e-3 {
            let h = self.hum_phase.sin();
            self.hum_phase += self.hum_inc;
            let strain = 0.3 + 0.7 * (1.0 - self.supply);
            drive *= 1.0 + hum * 0.3 * strain * h;
            drive += hum * 0.12 * strain * h * env * self.sources.velocity;
        }
        // BEARING: rumble + brush hiss that follow the ACTUAL
        // rotor speed; the hiss bursts land at brush transitions.
        if bearing > 1e-3 {
            let speed = (self.rotor.rate() * self.sr / 400.0).min(1.4);
            if speed > 1e-4 {
                self.bearing_lp += 0.03 * (white - self.bearing_lp);
                let hiss = white * self.rotor.brush_gate() * 0.35;
                drive += bearing * speed * (self.bearing_lp * 1.8 + hiss) * 0.5;
            }
        }
        // CLANK: the contact's own collision modes, ~12 ms.
        if clank > 1e-3 && self.clank_amp > 1e-3 {
            let mut burst = 0.0;
            for i in 0..3 {
                burst += self.clank_ph[i].sin();
                self.clank_ph[i] += self.clank_inc[i];
            }
            drive += clank * self.clank_amp * burst * 0.25;
            self.clank_amp *= 1.0 - 1.0 / (0.012 * self.sr);
        }
        // CRACKLE: aging pops whose RATE rides heat + magnetism —
        // on a POWERED voice only (a dead machine doesn't pop; the
        // ungated pops re-struck the ringing wires forever).
        if crackle > 1e-3 && self.env.active() {
            if self.crackle_wait == 0 {
                let age = 0.15 + self.heat_now + self.wires[0].magnetization();
                drive += white.signum() * crackle * 0.8 * age.min(1.5);
                // Next pop: 30–400 ms, sooner on an aged machine.
                let u = (white.abs()).min(1.0);
                self.crackle_wait = (self.sr * (0.03 + 0.37 * u / age.min(1.5))) as u32;
            } else {
                self.crackle_wait -= 1;
            }
        }
        // THE BRIDGE: last sample's ensemble — minus this voice's
        // own share — bleeds into its wires, scaled by the wire's
        // own termination LOSS (bridge admittance: loop gain stays
        // put when the ring knob moves; a flat constant droned).
        if self.couple > 1e-3 {
            let rail = f32::from_bits(self.bridge.load(AtomicOrdering::Relaxed));
            drive += self.couple * 0.6 * self.wires[0].loss() * (rail - self.own_rail);
        }
        let a = self.wires[0].tick(drive);
        let b = self.wires[1].tick(drive);
        self.last_body = 0.5 * (a + b);
        // The share this voice will have contributed to the rail
        // (same soft-clip domain), read back out next sample.
        self.own_rail = self.last_body / (1.0 + self.last_body.abs());
        // THE ESCAPEMENT: on the wire's own positive crossing the
        // pallet releases one tooth of supply energy — phase-locked
        // by construction (entrainment is free: the wire IS the
        // pendulum). Tooth energy scales with the wire's loss, so
        // the self-sustained amplitude is ring-independent (the
        // bridge-admittance principle). Past the entrained regime
        // the clock BREAKS: teeth skip and double stochastically.
        if self.chaos > 1e-3 && self.held {
            self.esc_sense += self.esc_sense_k * (self.last_body - self.esc_sense);
            let crossed = self.esc_prev <= 0.0 && self.esc_sense > 0.0;
            self.esc_prev = self.esc_sense;
            if self.esc_refract > 0 {
                self.esc_refract -= 1;
            } else if crossed {
                let r = self.noise_rng.next_unit();
                let broken = (self.chaos - 0.55).max(0.0) * 1.6;
                let strength = if r < broken {
                    0.0 // skipped tooth
                } else if r > 1.0 - broken * 0.5 {
                    2.0 // double tooth
                } else {
                    1.0
                };
                let loss = self.wires[0].loss();
                let period = (self.sr / self.hz.max(20.0)).max(2.0);
                // Push starts at the crossing — maximum velocity,
                // maximum power transfer (the swing-pushing law) —
                // and the pallet rearms only after 0.6 of the
                // note's period: ONE tooth per swing.
                self.esc_run = (period * 0.25) as u32;
                self.esc_len = self.esc_run.max(1);
                self.esc_refract = (period * 0.6) as u32;
                // The rotor (~±0.7) carries the tooth now: rescale
                // so the sustained equilibrium matches the direct-
                // push calibration.
                self.esc_amp = strength * self.chaos * 8.0 * self.supply * loss;
            }
        }
        // The PAIR is the stereo field: mid/side on the two wires —
        // the body IS the machine's voice, whole (one unit, no
        // parallel dry circuit).
        let mid = 0.5 * (a + b);
        let side = 0.5 * (a - b) * self.width;
        (mid + side, mid - side)
    }

    const EXPRESSIVE: bool = true;

    fn tick_expressive(&mut self, x: &stave::NoteExpressions) -> (f32, f32) {
        self.note_pitch = x.get(X::Pitch);
        self.note_timbre = x.touched(X::Timbre).then(|| x.get(X::Timbre));
        self.note_pressure = x.touched(X::Pressure).then(|| x.get(X::Pressure));
        if let Some(p) = self.note_pressure {
            // The valve takes hold once the attack has struck: the
            // first VALVE_HOLD_MS after it fade from open to `p`'s.
            let attack = self.base_env.attack_ms * 0.001 * self.sr;
            let hold_len = VALVE_HOLD_MS * 0.001 * self.sr;
            let hold = ((self.since_on as f32 - attack) / hold_len).clamp(0.0, 1.0);
            let open = self.valve_floor + (1.0 - self.valve_floor) * p;
            self.valve = 1.0 - hold * (1.0 - open);
            // A light touch scoops up to pitch, a firm one snaps.
            self.rotor.set_torque(0.25 + 0.75 * self.valve);
        }
        self.since_on = self.since_on.saturating_add(1);
        self.tick()
    }
}

/// The machine's telemetry: per-slot live SOURCE values (the route
/// rows' traces — per-voice sources publish the most recent note's
/// value, the ring dances to what you just played, the Vital feel),
/// then the DIAGRAM's spin, shaft, glow, boiler and bridge rail.
#[derive(Taps)]
pub struct DynamoTaps {
    pub mod_1: Tap,
    pub mod_2: Tap,
    pub mod_3: Tap,
    pub mod_4: Tap,
    pub mod_5: Tap,
    pub mod_6: Tap,
    pub mod_7: Tap,
    pub mod_8: Tap,
    pub mod_9: Tap,
    pub mod_10: Tap,
    pub spin: Tap,
    pub shaft: Tap,
    pub glow: Tap,
    pub boiler: Tap,
    pub rail: Tap,
}

impl DynamoTaps {
    /// The route rows' taps, slot order.
    pub const MODS: [TapId; matrix::SLOTS] = [
        Self::MOD_1,
        Self::MOD_2,
        Self::MOD_3,
        Self::MOD_4,
        Self::MOD_5,
        Self::MOD_6,
        Self::MOD_7,
        Self::MOD_8,
        Self::MOD_9,
        Self::MOD_10,
    ];

    fn mods(&self) -> [&Tap; matrix::SLOTS] {
        [
            &self.mod_1,
            &self.mod_2,
            &self.mod_3,
            &self.mod_4,
            &self.mod_5,
            &self.mod_6,
            &self.mod_7,
            &self.mod_8,
            &self.mod_9,
            &self.mod_10,
        ]
    }
}

pub struct Dynamo {
    params: Arc<DynamoParams>,
    output: Smoother,
    sr: f32,
    rack: VoiceRack<DynamoVoice, MAX_VOICES>,
    /// Envelope + shape re-voice only when a knob moved. Reset in
    /// prepare — the ACTIVATION LAW (a re-prepare wipes what the
    /// params can't see).
    voicing: Watch<4>,
    /// The matrix clock (global source; per-voice sources live in
    /// the notes themselves).
    lfo: ModLfo,
    /// HEAT and the last note played.
    ensemble: Ensemble,
    /// The player's controllers, and the bend and FORCE last sent to
    /// the voices.
    expression: Expression,
    expr_st: f32,
    expr_force: f32,
    /// KEYS: the timbre and pressure last given every note, each None
    /// until its controller first moves.
    keys: [Option<f32>; 2],
    /// THE SUPPLY: boiler pressure, drained by the ensemble.
    pressure: f32,
    /// The supply's ripple clock (one hum for the whole machine).
    hum_phase: f32,
    /// The GLOBAL macro pass's lag states (motion rows).
    global_lags: [f32; matrix::SLOTS],
    /// THE BRIDGE rail (shared with every voice).
    bridge_rail: Arc<AtomicU32>,
    taps: DynamoTaps,
    /// What the block-rate modulation matrix costs, evaluated per voice
    /// (`matrix_ns_per_sample`, `matrix_load`).
    matrix_cost: CostTaps,
    /// What the machine costs: the event bridge, every voice's rotor,
    /// wires and body, and the shared bridge rail, per sample
    /// (`machine_ns_per_sample`, `machine_load`).
    machine_cost: CostTaps,
}



impl Dynamo {
    fn reset_expression(&mut self) {
        self.expression.reset();
        self.expr_st = 0.0;
        self.expr_force = f32::NAN;
        self.keys = [None; 2];
    }
}

impl Plugin for Dynamo {
    const INFO: Info = Info {
        id: "audio.bitdepth.dynamo.vst3",
        name: "Dynamo",
        vendor: "Bitdepth Audio",
        url: "",
        description: "The impossible machine: rotor, wires with memory, shared bridge and boiler.",
        features: &[Feature::Instrument, Feature::Synthesizer, Feature::Stereo],
        ..Info::INSTRUMENT
    };
    /// Up to sixteen physically-modelled voices (rotor, two wires with
    /// memory, contact and body) on a shared bridge: at the worst knobs
    /// (a chord struck every half second) ~1090 ns a sample a channel on
    /// the x86_64 build host; twice that leaves a slower machine room.
    const CPU_BUDGET: Budget = Budget::per_channel(2_200.0);
    /// An instrument: no audio in, stereo out — stated.
    const LAYOUTS: &'static [Layout] = &[Layout::INSTRUMENT];
    const NOTE_EXPRESSIONS: &'static [NoteExpressionKind] = &[X::Pitch, X::Timbre, X::Pressure];
    type Params = DynamoParams;

    fn new(params: &Arc<DynamoParams>, telemetry: &Telemetry) -> Self {
        let bridge_rail: Arc<AtomicU32> = Arc::new(AtomicU32::new(0));
        let taps = DynamoTaps::new(telemetry);
        // The diagram's resting state, published before the face
        // mounts (a picture needs its taps at birth, not after the
        // first block): idle is at speed, the boiler full.
        taps.spin.set(1.0);
        taps.boiler.set(1.0);
        Self {
            output: Smoother::new(&params.output),
            params: params.clone(),
            sr: 48_000.0,
            rack: {
                let bridge = bridge_rail.clone();
                VoiceRack::new(Steal::Quietest, move |i| {
                    DynamoVoice::with_seed(
                        0x9E37_79B9 ^ (i as u32).wrapping_mul(0x9E37_79B1),
                        bridge.clone(),
                    )
                })
            },
            voicing: Watch::new(),
            lfo: ModLfo::new(ms(833.0), 0xC0FF_EE01),
            ensemble: Ensemble::default(),
            expression: Expression::new(),
            expr_st: 0.0,
            expr_force: f32::NAN,
            keys: [None; 2],
            pressure: 1.0,
            hum_phase: 0.0,
            global_lags: [0.0; matrix::SLOTS],
            bridge_rail,
            taps,
            matrix_cost: CostTaps::new(telemetry, cost_tap_ids!("matrix")),
            machine_cost: CostTaps::new(telemetry, cost_tap_ids!("machine")),
        }
    }

    fn prepare(&mut self, env: &Environment) {
        self.output.prepare(env);
        self.sr = env.sample_rate;
        self.rack.prepare(env.sample_rate);
        self.lfo.prepare(env.sample_rate);
        self.matrix_cost.prepare(env.sample_rate);
        self.machine_cost.prepare(env.sample_rate);
        self.lfo.reset();
        self.ensemble.reset();
        self.pressure = 1.0;
        self.global_lags = [0.0; matrix::SLOTS];
        self.bridge_rail.store(0, AtomicOrdering::Relaxed);
        self.voicing.reset();
        self.reset_expression();
    }

    fn reset(&mut self) {
        // The WHOLE machine powers down (a transport stop must be
        // a known place — accumulated spin/heat/pressure across
        // stops read as creeping nondeterminism in the field).
        self.rack.reset();
        self.ensemble.reset();
        self.pressure = 1.0;
        self.hum_phase = 0.0;
        self.global_lags = [0.0; matrix::SLOTS];
        self.bridge_rail.store(0, AtomicOrdering::Relaxed);
        self.lfo.reset();
        self.reset_expression();
    }

    fn process(&mut self, block: &mut Block<'_>) {
        let p = &*self.params;
        // 1. Param changes become structure.
        if self
            .voicing
            .changed([&p.attack, &p.decay, &p.sustain, &p.release])
        {
            let env = AdsrConfig {
                attack_ms: p.attack.value(),
                decay_ms: p.decay.value(),
                sustain: p.sustain.value(),
                release_ms: p.release.value(),
            };
            for v in self.rack.voices_mut() {
                v.set_env(env);
            }
        }

        // 1b. The matrix: snapshot the route params (7 per slot),
        //     advance the global clocks, then evaluate per voice.
        let frames = block.frames();
        let block_s = frames as f32 / self.sr;
        let tempo = block.transport().and_then(|t| t.tempo_bpm).unwrap_or(120.0) as f32;
        let hz = mod_lfo_rate(
            p.lfo_rate.value_as(),
            p.lfo_sync.value().to_index() as usize,
            tempo,
        );
        self.lfo.set(
            hz,
            ModLfoShape::from_index(p.lfo_shape.value().to_index() as usize),
        );
        let global_lfo = self.lfo.tick_frames(frames);
        self.ensemble.leak(seconds(f64::from(block_s)));
        let routes = Routes {
            slots: p.routes.each_ref().map(|r| r.slot(block_s)),
        };
        // The ensemble's energy feeds SYMP, the boiler, and the
        // global macro pass.
        let (mut total_level, mut total_draw) = (0.0f32, 0.0f32);
        for v in self.rack.voices_mut() {
            total_level += v.level();
            total_draw += v.draw();
        }
        // THE GLOBAL MACRO PASS: motion rows evaluate ONCE per
        // block with ensemble source values — one motion animates
        // the machine, not sixteen private copies. (Voice targets
        // in the same table evaluate per voice below; each scope
        // owns its own lag states.)
        let global_sv = self.ensemble.sources(global_lfo, total_level);
        let mut glags = self.global_lags;
        let gd = matrix::evaluate(&routes, &global_sv, &mut glags);
        self.global_lags = glags;
        let force_base = (p.force.value() + gd.force).clamp(0.0, 1.0);
        let keys_mode = p.expr_source.value() == ExprSource(1);
        let force = lean(force_base, &self.expression, keys_mode);
        let mass = (p.mass.value() * gd.mass_oct.exp2()).clamp(1.0, 8_000.0);
        let memory = (p.memory.value() + gd.memory).clamp(0.0, 1.0);
        let couple = (p.couple.value() + gd.couple).clamp(0.0, 1.0);
        let steam = (p.steam.value() + gd.steam).clamp(0.0, 1.0);
        let chaos = (p.chaos.value() + gd.chaos).clamp(0.0, 1.0);
        // THE LOAD + THE SUPPLY, with the EFFECTIVE steam.
        let drain = (1.0 - steam) * 0.35 * total_draw * block_s;
        let recover = (1.0 - self.pressure) * (block_s / 1.2);
        self.pressure = (self.pressure - drain + recover).clamp(0.05, 1.0);
        let sag = p.sag.value();
        let load = (total_level / 4.0).clamp(0.0, 1.0);
        let pressure = self.pressure;
        // The machine's build sheet, applied EVERY block (macros
        // are live; setters are cheap and idempotent).
        {
            let poles = rotor::POLE_COUNTS[(p.poles.value().to_index() as usize).min(6)];
            let wheel = rotor::WHEEL_BITS[(p.wheel.value().to_index() as usize).min(7)];
            let wires = (p.ring.value(), p.stiff.value(), memory, p.width.value());
            let touch = (
                p.contact.value().to_index() as usize,
                p.grit.value(),
                couple,
                chaos,
                force,
            );
            let sr = self.sr;
            // One supply, one hum: the master phase advances per
            // block; voices integrate the same increment locally,
            // so the whole machine hums coherently at ~53 Hz.
            let hum_inc = core::f32::consts::TAU * 53.0 / sr;
            let hum_phase = self.hum_phase;
            self.hum_phase = (self.hum_phase + hum_inc * frames as f32) % core::f32::consts::TAU;
            let life = (
                p.hum.value(),
                p.bearing.value(),
                p.clank.value(),
                p.crackle.value(),
                p.tension.value(),
            );
            let heat = self.ensemble.heat();
            let valve_floor = db_to_amp(p.press_valve.value());
            let timbre_depth = p.timbre_bright.value();
            for v in self.rack.voices_mut() {
                v.set_machine(mass, poles, wheel, wires, touch, sr);
                v.set_load(load, sag, pressure);
                v.set_life(life, hum_inc, hum_phase, heat);
                v.set_expression_depths(valve_floor, timbre_depth);
            }
        }
        if routes.any() {
            self.matrix_cost.measure(frames, || {
                let rise_ms = p.lfo_rise.value();
                let note_trig = p.lfo_trig.value() == crate::params::LfoTrig(1);
                let ensemble = &self.ensemble;
                let sr = self.sr;
                let lfo = &self.lfo;
                for v in self.rack.voices_mut() {
                    // The voice's own LFO value: NOTE trig reads its own
                    // phase, and the RISE ramp fades it in from note-on.
                    let raw_lfo = if note_trig {
                        lfo.at_phase(v.sources.lfo_phases[0])
                    } else {
                        global_lfo
                    };
                    v.sources.lfo_phases[0] =
                        lfo.advance_phase(v.sources.lfo_phases[0], seconds(f64::from(block_s)));
                    let ramp = rise(v.sources.age, ms(f64::from(rise_ms)), sr);
                    let sv: matrix::SrcValues = standard_sources(
                        raw_lfo * ramp,
                        &v.sources,
                        v.env_level(),
                        ensemble,
                        sympathy(total_level, v.level()),
                    );
                    v.apply_routes(&routes, &sv);
                }
            });
        }
        if self.taps.spin.is_attached() {
            // THE DIAGRAM's telemetry: the machine, seen. The
            // showcase voice is the loudest living one.
            let mut spin = 1.0f32;
            let mut shaft = 0.0f32;
            let mut glow = 0.0f32;
            let mut best = -1.0f32;
            for v in self.rack.voices_mut() {
                let e = v.wires[0].energy() + v.wires[1].energy();
                glow += e;
                let score = v.level() + e;
                if score > best && score > 1e-4 {
                    best = score;
                    spin = v.rotor.spin();
                    shaft = v.rotor.shaft();
                }
            }
            self.taps.spin.set(f64::from(spin));
            self.taps.shaft.set(f64::from(shaft));
            self.taps.glow.set(f64::from((glow * 0.6).clamp(0.0, 1.0)));
            self.taps.boiler.set(f64::from(self.pressure));
            let rail = f32::from_bits(self.bridge_rail.load(AtomicOrdering::Relaxed)).abs();
            self.taps.rail.set(f64::from(rail.min(1.0)));
            // The rings' feed: each slot's live SOURCE value (±1).
            // Per-voice sources publish the most recent note's or an
            // ensemble view — the ring is an indicator, not a meter.
            let mut total_level = 0.0f32;
            for v in self.rack.voices_mut() {
                total_level += v.level();
            }
            let shown = self.ensemble.sources(global_lfo, total_level);
            for (slot, tap) in routes.slots.iter().zip(self.taps.mods()) {
                tap.set(f64::from(slot.source(&shown).unwrap_or(0.0)));
            }
        }

        // 2. The audio block: the BRIDGE (host events → VoiceEvent,
        //    at their frame offsets) around the rack's tick.
        let mut out_ramp = self.output.ramp(block, &p.output);
        let bridge_rail = self.bridge_rail.clone();
        let rack = &mut self.rack;
        let mut notes = EventCursor::new(block.events());
        let ensemble = &mut self.ensemble;
        let (expression, sent_st, sent_force) = (
            &mut self.expression,
            &mut self.expr_st,
            &mut self.expr_force,
        );
        *sent_force = force;
        let keys = &mut self.keys;
        self.machine_cost.measure(frames, || {
            block.lanes::<2>().run(|fr| {
                for event in notes.due(fr.index()) {
                    let on = stave::play(rack, expression, event, hz_of_key);
                    if let Some(VoiceEvent::On { hz, velocity, .. }) = on {
                        ensemble.note_on(Hz::new(hz), velocity);
                    }
                    if keys_mode {
                        keys_expression(rack, expression, keys, on, keys_timbre);
                    }
                }
                let st = expression.bend_semitones(DEFAULT_BEND_SEMITONES) as f32;
                let force = lean(force_base, expression, keys_mode);
                if st != *sent_st || force != *sent_force {
                    (*sent_st, *sent_force) = (st, force);
                    for v in rack.voices_mut() {
                        v.expr_st_target = st;
                        v.force = force;
                    }
                }
                let g = db_to_amp(out_ramp.next()) * VOICE_GAIN;
                let (l, r) = rack.tick();
                // Write THE BRIDGE rail: the ensemble body, softly
                // clipped (the nonlinear junction), read next sample.
                let sum = 0.5 * (l + r);
                let rail = sum / (1.0 + sum.abs());
                bridge_rail.store(rail.to_bits(), AtomicOrdering::Relaxed);
                fr.write(0, l * g);
                fr.write(1, r * g);
            })
        });
    }

    /// Honest from the knobs: the longest a released note can ring
    /// (release parks at −80 dB ≈ 9.3 τ).
    fn tail(&self) -> Tail {
        let r_s = self.params.release.value() * 0.001 * 9.3;
        Tail::Samples((r_s * self.sr) as u32)
    }

    fn face(params: &DynamoParams) -> Option<Face> {
        Some(crate::editor::face(params))
    }

    fn presets(params: &DynamoParams) -> Vec<Preset> {
        crate::presets::presets(params)
    }
}
