//! Render 8 stereo 48 kHz 24-bit audition loops from Bitdepth Timber into an
//! output directory (default: `/Users/ryanbahan/Music/Bitdepth/Timber Auditions`).
//!
//! Usage:
//!   cargo run --release -p stave-timber-vst3 --example render_loops -- [OUT_DIR]

use std::fs::{self, File};
use std::path::PathBuf;

use stave::prelude::*;
use stave::{ExpressionEvent, ExpressionKind, NoteExpressionKind, NoteRef};
use stave_test::PluginHarness;
use stave_timber_vst3::{Timber, TimberParams, MULTI_OUT, TRIGGER_IN};

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;

#[derive(Clone)]
struct HitSpec {
    beat: f64,
    key: i16,
    vel: f64,
    timbre: Option<f32>,
    choke_after_beats: Option<f64>,
}

#[derive(Clone)]
struct CcSpec {
    beat: f64,
    cc: u8,
    val: f64,
}

#[derive(Clone)]
struct BendSpec {
    beat: f64,
    semitones_norm: f64, // -1.0 .. 1.0 (±2 st)
}

#[derive(Default)]
struct Score {
    hits: Vec<HitSpec>,
    ccs: Vec<CcSpec>,
    bends: Vec<BendSpec>,
}

impl Score {
    fn hit(&mut self, beat: f64, key: i16, vel: f64) {
        self.hits.push(HitSpec {
            beat,
            key,
            vel,
            timbre: None,
            choke_after_beats: None,
        });
    }

    fn hit_pos(&mut self, beat: f64, key: i16, vel: f64, pos: f32) {
        self.hits.push(HitSpec {
            beat,
            key,
            vel,
            timbre: Some(pos),
            choke_after_beats: None,
        });
    }

    fn hit_choke(&mut self, beat: f64, key: i16, vel: f64, dur_beats: f64) {
        self.hits.push(HitSpec {
            beat,
            key,
            vel,
            timbre: None,
            choke_after_beats: Some(dur_beats),
        });
    }

    fn cc4(&mut self, beat: f64, closed: f64) {
        self.ccs.push(CcSpec { beat, cc: 4, val: closed });
    }

    fn bend(&mut self, beat: f64, norm: f64) {
        self.bends.push(BendSpec {
            beat,
            semitones_norm: norm,
        });
    }

    fn to_events(&self, bpm: f64) -> Vec<Event> {
        let spb = 60.0 / bpm;
        let to_frame = |beat: f64| ((beat.max(0.0) * spb) * f64::from(FS)).round() as usize;
        let mut evs = Vec::new();
        for c in &self.ccs {
            evs.push(Event::expression(
                to_frame(c.beat),
                ExpressionEvent::new(ExpressionKind::Cc {
                    cc: c.cc,
                    value: c.val,
                }),
            ));
        }
        for b in &self.bends {
            evs.push(Event::expression(
                to_frame(b.beat),
                ExpressionEvent::new(ExpressionKind::PitchBend(b.semitones_norm)),
            ));
        }
        for (idx, h) in self.hits.iter().enumerate() {
            let f = to_frame(h.beat);
            let note_id = idx as i32 + 1;
            if let Some(pos) = h.timbre {
                evs.push(Event::note_expression(
                    f,
                    NoteRef::id(note_id),
                    NoteExpressionKind::Timbre,
                    pos,
                ));
            }
            evs.push(Event::note(f, NoteEvent::on(h.key, h.vel).with_id(note_id)));
            if let Some(dur) = h.choke_after_beats {
                evs.push(Event::note(
                    to_frame(h.beat + dur),
                    NoteEvent {
                        kind: NoteKind::Choke,
                        key: h.key,
                        channel: 0,
                        velocity: 0.0,
                        note_id,
                        tuning: 0.0,
                    },
                ));
            }
        }
        evs.sort_by_key(|e| e.frame);
        evs
    }
}

fn harness_for_preset(preset_name: &str, overrides: &[(&str, f64)]) -> PluginHarness<Timber> {
    harness_for_preset_on(preset_name, overrides, MULTI_OUT)
}

