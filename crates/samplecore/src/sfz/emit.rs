//! An instrument back to SFZ: one `<region>` per take, every opcode the
//! subset reads written out explicitly, so the text means the same to any
//! reader of the subset.

use std::fmt::Write as _;

use crate::instrument::{Amp, FilterKind, Instrument, Layering, Off, Trigger};
use crate::RrMode;

/// SFZ text for `inst`, its samples named by `names` (in sample order).
/// Refuses what SFZ cannot say: drum-layered articulations and decay
/// (drum) envelopes.
pub fn emit(inst: &Instrument, names: &[String]) -> Result<String, String> {
    let mut out = format!("// {}: written by samplecore\n", inst.name);
    let vel = |v: f32| (v * 127.0).round() as u8;
    for a in inst.articulations.iter() {
        if a.layering != Layering::Ranges {
            return Err(format!("{}: drum layers have no SFZ form", a.name));
        }
        for slot in &inst.slots[a.slots.start as usize..a.slots.end as usize] {
            for (t, &z) in slot.takes.iter().enumerate() {
                let zone = &inst.zones[z as usize];
                let s = &inst.samples[zone.sample as usize];
                let name = names.get(zone.sample as usize).ok_or("a name per sample")?;
                let Amp::Envelope(amp) = zone.amp else {
                    return Err(format!("{}: a drum decay envelope has no SFZ form", a.name));
                };
                let mut r = String::from("<region>");
                let mut op = |k: &str, v: String| {
                    let _ = write!(r, " {k}={v}");
                };
                op("lokey", slot.keys.0.to_string());
                op("hikey", slot.keys.1.to_string());
                op("lovel", vel(slot.vel.0).to_string());
                op("hivel", vel(slot.vel.1).to_string());
                op("pitch_keycenter", (zone.root.round() as i32).to_string());
                op("pitch_keytrack", format!("{:?}", zone.keytrack));
                op("tune", format!("{:?}", zone.tune));
                op("offset", zone.offset.to_string());
                op("end", (zone.end - 1).to_string());
                op("xfin_lovel", vel(slot.xfade.fade_in.0).to_string());
                op("xfin_hivel", vel(slot.xfade.fade_in.1).to_string());
                op("xfout_lovel", vel(slot.xfade.fade_out.0).to_string());
                op("xfout_hivel", vel(slot.xfade.fade_out.1).to_string());
                op("xf_velcurve", if slot.xfade.power { "power" } else { "gain" }.into());
                for &(v, g) in zone.vel_curve.points.iter() {
                    op(&format!("amp_velcurve_{}", vel(v)), format!("{g:?}"));
                }
                op("amp_veltrack", format!("{:?}", zone.vel_curve.track * 100.0));
                match slot.rr {
                    RrMode::Cycle if slot.takes.len() > 1 => {
                        op("seq_length", slot.takes.len().to_string());
                        op("seq_position", (t + 1).to_string());
                    }
                    RrMode::Random => {
                        op("lorand", format!("{:?}", slot.rand[t].0));
                        op("hirand", format!("{:?}", slot.rand[t].1));
                    }
                    RrMode::NoRepeat if slot.takes.len() > 1 => op("bitdepth_rr", "norepeat".into()),
                    _ => {}
                }
                if let Trigger::Release { decay_db } = slot.trigger {
                    op("trigger", "release".into());
                    op("rt_decay", format!("{decay_db:?}"));
                }
                match (zone.looping, zone.one_shot) {
                    (Some(l), _) => {
                        op("loop_mode", if l.sustain { "loop_sustain" } else { "loop_continuous" }.into());
                        op("loop_start", l.start.to_string());
                        op("loop_end", (l.end - 1).to_string());
                        op("loop_crossfade", format!("{:?}", l.xfade as f32 / s.rate));
                    }
                    (None, true) => op("loop_mode", "one_shot".into()),
                    (None, false) => op("loop_mode", "no_loop".into()),
                }
                let db = if zone.gain > 0.0 { 20.0 * zone.gain.log10() } else { -144.0 };
                op("volume", format!("{db:?}"));
                op("pan", format!("{:?}", zone.pan * 100.0));
                op("ampeg_delay", format!("{:?}", amp.delay));
                op("ampeg_attack", format!("{:?}", amp.attack));
                op("ampeg_hold", format!("{:?}", amp.hold));
                op("ampeg_decay", format!("{:?}", amp.decay));
                op("ampeg_sustain", format!("{:?}", amp.sustain * 100.0));
                op("ampeg_release", format!("{:?}", amp.release));
                if let Some(f) = zone.filter {
                    let kind = match f.kind {
                        FilterKind::Lowpass1 => "lpf_1p",
                        FilterKind::Lowpass2 => "lpf_2p",
                        FilterKind::Highpass2 => "hpf_2p",
                        FilterKind::Bandpass2 => "bpf_2p",
                    };
                    op("fil_type", kind.into());
                    op("cutoff", format!("{:?}", f.cutoff_hz));
                    op("resonance", format!("{:?}", f.resonance_db));
                    op("fil_keytrack", format!("{:?}", f.keytrack));
                    op("fil_veltrack", format!("{:?}", f.veltrack));
                    op("fileg_delay", format!("{:?}", f.env.delay));
                    op("fileg_attack", format!("{:?}", f.env.attack));
                    op("fileg_hold", format!("{:?}", f.env.hold));
                    op("fileg_decay", format!("{:?}", f.env.decay));
                    op("fileg_sustain", format!("{:?}", f.env.sustain * 100.0));
                    op("fileg_release", format!("{:?}", f.env.release));
                    op("fileg_depth", format!("{:?}", f.env_depth));
                }
                if zone.group != 0 {
                    op("group", zone.group.to_string());
                }
                if zone.off_by != 0 {
                    op("off_by", zone.off_by.to_string());
                }
                op("off_mode", if zone.off == Off::Release { "normal" } else { "fast" }.into());
                if zone.bus != 0 {
                    op("bitdepth_bus", zone.bus.to_string());
                }
                // The sample last: its value runs to the end of the line.
                op("sample", name.clone());
                out.push_str(&r);
                out.push('\n');
            }
        }
    }
    Ok(out)
}
