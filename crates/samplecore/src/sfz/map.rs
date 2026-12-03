//! Regions to an [`Instrument`]: every opcode read against the supported
//! subset (docs/sampler/design.md §1), anything else refused by name;
//! regions grouped into round-robin slots; samples loaded once each.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::parse::{Opcode, Parsed, Region};
use super::{LoadedSample, SfzError};
use crate::envelope::Ahdsr;
use crate::instrument::{Amp, ArticulationSpec, FilterKind, Instrument, Layering, Loop, Off, Slot, Trigger, Zone, ZoneFilter};
use crate::velocity::{VelCurve, VelXfade};
use crate::{RrMode, Sample};

/// Opcodes that change nothing a player hears (labels and hints for
/// editors): accepted and ignored.
fn inert(name: &str) -> bool {
    name.starts_with("hint_") || name.ends_with("_label") || name == "sw_label"
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LoopMode {
    NoLoop,
    OneShot,
    Continuous,
    Sustain,
}

/// One region, read.
#[derive(Clone, Debug)]
pub struct Spec {
    pub sample: PathBuf,
    keys: (u8, u8),
    root: f32,
    keytrack: f32,
    tune: f32,
    vel: (u8, u8),
    curve: Vec<(f32, f32)>,
    veltrack: f32,
    xfin: (u8, u8),
    xfout: (u8, u8),
    xf_power: bool,
    seq_length: u32,
    seq_position: u32,
    rand: (f32, f32),
    trigger: Trigger,
    loop_mode: Option<LoopMode>,
    loop_start: Option<u32>,
    loop_end: Option<u32>,
    loop_xfade_s: f32,
    offset: u32,
    end: Option<u32>,
    gain: f32,
    pan: f32,
    amp: Ahdsr,
    fil_type: FilterKind,
    cutoff: Option<f32>,
    resonance: f32,
    fil_keytrack: f32,
    fil_keycenter: f32,
    fil_veltrack: f32,
    fileg: Ahdsr,
    fileg_depth: f32,
    group: u32,
    off_by: u32,
    off_mode: Off,
    bus: u8,
    norepeat: bool,
}

impl Spec {
    fn new() -> Self {
        Self {
            sample: PathBuf::new(),
            keys: (0, 127),
            root: 60.0,
            keytrack: 100.0,
            tune: 0.0,
            vel: (1, 127),
            curve: Vec::new(),
            veltrack: 1.0,
            xfin: (0, 0),
            xfout: (127, 127),
            xf_power: true,
            seq_length: 1,
            seq_position: 1,
            rand: (0.0, 1.0),
            trigger: Trigger::Attack,
            loop_mode: None,
            loop_start: None,
            loop_end: None,
            loop_xfade_s: 0.0,
            offset: 0,
            end: None,
            gain: 1.0,
            pan: 0.0,
            amp: Ahdsr::SFZ,
            fil_type: FilterKind::Lowpass2,
            cutoff: None,
            resonance: 0.0,
            fil_keytrack: 0.0,
            fil_keycenter: 60.0,
            fil_veltrack: 0.0,
            fileg: Ahdsr { sustain: 0.0, ..Ahdsr::SFZ },
            fileg_depth: 0.0,
            group: 0,
            off_by: 0,
            off_mode: Off::Fade(0.006),
            bus: 0,
            norepeat: false,
        }
    }
}

/// A MIDI key: a number, or a note name (`c4` = 60, `c#4`, `db4`).
pub fn key(value: &str, offset: i32) -> Result<u8, String> {
    let v = value.trim();
    let n = if let Ok(n) = v.parse::<i32>() {
        n
    } else {
        let b = v.to_ascii_lowercase();
        let mut chars = b.chars();
        let base = match chars.next() {
            Some('c') => 0,
            Some('d') => 2,
            Some('e') => 4,
            Some('f') => 5,
            Some('g') => 7,
            Some('a') => 9,
            Some('b') => 11,
            _ => return Err(format!("'{value}' is not a key")),
        };
        let rest: String = chars.collect();
        let (acc, oct) = if let Some(r) = rest.strip_prefix('#') {
            (1, r)
        } else if let Some(r) = rest.strip_prefix('b') {
            (-1, r)
        } else {
            (0, rest.as_str())
        };
        let oct: i32 = oct.parse().map_err(|_| format!("'{value}' is not a key"))?;
        (oct + 1) * 12 + base + acc
    };
    let n = n + offset;
    if (0..=127).contains(&n) {
        Ok(n as u8)
    } else {
        Err(format!("key {n} outside 0..=127"))
    }
}

fn num(op: &Opcode, lo: f32, hi: f32) -> Result<f32, String> {
    let v: f32 = op.value.trim().parse().map_err(|_| format!("'{}' is not a number", op.value))?;
    if v.is_finite() && (lo..=hi).contains(&v) {
        Ok(v)
    } else {
        Err(format!("{v} outside {lo}..={hi}"))
    }
}

fn int(op: &Opcode, lo: i64, hi: i64) -> Result<i64, String> {
    let v: i64 = op.value.trim().parse().map_err(|_| format!("'{}' is not an integer", op.value))?;
    if (lo..=hi).contains(&v) {
        Ok(v)
    } else {
        Err(format!("{v} outside {lo}..={hi}"))
    }
}

fn read_region(r: &Region, offset: i32, default_path: &str) -> Result<Spec, Vec<SfzError>> {
    let mut s = Spec::new();
    let mut errors = Vec::new();
    let mut seen: BTreeMap<&str, &Opcode> = BTreeMap::new();
    for op in &r.opcodes {
        seen.insert(op.name.as_str(), op);
    }
    for (&name, &op) in &seen {
        let res: Result<(), String> = (|| {
            match name {
                "sample" => {
                    let v = op.value.replace('\\', "/");
                    if v.starts_with('*') {
                        return Err("generated samples (*sine, *noise…) are not supported".into());
                    }
                    s.sample = PathBuf::from(format!("{default_path}{v}"));
                }
                "key" => {
                    let k = key(&op.value, offset)?;
                    s.keys = (k, k);
                    s.root = f32::from(k);
                }
                "lokey" => s.keys.0 = key(&op.value, offset)?,
                "hikey" => s.keys.1 = key(&op.value, offset)?,
                "pitch_keycenter" => s.root = f32::from(key(&op.value, offset)?),
                "pitch_keytrack" => s.keytrack = num(op, -1200.0, 1200.0)?,
                "tune" => s.tune += num(op, -9600.0, 9600.0)?,
                "transpose" => s.tune += 100.0 * int(op, -127, 127)? as f32,
                "lovel" => s.vel.0 = int(op, 0, 127)? as u8,
                "hivel" => s.vel.1 = int(op, 0, 127)? as u8,
                "amp_veltrack" => s.veltrack = num(op, -100.0, 100.0)? / 100.0,
                "xfin_lovel" => s.xfin.0 = int(op, 0, 127)? as u8,
                "xfin_hivel" => s.xfin.1 = int(op, 0, 127)? as u8,
                "xfout_lovel" => s.xfout.0 = int(op, 0, 127)? as u8,
                "xfout_hivel" => s.xfout.1 = int(op, 0, 127)? as u8,
                "xf_velcurve" => {
                    s.xf_power = match op.value.as_str() {
                        "power" => true,
                        "gain" => false,
                        v => return Err(format!("xf_velcurve '{v}' (gain or power)")),
                    }
                }
                "seq_length" => s.seq_length = int(op, 1, 100)? as u32,
                "seq_position" => s.seq_position = int(op, 1, 100)? as u32,
                "lorand" => s.rand.0 = num(op, 0.0, 1.0)?,
                "hirand" => s.rand.1 = num(op, 0.0, 1.0)?,
                "trigger" => {
                    s.trigger = match op.value.as_str() {
                        "attack" => Trigger::Attack,
                        "release" => Trigger::Release { decay_db: match s.trigger { Trigger::Release { decay_db } => decay_db, _ => 0.0 } },
                        v => return Err(format!("trigger={v} is not supported (attack or release)")),
                    }
                }
                "rt_decay" => {}
                "loop_mode" | "loopmode" => {
                    s.loop_mode = Some(match op.value.as_str() {
                        "no_loop" => LoopMode::NoLoop,
                        "one_shot" => LoopMode::OneShot,
                        "loop_continuous" => LoopMode::Continuous,
                        "loop_sustain" => LoopMode::Sustain,
                        v => return Err(format!("loop_mode={v}")),
                    })
                }
                "loop_start" | "loopstart" => s.loop_start = Some(int(op, 0, u32::MAX as i64)? as u32),
                "loop_end" | "loopend" => s.loop_end = Some(int(op, 0, u32::MAX as i64)? as u32),
                "loop_crossfade" => s.loop_xfade_s = num(op, 0.0, 10.0)?,
                "loop_type" | "looptype" => {
                    if op.value != "forward" {
                        return Err(format!("loop_type={} (only forward loops)", op.value));
                    }
                }
                "offset" => s.offset = int(op, 0, u32::MAX as i64)? as u32,
                "end" => s.end = Some(int(op, 0, u32::MAX as i64)? as u32),
                "volume" => s.gain *= 10f32.powf(num(op, -144.0, 48.0)? / 20.0),
                "amplitude" => s.gain *= num(op, 0.0, 100.0)? / 100.0,
                "pan" => s.pan = num(op, -100.0, 100.0)? / 100.0,
                "ampeg_delay" => s.amp.delay = num(op, 0.0, 100.0)?,
                "ampeg_attack" => s.amp.attack = num(op, 0.0, 100.0)?,
                "ampeg_hold" => s.amp.hold = num(op, 0.0, 100.0)?,
                "ampeg_decay" => s.amp.decay = num(op, 0.0, 100.0)?,
                "ampeg_sustain" => s.amp.sustain = num(op, 0.0, 100.0)? / 100.0,
                "ampeg_release" => s.amp.release = num(op, 0.0, 100.0)?,
                "fil_type" | "filtype" => {
                    s.fil_type = match op.value.as_str() {
                        "lpf_1p" => FilterKind::Lowpass1,
                        "lpf_2p" => FilterKind::Lowpass2,
                        "hpf_2p" => FilterKind::Highpass2,
                        "bpf_2p" => FilterKind::Bandpass2,
                        v => return Err(format!("fil_type={v} (lpf_1p, lpf_2p, hpf_2p or bpf_2p)")),
                    }
                }
                "cutoff" => s.cutoff = Some(num(op, 1.0, 100_000.0)?),
                "resonance" => s.resonance = num(op, 0.0, 40.0)?,
                "fil_keytrack" => s.fil_keytrack = num(op, 0.0, 1200.0)?,
                "fil_keycenter" => s.fil_keycenter = f32::from(key(&op.value, offset)?),
                "fil_veltrack" => s.fil_veltrack = num(op, -9600.0, 9600.0)?,
                "fileg_delay" => s.fileg.delay = num(op, 0.0, 100.0)?,
                "fileg_attack" => s.fileg.attack = num(op, 0.0, 100.0)?,
                "fileg_hold" => s.fileg.hold = num(op, 0.0, 100.0)?,
                "fileg_decay" => s.fileg.decay = num(op, 0.0, 100.0)?,
                "fileg_sustain" => s.fileg.sustain = num(op, 0.0, 100.0)? / 100.0,
                "fileg_release" => s.fileg.release = num(op, 0.0, 100.0)?,
                "fileg_depth" => s.fileg_depth = num(op, -12000.0, 12000.0)?,
                "group" => s.group = int(op, 0, u32::MAX as i64)? as u32,
                "off_by" => s.off_by = int(op, 0, u32::MAX as i64)? as u32,
                "off_mode" => {
                    s.off_mode = match op.value.as_str() {
                        "fast" => Off::Fade(0.006),
                        "normal" => Off::Release,
                        v => return Err(format!("off_mode={v} (fast or normal)")),
                    }
                }
                "bitdepth_bus" => s.bus = int(op, 0, 63)? as u8,
                "bitdepth_rr" => {
                    if op.value != "norepeat" {
                        return Err(format!("bitdepth_rr={} (norepeat)", op.value));
                    }
                    s.norepeat = true;
                }
                n if n.starts_with("amp_velcurve_") => {
                    let v = n["amp_velcurve_".len()..].parse::<u8>().map_err(|_| format!("{n}: the velocity must be 0..=127"))?;
                    if v > 127 {
                        return Err(format!("{n}: the velocity must be 0..=127"));
                    }
                    s.curve.push((f32::from(v) / 127.0, num(op, 0.0, 1.0)?));
                }
                n if inert(n) => {}
                n if n.starts_with("sw_") => return Err("keyswitches are not supported".into()),
                n if n.contains("oncc") || n.contains("_cc") => return Err("CC modulation is not supported".into()),
                "locc" | "hicc" | "lochan" | "hichan" | "lobend" | "hibend" | "lochanaft" | "hichanaft" | "lopolyaft" | "hipolyaft" | "lobpm" | "hibpm" => {
                    return Err("conditional regions are not supported".into())
                }
                n if n.contains("lfo") || n.starts_with("eg") => return Err("LFOs and flex envelopes are not supported".into()),
                _ => return Err("unknown opcode".into()),
            }
            Ok(())
        })();
        if let Err(reason) = res {
            errors.push(SfzError::at(&op.file, op.line, name, reason));
        }
    }
    // rt_decay applies to release triggers whatever order they came in.
    if let (Some(op), Trigger::Release { .. }) = (seen.get("rt_decay"), s.trigger) {
        match num(op, 0.0, 200.0) {
            Ok(d) => s.trigger = Trigger::Release { decay_db: d },
            Err(reason) => errors.push(SfzError::at(&op.file, op.line, "rt_decay", reason)),
        }
    }
    if s.sample.as_os_str().is_empty() {
        let line = r.opcodes.last().map_or(0, |o| o.line);
        let file = r.opcodes.last().map_or(PathBuf::new(), |o| o.file.clone());
        errors.push(SfzError::at(&file, line, "sample", "a region without a sample".into()));
    }
    s.curve.sort_by(|a, b| a.0.total_cmp(&b.0));
    if errors.is_empty() {
        Ok(s)
    } else {
        Err(errors)
    }
}

/// Every region of `parsed`, read; samples loaded through `load` (each
/// path once, relative to `base`); slots formed; the instrument built.
pub fn build(
    name: &str,
    parsed: &Parsed,
    base: &Path,
    load: &mut dyn FnMut(&Path) -> Result<LoadedSample, String>,
) -> Result<(Instrument, Vec<PathBuf>), Vec<SfzError>> {
    let offset = parsed.control.note_offset + 12 * parsed.control.octave_offset;
    let mut errors = Vec::new();
    let mut specs = Vec::new();
    for r in &parsed.regions {
        match read_region(r, offset, &parsed.control.default_path) {
            Ok(s) => specs.push((s, r)),
            Err(mut e) => errors.append(&mut e),
        }
    }
    if specs.is_empty() && errors.is_empty() {
        errors.push(SfzError::at(base, 0, "<region>", "no regions".into()));
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    // Samples, once each.
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut samples: Vec<Sample> = Vec::new();
    let mut loops: Vec<Option<(u32, u32)>> = Vec::new();
    let mut index = BTreeMap::new();
    let mut zones = Vec::with_capacity(specs.len());
    for (s, r) in &specs {
        let at = || r.get("sample").map(|o| (o.file.clone(), o.line)).unwrap_or_default();
        let path = base.join(&s.sample);
        let id = match index.get(&path) {
            Some(&id) => id,
            None => match load(&path) {
                Ok(l) => {
                    let id = samples.len() as u32;
                    samples.push(l.sample);
                    loops.push(l.smpl_loop);
                    paths.push(path.clone());
                    index.insert(path.clone(), id);
                    id
                }
                Err(e) => {
                    let (f, l) = at();
                    errors.push(SfzError::at(&f, l, "sample", format!("{}: {e}", s.sample.display())));
                    continue;
                }
            },
        };
        match zone_of(s, id, &samples[id as usize], loops[id as usize]) {
            Ok(z) => zones.push(z),
            Err(reason) => {
                let (f, l) = at();
                errors.push(SfzError::at(&f, l, "region", reason));
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    // A streamed sample keeps in memory every frame a voice may jump to:
    // its loop (and the crossfade's lead-in), the frames after a sustain
    // loop's end, and the head of an offset start.
    let g = crate::interp::HALF + 2;
    for z in &zones {
        let s = &mut samples[z.sample as usize];
        if s.file.is_none() {
            continue;
        }
        let mut spans = Vec::new();
        if z.offset as usize > s.resident_frames() {
            spans.push(((z.offset as usize).saturating_sub(g), z.offset as usize + crate::streaming::PRELOAD));
        }
        if let Some(l) = z.looping {
            spans.push(((l.start - l.xfade) as usize - g.min((l.start - l.xfade) as usize), l.end as usize + g));
            if l.sustain {
                spans.push((l.end as usize, l.end as usize + crate::streaming::PRELOAD));
            }
        }
        for (a, b) in spans {
            if let Err(e) = s.make_resident(a, b) {
                errors.push(SfzError::at(base, 0, "sample", e));
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let slots = slots_of(&specs.iter().map(|(s, _)| s.clone()).collect::<Vec<_>>());
    let spec = ArticulationSpec { name: name.into(), piece: 0, layering: Layering::Ranges, slots };
    Instrument::build(name, samples, zones, vec![spec])
        .map(|i| (i, paths))
        .map_err(|e| vec![SfzError::at(base, 0, "", e.0)])
}

fn zone_of(s: &Spec, sample: u32, data: &Sample, smpl: Option<(u32, u32)>) -> Result<Zone, String> {
    let len = data.len() as u32;
    let end = s.end.map_or(len, |e| e.saturating_add(1).min(len));
    if s.offset >= end {
        return Err(format!("offset {} at or past the end {end}", s.offset));
    }
    let mode = s.loop_mode.unwrap_or(if smpl.is_some() || s.loop_start.is_some() { LoopMode::Continuous } else { LoopMode::NoLoop });
    let looping = match mode {
        LoopMode::Continuous | LoopMode::Sustain => {
            let (ls, le) = match (s.loop_start, s.loop_end, smpl) {
                (Some(a), Some(b), _) => (a, b),
                (a, b, Some((fa, fb))) => (a.unwrap_or(fa), b.unwrap_or(fb)),
                _ => return Err("a looping region needs loop_start and loop_end (or a loop in the file)".into()),
            };
            let le = le.saturating_add(1);
            if ls >= le || le > end || ls < s.offset {
                return Err(format!("loop {ls}..{le} outside the region {}..{end}", s.offset));
            }
            let xfade = ((s.loop_xfade_s * data.rate).round() as u32).min(ls).min(le - ls);
            Some(Loop { start: ls, end: le, xfade, sustain: mode == LoopMode::Sustain })
        }
        _ => None,
    };
    let filter = s.cutoff.map(|cutoff_hz| {
        // Keytrack is from fil_keycenter; the voice tracks from 60.
        let shift = s.fil_keytrack * (60.0 - s.fil_keycenter);
        ZoneFilter {
            kind: s.fil_type,
            cutoff_hz: cutoff_hz * (shift / 1_200.0).exp2(),
            resonance_db: s.resonance,
            keytrack: s.fil_keytrack,
            veltrack: s.fil_veltrack,
            env: s.fileg,
            env_depth: s.fileg_depth,
        }
    });
    Ok(Zone {
        sample,
        root: s.root,
        keytrack: s.keytrack,
        tune: s.tune,
        offset: s.offset,
        end,
        looping,
        one_shot: mode == LoopMode::OneShot,
        gain: s.gain,
        pan: s.pan,
        amp: Amp::Envelope(s.amp),
        vel_curve: VelCurve { points: s.curve.clone().into_boxed_slice(), track: s.veltrack },
        filter,
        bus: s.bus,
        group: s.group,
        off_by: s.off_by,
        off: s.off_mode,
    })
}

/// Regions to slots: a sequence (`seq_length` > 1), random ranges or
/// `bitdepth_rr=norepeat` gather regions of the same key and velocity
/// range and trigger into one slot of takes; every other region is a
/// slot of its own (regions that overlap all play, as SFZ layers).
fn slots_of(specs: &[Spec]) -> Vec<Slot> {
    #[derive(PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
    enum Kind {
        Cycle(u32),
        Random,
        NoRepeat,
        Single(usize),
    }
    /// (how takes are chosen, keys, velocities, release?)
    type SlotKey = (Kind, (u8, u8), (u8, u8), u8);
    let mut order: Vec<SlotKey> = Vec::new();
    let mut groups: BTreeMap<SlotKey, Vec<usize>> = BTreeMap::new();
    for (i, s) in specs.iter().enumerate() {
        let kind = if s.seq_length > 1 {
            Kind::Cycle(s.seq_length)
        } else if s.rand != (0.0, 1.0) {
            Kind::Random
        } else if s.norepeat {
            Kind::NoRepeat
        } else {
            Kind::Single(i)
        };
        let trig = u8::from(s.trigger != Trigger::Attack);
        let k = (kind, s.keys, s.vel, trig);
        groups.entry(k).or_insert_with(|| {
            order.push(k);
            Vec::new()
        });
        groups.get_mut(&k).expect("just inserted").push(i);
    }
    order
        .into_iter()
        .map(|k| {
            let mut members = groups.remove(&k).expect("grouped");
            if let Kind::Cycle(_) = k.0 {
                members.sort_by_key(|&i| specs[i].seq_position);
            }
            let first = &specs[members[0]];
            let rr = match k.0 {
                Kind::Cycle(_) => RrMode::Cycle,
                Kind::Random => RrMode::Random,
                _ => RrMode::NoRepeat,
            };
            let v = |x: u8| f32::from(x) / 127.0;
            Slot {
                keys: first.keys,
                vel: (v(first.vel.0), v(first.vel.1)),
                xfade: VelXfade { fade_in: (v(first.xfin.0), v(first.xfin.1)), fade_out: (v(first.xfout.0), v(first.xfout.1)), power: first.xf_power },
                trigger: first.trigger,
                rr,
                takes: members.iter().map(|&i| i as u32).collect(),
                rand: if rr == RrMode::Random { members.iter().map(|&i| specs[i].rand).collect() } else { Box::new([]) },
            }
        })
        .collect()
}