fn harness_for_preset_on(preset_name: &str, overrides: &[(&str, f64)], layout: Layout) -> PluginHarness<Timber> {
    let defaults = TimberParams::default();
    let presets = Timber::presets(&defaults);
    let preset = presets
        .iter()
        .find(|p| p.name == preset_name)
        .unwrap_or_else(|| panic!("unknown preset {preset_name}"));

    // Map ParamId -> param name using a default table through PluginHarness
    let probe = PluginHarness::<Timber>::builder()
        .sample_rate(FS)
        .block_size(BLOCK)
        .build();
    let table = probe.params();
    let mut b = PluginHarness::<Timber>::builder()
        .sample_rate(FS)
        .block_size(BLOCK)
        .layout(layout);
    for (id, plain) in &preset.values {
        for i in 0..table.count() {
            if let Some(p) = table.by_index(i) {
                if p.meta().id == *id {
                    b = b.set(p.meta().name, *plain);
                    break;
                }
            }
        }
    }
    for &(name, val) in overrides {
        b = b.set(name, val);
    }
    b.build()
}

/// Render `frames` frames block by block, delivering EVERY event (notes, per-note
/// expression, CC, pitch bend, aftertouch) at its frame. (`PluginHarness::run`
/// schedules note events only.) `input`, when given, is fed to the Trigger sidechain.
fn render(h: &mut PluginHarness<Timber>, frames: usize, evs: &[Event], input: Option<&[f32]>) -> Vec<Vec<f32>> {
    let mut out = vec![Vec::with_capacity(frames + BLOCK), Vec::with_capacity(frames + BLOCK)];
    let mut next = 0usize;
    let mut start = 0usize;
    while start < frames {
        let mut block_evs = Vec::new();
        while next < evs.len() && evs[next].frame < start + BLOCK {
            let mut e = evs[next];
            e.frame = e.frame.saturating_sub(start);
            block_evs.push(e);
            next += 1;
        }
        if let Some(src) = input {
            for c in 0..2 {
                let buf = h.aux_mut(0, c);
                for (i, s) in buf.iter_mut().enumerate() {
                    *s = src.get(start + i).copied().unwrap_or(0.0);
                }
            }
        }
        h.process(&block_evs);
        let n = BLOCK.min(frames - start);
        out[0].extend_from_slice(&h.outputs()[0][..n]);
        out[1].extend_from_slice(&h.outputs()[1][..n]);
        start += BLOCK;
    }
    out
}

fn normalize_and_write(path: &PathBuf, out: &[Vec<f32>], target_peak_db: f32) -> (f32, f32) {
    let raw_peak = out[0]
        .iter()
        .chain(&out[1])
        .fold(0.0f32, |m, &s| m.max(s.abs()));
    let target_amp = 10.0f32.powf(target_peak_db / 20.0);
    let gain = if raw_peak > 1e-6 {
        (target_amp / raw_peak).min(3.5)
    } else {
        1.0
    };
    let left: Vec<f32> = out[0].iter().map(|&s| (s * gain).clamp(-0.999, 0.999)).collect();
    let right: Vec<f32> = out[1].iter().map(|&s| (s * gain).clamp(-0.999, 0.999)).collect();

    let peak_db = 20.0 * (raw_peak * gain).max(1e-9).log10();
    let rms = ((left.iter().zip(&right).map(|(l, r)| 0.5 * (l * l + r * r)).sum::<f32>())
        / left.len().max(1) as f32)
        .sqrt();
    let rms_db = 20.0 * rms.max(1e-9).log10();

    let mut file = File::create(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    stave_wav::write(&mut file, FS as u32, stave_wav::Sample::I24, &[&left, &right]).unwrap();
    (peak_db, rms_db)
}

/// 1. Studio Maple Neo-Soul / Funk Pocket Groove (98 BPM, 4 bars + tail)
fn loop_studio_maple_pocket() -> (PluginHarness<Timber>, f64, f64, Score) {
    let h = harness_for_preset("STUDIO MAPLE", &[]);
    let bpm = 98.0;
    let mut s = Score::default();
    let swing = 0.04; // subtle 16th pocket layback
    for bar in 0..4 {
        let b0 = bar as f64 * 4.0;
        if bar == 0 {
            s.hit(b0, 49, 0.84); // Opening crash
        }
        // Kick pattern
        s.hit_pos(b0 + 0.0, 36, 0.94, 0.10);
        s.hit_pos(b0 + 0.75 + swing, 36, 0.58, 0.22);
        s.hit_pos(b0 + 2.5, 36, 0.86, 0.14);
        if bar % 2 == 1 {
            s.hit_pos(b0 + 3.25 + swing, 36, 0.68, 0.20);
        }

        // Backbeat rimshot + ghost head/buzz notes
        s.hit_pos(b0 + 1.0, 40, 0.92, 0.35);
        s.hit_pos(b0 + 1.75 + swing, 38, 0.22, 0.58);
        s.hit_pos(b0 + 2.25 + swing, 65, 0.26, 0.65); // buzz ghost
        s.hit_pos(b0 + 3.0, 38, 0.90, 0.20);
        if bar < 3 {
            s.hit_pos(b0 + 3.75 + swing, 38, 0.28, 0.52);
        }

        // 16th hi-hats with open bark on 3.5 -> CC4 foot close on 3.75
        for step in 0..16 {
            if bar == 3 && step >= 11 {
                continue; // Make room for bar-4 tom fill!
            }
            let off = if step % 2 == 1 { swing } else { 0.0 };
            let t = b0 + step as f64 * 0.25 + off;
            if step == 14 {
                s.cc4(t - 0.01, 0.12);
                s.hit(t, 46, 0.78); // Open hat bark
            } else {
                if step == 15 {
                    s.cc4(t - 0.01, 0.94); // Foot choke
                }
                let v = match step % 4 {
                    0 => 0.76,
                    2 => 0.58,
                    _ => 0.34,
                };
                let key = if step % 4 == 0 { 64 } else { 42 }; // Shank accent on downbeats
                s.hit(t, key, v);
            }
        }
    }
    // Bar-4 descending rack -> floor tom fill!
    s.hit_pos(14.75 + swing, 48, 0.80, 0.18);
    s.hit_pos(15.00, 48, 0.88, 0.25);
    s.hit_pos(15.25 + swing, 45, 0.86, 0.20);
    s.hit_pos(15.50, 41, 0.92, 0.15);
    s.hit_pos(15.75 + swing, 41, 0.96, 0.22);
    // Final downbeat crash + kick
    s.hit(16.0, 49, 0.90);
    s.hit(16.0, 36, 0.95);
    (h, bpm, 19.0, s)
}

/// 2. Dry Tight Booth Breakbeat (164 BPM, 4 bars + tail)
fn loop_dry_tight_breakbeat() -> (PluginHarness<Timber>, f64, f64, Score) {
    let h = harness_for_preset("DRY TIGHT BOOTH", &[]);
    let bpm = 164.0;
    let mut s = Score::default();
    for bar in 0..4 {
        let b0 = bar as f64 * 4.0;
        // Classic syncopated Amen/Jungle kick & snare skeleton
        s.hit(b0 + 0.0, 36, 0.95);
        s.hit(b0 + 0.5, 36, 0.78);
        s.hit(b0 + 1.0, 40, 0.94); // Rimshot crack
        s.hit_pos(b0 + 1.75, 38, 0.34, 0.55);
        s.hit_pos(b0 + 2.25, 38, 0.30, 0.62);
        s.hit(b0 + 2.5, 36, 0.88);
        if bar % 2 == 0 {
            s.hit(b0 + 3.0, 38, 0.92);
            s.hit(b0 + 3.75, 37, 0.62); // Sidestick accent
        } else {
            s.hit(b0 + 3.25, 40, 0.93);
            s.hit_pos(b0 + 3.5, 65, 0.42, 0.50);
            s.hit_pos(b0 + 3.75, 38, 0.54, 0.35);
        }
        // Fast ride + tight hat alternating 8ths
        for e in 0..8 {
            let t = b0 + e as f64 * 0.5;
            if bar >= 2 {
                let key = if e % 2 == 0 { 51 } else { 53 }; // Ride bow / bell
                s.hit(t, key, if e % 2 == 0 { 0.68 } else { 0.76 });
            } else {
                s.hit(t, 60, if e % 2 == 0 { 0.72 } else { 0.48 });
            }
        }
    }
    (h, bpm, 17.5, s)
}

/// 3. Analogue 808 Sub Bounce (132 BPM, 4 bars + tail)
fn loop_analogue_808_bounce() -> (PluginHarness<Timber>, f64, f64, Score) {
    let h = harness_for_preset("ANALOGUE 808", &[("kick decay", 2.1)]);
    let bpm = 132.0;
    let mut s = Score::default();
    for bar in 0..4 {
        let b0 = bar as f64 * 4.0;
        // Booming 808 Bridged-T kicks with bar-4 pitch-bend glide
        s.bend(b0, 0.0);
        s.hit(b0 + 0.0, 36, 0.98);
        s.hit(b0 + 1.5, 36, 0.86);
        if bar % 2 == 1 {
            s.bend(b0 + 2.75, 0.75); // Pitch-bent high 808 pop
            s.hit(b0 + 2.75, 36, 0.82);
            s.bend(b0 + 3.25, -0.5);
            s.hit(b0 + 3.5, 36, 0.90);
        } else {
            s.hit(b0 + 2.75, 36, 0.84);
        }

        // Half-time 808 clap + snappy snare layer on beat 3 (beat 2.0)
        s.hit(b0 + 2.0, 39, 0.94);
        s.hit(b0 + 2.0, 38, 0.76);

        // 808 cowbell/rim syncopation & electronic low/mid conga-toms
        s.hit(b0 + 0.75, 37, 0.64);
        s.hit(b0 + 3.25, 45, 0.72);
        if bar == 3 {
            s.hit(b0 + 3.75, 41, 0.84);
        }

        // Crisp 6-oscillator CMOS hats with triplet ratchet roll on beat 4
        for step in 0..6 {
            s.hit(b0 + step as f64 * 0.5, 42, if step % 2 == 0 { 0.74 } else { 0.52 });
        }
        if bar % 2 == 1 {
            // 24th-note hi-hat trap roll across beat 3.0..3.5 + open hat on 3.5
            for r in 0..4 {
                s.hit(b0 + 3.0 + r as f64 * (0.5 / 4.0), 42, 0.42 + 0.12 * r as f64);
            }
            s.hit(b0 + 3.5, 46, 0.80);
        } else {
            s.hit(b0 + 3.0, 42, 0.72);
            s.hit(b0 + 3.5, 46, 0.74);
        }
    }
    (h, bpm, 18.0, s)
}

/// 4. Driven 909 Warehouse Techno (136 BPM, 4 bars + tail)
fn loop_driven_909_techno() -> (PluginHarness<Timber>, f64, f64, Score) {
    let h = harness_for_preset("DRIVEN 909", &[]);
    let bpm = 136.0;
    let mut s = Score::default();
    for bar in 0..4 {
        let b0 = bar as f64 * 4.0;
        for beat in 0..4 {
            let t = b0 + beat as f64;
            // Four-on-the-floor driven kick
            s.hit(t, 36, 0.96);
            // Offbeat open 909 hat
            s.cc4(t + 0.48, 0.15);
            s.hit(t + 0.5, 46, 0.86);
            // Closed 16ths around the offbeat with dynamic CC4 sweep
            let closed_amt = 0.95 - 0.18 * bar as f64;
            s.cc4(t + 0.24, closed_amt);
            s.hit(t + 0.25, 42, 0.46);
            s.hit(t + 0.75, 42, 0.54);
        }
        // Clap + snare on 2 and 4
        s.hit(b0 + 1.0, 39, 0.88);
        s.hit(b0 + 3.0, 39, 0.90);
        s.hit(b0 + 3.0, 38, 0.78);
        // Syncopated 16th ghost snare & toms
        s.hit(b0 + 1.75, 38, 0.52);
        s.hit(b0 + 2.75, 45, 0.68);
        if bar >= 2 {
            for e in 0..8 {
                s.hit(b0 + e as f64 * 0.5, 51, if e % 2 == 1 { 0.74 } else { 0.50 });
            }
        }
        if bar == 3 {
            s.hit(b0 + 3.5, 38, 0.84);
            s.hit(b0 + 3.75, 38, 0.94);
        }
    }
    (h, bpm, 17.5, s)
}

/// 5. Big Rock Room Bonham Groove (88 BPM, 4 bars + tail)
fn loop_big_rock_room() -> (PluginHarness<Timber>, f64, f64, Score) {
    let h = harness_for_preset("BIG ROCK ROOM", &[]);
    let bpm = 88.0;
    let mut s = Score::default();
    for bar in 0..4 {
        let b0 = bar as f64 * 4.0;
        if bar == 0 || bar == 2 {
            s.hit_choke(b0, 49, 0.92, if bar == 2 { 1.9 } else { 8.0 });
        }
        // Heavy levee-style double kick + thunderous room snare
        s.hit(b0 + 0.0, 36, 0.98);
        s.hit(b0 + 0.25, 36, 0.76);
        s.hit_pos(b0 + 1.0, 40, 0.96, 0.42);
        s.hit(b0 + 2.0, 36, 0.84);
        s.hit(b0 + 2.5, 36, 0.94);
        s.hit_pos(b0 + 3.0, 40, 0.98, 0.45);
        if bar < 3 {
            // Sloshy half-open quarter-note hats
            for q in 0..4 {
                s.hit(b0 + q as f64, 62, if q % 2 == 0 { 0.86 } else { 0.74 });
            }
        } else {
            // Bar 4 massive triplet Bonham tom + kick fill!
            s.hit(b0 + 0.0, 62, 0.88);
            s.hit(b0 + 1.0, 62, 0.82);
            let trip = 1.0 / 3.0;
            s.hit(b0 + 2.0, 48, 0.90);
            s.hit(b0 + 2.0 + trip, 48, 0.84);
            s.hit(b0 + 2.0 + 2.0 * trip, 36, 0.96);
            s.hit(b0 + 3.0, 45, 0.92);
            s.hit(b0 + 3.0 + trip, 41, 0.94);
            s.hit(b0 + 3.0 + 2.0 * trip, 36, 0.98);
        }
    }
    s.hit(16.0, 49, 0.96);
    s.hit(16.0, 36, 1.0);
    (h, bpm, 20.0, s)
}

/// 6. Jazz Open Kit Spang-a-Lang Swing (124 BPM, 4 bars + tail)
fn loop_jazz_open_swing() -> (PluginHarness<Timber>, f64, f64, Score) {
    let h = harness_for_preset("JAZZ OPEN KIT", &[]);
    let bpm = 124.0;
    let mut s = Score::default();
    let sw = 2.0 / 3.0; // Triplet swing
    for bar in 0..4 {
        let b0 = bar as f64 * 4.0;
        // Ride cymbal: 1, 2, 2-let, 3, 4, 4-let
        s.hit_pos(b0 + 0.0, 51, 0.76, 0.25);
        s.hit_pos(b0 + 1.0, 51, 0.82, 0.15);
        s.hit_pos(b0 + 1.0 + sw, 51, 0.64, 0.42);
        s.hit_pos(b0 + 2.0, 53, 0.78, 0.05); // Bell accent on 3
        s.hit_pos(b0 + 3.0, 51, 0.84, 0.18);
        s.hit_pos(b0 + 3.0 + sw, 51, 0.66, 0.40);

        // Hi-hat CC4 foot-chick on 2 & 4
        s.cc4(b0 + 0.5, 0.10);
        s.cc4(b0 + 1.0, 1.0);
        s.cc4(b0 + 2.5, 0.10);
        s.cc4(b0 + 3.0, 1.0);

        // Feathering bass drum & conversational snare/tom comping
        for q in 0..4 {
            s.hit(b0 + q as f64, 36, 0.34);
        }
        if bar % 2 == 0 {
            s.hit_pos(b0 + 1.0 + sw, 65, 0.44, 0.55); // Snare buzz comp
            s.hit_pos(b0 + 3.0 + sw, 37, 0.58, 0.35); // Cross-stick
        } else {
            s.hit_pos(b0 + 0.0 + sw, 38, 0.52, 0.45);
            s.hit_pos(b0 + 2.0 + sw, 48, 0.68, 0.22); // High-tuned bop tom
            s.hit_pos(b0 + 3.0, 41, 0.72, 0.25); // Singing floor tom
        }
    }
    (h, bpm, 19.0, s)
}

/// 7. Electro-Acoustic Hybrid Groove (114 BPM, 4 bars + tail)
fn loop_electro_acoustic() -> (PluginHarness<Timber>, f64, f64, Score) {
    let h = harness_for_preset("ELECTRO-ACOUSTIC", &[]);
    let bpm = 114.0;
    let mut s = Score::default();
    for bar in 0..4 {
        let b0 = bar as f64 * 4.0;
        s.hit(b0 + 0.0, 36, 0.94);
        s.hit(b0 + 1.0, 39, 0.86); // Clap on 2
        s.hit(b0 + 1.75, 36, 0.78);
        s.hit(b0 + 2.25, 45, 0.72);
        s.hit(b0 + 2.5, 36, 0.88);
        s.hit_pos(b0 + 3.0, 40, 0.94, 0.38); // Acoustic+circuit rimshot on 4
        s.hit(b0 + 3.5, 37, 0.68);
        for step in 0..8 {
            let t = b0 + step as f64 * 0.5;
            // Smoothly modulate hi-hat pedal openness across the bar
            let closed = 0.95 - 0.75 * ((step as f64 / 7.0) * core::f64::consts::PI).sin();
            s.cc4(t - 0.01, closed);
            s.hit(t, 42, 0.64 + 0.16 * ((step + 1) % 2) as f64);
        }
    }
    (h, bpm, 18.0, s)
}

/// 8. Four-Bar A/B/C/D Showcase:
///    Bar 1: Pure White-Box Physics (circuit=0, punch=0, neural=0, room=0)
///    Bar 2: + Gray-Box Wiener-Hammerstein & Studio Mics
///    Bar 3: + Black-Box MLE Neural Transients (full studio acoustic engine)
///    Bar 4: + White-Box Analogue Circuit Morph (circuit=0.88)
fn render_modeling_tiers_showcase(path: &PathBuf) -> (f32, f32) {
    let bpm = 105.0;
    let spb = 60.0 / bpm;
    let bar_frames = (4.0 * spb * f64::from(FS)).round() as usize;

    let mut one_bar = Score::default();
    one_bar.hit(0.0, 36, 0.94);
    one_bar.hit(0.0, 42, 0.74);
    one_bar.hit(0.5, 42, 0.54);
    one_bar.hit_pos(1.0, 40, 0.92, 0.35);
    one_bar.hit(1.0, 42, 0.72);
    one_bar.hit(1.5, 46, 0.76);
    one_bar.hit_pos(1.75, 38, 0.28, 0.55);
    one_bar.hit(2.0, 42, 0.78);
    one_bar.hit(2.5, 36, 0.88);
    one_bar.hit(2.5, 42, 0.54);
    one_bar.hit(3.0, 38, 0.92);
    one_bar.hit(3.0, 39, 0.70);
    one_bar.hit(3.5, 48, 0.82);
    one_bar.hit(3.75, 41, 0.88);
    let evs = one_bar.to_events(bpm);

    let tiers: &[&[(&str, f64)]] = &[
        // Bar 1: White-Box Physics alone
        &[("circuit", 0.0), ("punch", 0.0), ("neural", 0.0), ("room", 0.0), ("overhead", 0.20), ("bleed", 0.0)],
        // Bar 2: White-Box + Gray-Box Wiener-Hammerstein + Studio Mics
        &[("circuit", 0.0), ("punch", 1.35), ("neural", 0.0), ("room", 0.28), ("overhead", 0.50), ("bleed", 0.38)],
        // Bar 3: White-Box + Gray-Box + Black-Box MLE Neural Residual
        &[("circuit", 0.12), ("punch", 1.35), ("neural", 1.30), ("room", 0.28), ("overhead", 0.50), ("bleed", 0.38)],
        // Bar 4: White-Box Analogue Circuit Machine + Gray + Black Hybrid
        &[("circuit", 0.90), ("punch", 1.35), ("neural", 0.85), ("room", 0.12), ("overhead", 0.25), ("bleed", 0.08)],
    ];

    let mut full_l = Vec::with_capacity(bar_frames * 4 + 48_000);
    let mut full_r = Vec::with_capacity(bar_frames * 4 + 48_000);
    for (idx, cfg) in tiers.iter().enumerate() {
        let mut h = harness_for_preset("STUDIO MAPLE", cfg);
        let dur = if idx == 3 { bar_frames + 48_000 } else { bar_frames };
        let out = render(&mut h, dur, &evs, None);
        full_l.extend_from_slice(&out[0]);
        full_r.extend_from_slice(&out[1]);
    }
    normalize_and_write(path, &[full_l, full_r], -1.0)
}

type LoopCase = (PluginHarness<Timber>, f64, f64, Score);

fn concat(parts: Vec<Vec<Vec<f32>>>) -> Vec<Vec<f32>> {
    let mut l = Vec::new();
    let mut r = Vec::new();
    for p in parts {
        l.extend_from_slice(&p[0]);
        r.extend_from_slice(&p[1]);
    }
    vec![l, r]
}

fn bars(bpm: f64, n: f64) -> usize {
    (n * 4.0 * 60.0 / bpm * f64::from(FS)).round() as usize
}

type Render = (f32, f32, f32);
type TourStop = (&'static str, f64, f64, &'static [(&'static str, f64)]);
type RenderFn = fn(&PathBuf) -> Render;

/// Render 09: Built-in groove engine tour: no MIDI at all, PLAY on. Pocket (Studio Maple),
/// Rock (Big Rock Room in the concrete chamber), Jazz (Jazz Open Kit, swung),
/// Break (Dry Tight Booth): 4 bars each at each style's own tempo, bar-4 fills.
fn render_groove_tour(path: &PathBuf) -> Render {
    let tour: [TourStop; 4] = [
        ("STUDIO MAPLE", 0.0, 96.0, &[("swing", 0.18), ("feel", 0.7)]),
        ("BIG ROCK ROOM", 4.0, 94.0, &[("feel", 0.6)]),
        ("JAZZ OPEN KIT", 5.0, 124.0, &[("swing", 0.75), ("feel", 0.8)]),
        ("DRY TIGHT BOOTH", 1.0, 162.0, &[("swing", 0.05)]),
    ];
    let mut parts = Vec::new();
    for (preset, style, bpm, extra) in tour {
        let mut set: Vec<(&str, f64)> = vec![("groove", style), ("play", 1.0)];
        set.extend_from_slice(extra);
        let mut h = harness_for_preset(preset, &set);
        parts.push(render(&mut h, bars(bpm, 4.0), &[], None));
    }
    let out = concat(parts);
    let secs = out[0].len() as f32 / FS;
    let (pk, rms) = normalize_and_write(path, &out, -1.0);
    (secs, pk, rms)
}

/// Render 10: Pressure physics: a held snare under rising per-note MPE pressure (bounce rate
/// accelerates into a press roll), then a crash swell under channel aftertouch.
fn render_pressure_rolls(path: &PathBuf) -> Render {
    let mut h = harness_for_preset("STUDIO MAPLE", &[("room", 0.35)]);
    let mut evs = vec![Event::note(0, NoteEvent::on(38, 0.75).with_id(1))];
    for i in 0..60 {
        let t = i as f64 / 60.0;
        let p = if t < 0.7 { 0.15 + 0.8 * (t / 0.7) } else { 0.95 - 0.65 * ((t - 0.7) / 0.3) };
        let f = (t * 3.0 * f64::from(FS)) as usize;
        evs.push(Event::note_expression(f.max(1), NoteRef::id(1), NoteExpressionKind::Pressure, p as f32));
    }
    let off = (3.0 * FS) as usize;
    evs.push(Event::note(off, NoteEvent::off(38, 0.0).with_id(1)));
    let c0 = (3.5 * FS) as usize;
    evs.push(Event::note(c0, NoteEvent::on(49, 0.35).with_id(2)));
    for i in 0..70 {
        let t = i as f64 / 70.0;
        let p = 0.12 + 0.6 * (core::f64::consts::PI * t).sin();
        let f = c0 + 1 + (t * 3.0 * f64::from(FS)) as usize;
        evs.push(Event::expression(f, ExpressionEvent::new(ExpressionKind::Pressure(p))));
    }
    evs.push(Event::expression(c0 + (3.05 * FS) as usize, ExpressionEvent::new(ExpressionKind::Pressure(0.0))));
    evs.push(Event::note(c0 + (3.1 * FS) as usize, NoteEvent::off(49, 0.0).with_id(2)));
    evs.sort_by_key(|e| e.frame);
    let out = render(&mut h, (9.0 * FS) as usize, &evs, None);
    let (pk, rms) = normalize_and_write(path, &out, -1.0);
    (9.0, pk, rms)
}

/// A 2-bar rock beat used by the A/B renders.
fn rock_beat() -> Score {
    let mut s = Score::default();
    for bar in 0..2 {
        let b0 = bar as f64 * 4.0;
        for q in 0..8 {
            s.hit(b0 + q as f64 * 0.5, 42, if q % 2 == 0 { 0.8 } else { 0.55 });
        }
        s.hit(b0, 36, 0.95);
        s.hit(b0 + 1.5, 36, 0.8);
        s.hit(b0 + 2.0, 36, 0.9);
        s.hit_pos(b0 + 1.0, 40, 0.95, 0.4);
        s.hit_pos(b0 + 3.0, 40, 0.95, 0.4);
    }
    s.hit(7.0, 48, 0.85);
    s.hit(7.33, 45, 0.88);
    s.hit(7.66, 41, 0.92);
    s
}

/// Render 11: Room A/B: the same beat in the concrete chamber, room-heavy mix
/// (close 60%, room 130%), smash 0% then 90%.
fn render_smash_ab(path: &PathBuf) -> Render {
    let bpm = 92.0;
    let evs = rock_beat().to_events(bpm);
    let mut parts = Vec::new();
    for smash in [0.0, 0.9] {
        let mut h = harness_for_preset("BIG ROCK ROOM", &[("smash", smash), ("space", 2.0), ("room", 1.3), ("close", 0.6)]);
        parts.push(render(&mut h, bars(bpm, 2.0), &evs, None));
    }
    let out = concat(parts);
    let secs = out[0].len() as f32 / FS;
    let (pk, rms) = normalize_and_write(path, &out, -1.0);
    (secs, pk, rms)
}

/// Render 12: Sympathy A/B: kick + toms with the high tom tuned onto the snare, sympathy 0%
/// then 100%. The snare is never played: any wire buzz is sympathetic.
fn render_sympathy_ab(path: &PathBuf) -> Render {
    let bpm = 100.0;
    let mut s = Score::default();
    for bar in 0..2 {
        let b0 = bar as f64 * 4.0;
        s.hit(b0, 36, 0.95);
        s.hit(b0 + 1.0, 48, 0.9);
        s.hit(b0 + 1.5, 48, 0.8);
        s.hit(b0 + 2.0, 36, 0.9);
        s.hit(b0 + 2.5, 45, 0.9);
        s.hit(b0 + 3.0, 41, 0.95);
    }
    let evs = s.to_events(bpm);
    let mut parts = Vec::new();
    for sym in [0.0, 1.0] {
        let mut h = harness_for_preset(
            "STUDIO MAPLE",
            &[("sympathy", sym), ("bleed", 0.0), ("room", 0.15), ("tomhi tune", 0.7), ("snare snap", 0.85)],
        );
        parts.push(render(&mut h, bars(bpm, 2.0), &evs, None));
    }
    let out = concat(parts);
    let secs = out[0].len() as f32 / FS;
    let (pk, rms) = normalize_and_write(path, &out, -1.0);
    (secs, pk, rms)
}

/// Render 13: Tracker: loop 02's dry breakbeat (rendered in memory) fed into the Trigger
/// sidechain of a second Timber loaded with Big Rock Room. Output is ONLY the
/// resynthesised kit.
fn render_tracker_resynth(path: &PathBuf) -> Render {
    let (mut src_h, bpm, beats, score) = loop_dry_tight_breakbeat();
    let frames = ((beats * (60.0 / bpm)) * f64::from(FS)).round() as usize;
    let src = render(&mut src_h, frames, &score.to_events(bpm), None);
    let mono: Vec<f32> = src[0].iter().zip(&src[1]).map(|(l, r)| 0.5 * (l + r)).collect();
    let mut h = harness_for_preset_on("BIG ROCK ROOM", &[("tracker", 0.8)], TRIGGER_IN);
    let out = render(&mut h, frames, &[], Some(&mono));
    let (pk, rms) = normalize_and_write(path, &out, -1.0);
    (frames as f32 / FS, pk, rms)
}

fn main() {
    let out_dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/Users/ryanbahan/Music/Bitdepth/Timber Auditions"));
    fs::create_dir_all(&out_dir).expect("create output directory");

    let loops: Vec<(&str, LoopCase)> = vec![
        ("01_studio_maple_pocket_groove_98bpm.wav", loop_studio_maple_pocket()),
        ("02_dry_tight_booth_breakbeat_164bpm.wav", loop_dry_tight_breakbeat()),
        ("03_analogue_808_sub_bounce_132bpm.wav", loop_analogue_808_bounce()),
        ("04_driven_909_warehouse_techno_136bpm.wav", loop_driven_909_techno()),
        ("05_big_rock_room_bonham_88bpm.wav", loop_big_rock_room()),
        ("06_jazz_open_ride_swing_124bpm.wav", loop_jazz_open_swing()),
        ("07_electro_acoustic_hybrid_114bpm.wav", loop_electro_acoustic()),
    ];

    for (filename, (mut h, bpm, total_beats, score)) in loops {
        let evs = score.to_events(bpm);
        let frames = ((total_beats * (60.0 / bpm)) * f64::from(FS)).round() as usize;
        let out = render(&mut h, frames, &evs, None);
        let path = out_dir.join(filename);
        let (pk_db, rms_db) = normalize_and_write(&path, &out, -1.0);
        println!(
            "{filename:46} | {:5.2}s | peak {:6.2} dBFS | RMS {:6.2} dBFS",
            frames as f32 / FS,
            pk_db,
            rms_db
        );
    }

    let ab_path = out_dir.join("08_modeling_tiers_ab_showcase_105bpm.wav");
    let (pk_db, rms_db) = render_modeling_tiers_showcase(&ab_path);
    println!(
        "{:46} | {:5.2}s | peak {:6.2} dBFS | RMS {:6.2} dBFS",
        "08_modeling_tiers_ab_showcase_105bpm.wav",
        (4.0 * 4.0 * (60.0 / 105.0) + 1.0),
        pk_db,
        rms_db
    );
    let v2: [(&str, RenderFn); 5] = [
        ("09_v2_groove_engine_tour_no_midi.wav", render_groove_tour),
        ("10_v2_mpe_press_roll_and_cymbal_swell.wav", render_pressure_rolls),
        ("11_v2_chamber_room_smash_ab.wav", render_smash_ab),
        ("12_v2_sympathetic_snare_ab.wav", render_sympathy_ab),
        ("13_v2_tracker_breakbeat_to_rock_kit.wav", render_tracker_resynth),
    ];
    for (filename, f) in v2 {
        let (secs, pk_db, rms_db) = f(&out_dir.join(filename));
        println!("{filename:46} | {secs:5.2}s | peak {pk_db:6.2} dBFS | RMS {rms_db:6.2} dBFS");
    }
    println!("Rendered 13 stereo 48 kHz 24-bit WAV files to {}", out_dir.display());
}
