//! The SFZ subset's laws, as seeded sweeps: written instruments read back
//! the same; mutated text never panics and always says where it failed;
//! every refused opcode is named; inheritance matches a reference
//! flattener; and a file with defines, includes and WAVs on disk loads.

use std::collections::BTreeMap;
use std::path::Path;

use samplecore::sfz::{self, emit, key, parse, LoadedSample, SfzError};
use samplecore::{stream, Amp, Instrument, RrMode, Sample, Trigger};

fn unit(seed: u32, k: u32) -> f32 {
    (stream(seed, k) >> 8) as f32 / (1u32 << 24) as f32
}

/// Every sample is a 1 s mono sine (named, so paths stay distinct).
fn synthetic(_: &Path) -> Result<LoadedSample, String> {
    // Made once: the mutation sweep loads it a few hundred thousand times.
    static SINE: std::sync::OnceLock<Sample> = std::sync::OnceLock::new();
    let sample = SINE.get_or_init(|| Sample::mono(48_000.0, (0..48_000).map(|n| (n as f32 * 0.05).sin() * 0.5).collect())).clone();
    Ok(LoadedSample { sample, smpl_loop: None })
}

fn no_includes(p: &Path) -> Result<String, String> {
    Err(format!("{} not found", p.display()))
}

fn load(text: &str) -> Result<sfz::Loaded, Vec<SfzError>> {
    sfz::load(text, Path::new("/lib/test.sfz"), &mut no_includes, &mut synthetic)
}

/// A random region in the subset.
fn region(seed: u32) -> String {
    let u = |k| unit(seed, k);
    let lo = (u(1) * 100.0) as u8;
    let hi = lo + (u(2) * 27.0) as u8;
    let lv = 1 + (u(3) * 60.0) as u8;
    let hv = lv + (u(4) * 66.0) as u8;
    let mut r = format!(
        "<region> sample=s{}.wav lokey={lo} hikey={hi} lovel={lv} hivel={hv} pitch_keycenter={} tune={} volume={} pan={}",
        seed % 7,
        lo + (u(5) * f32::from(hi - lo)) as u8,
        (u(6) * 100.0 - 50.0).round(),
        (u(7) * -24.0).round(),
        (u(8) * 200.0 - 100.0).round()
    );
    r += &format!(
        " ampeg_attack={} ampeg_decay={} ampeg_sustain={} ampeg_release={}",
        u(9) * 0.5,
        u(10),
        (u(11) * 100.0).round(),
        u(12) * 2.0
    );
    if u(13) < 0.4 {
        let ls = 1_000 + (u(14) * 20_000.0) as u32;
        r += &format!(" loop_mode=loop_{} loop_start={ls} loop_end={} loop_crossfade=0.01", if u(15) < 0.5 { "sustain" } else { "continuous" }, ls + 10_000);
    }
    if u(16) < 0.4 {
        r += &format!(" fil_type=lpf_2p cutoff={} resonance={} fileg_depth={} fileg_attack=0.1", (200.0 + u(17) * 8_000.0).round(), (u(18) * 12.0).round(), (u(19) * 2400.0).round());
    }
    if u(20) < 0.2 {
        r += &format!(" trigger=release rt_decay={}", (u(21) * 10.0).round());
    }
    if u(22) < 0.3 {
        r += &format!(" group={} off_by={} off_mode={}", 1 + seed % 3, 1 + (seed / 3) % 3, if u(23) < 0.5 { "fast" } else { "normal" });
    }
    if u(24) < 0.3 {
        r += &format!(" amp_velcurve_64={} amp_veltrack={}", (u(25) * 100.0).round() / 100.0, (u(26) * 100.0).round());
    }
    r
}

/// Two instruments agree, field by field, within float tolerance.
fn same(a: &Instrument, b: &Instrument) -> Result<(), String> {
    let close = |x: f32, y: f32, what: &str| -> Result<(), String> {
        if (x - y).abs() <= 1e-3 * (1.0 + x.abs().max(y.abs())) {
            Ok(())
        } else {
            Err(format!("{what}: {x} vs {y}"))
        }
    };
    if a.zones.len() != b.zones.len() || a.slots.len() != b.slots.len() {
        return Err(format!("{} zones / {} slots vs {} / {}", a.zones.len(), a.slots.len(), b.zones.len(), b.slots.len()));
    }
    for (i, (x, y)) in a.zones.iter().zip(b.zones.iter()).enumerate() {
        let w = |s: &str| format!("zone {i} {s}");
        close(x.root, y.root, &w("root"))?;
        close(x.tune, y.tune, &w("tune"))?;
        close(x.gain, y.gain, &w("gain"))?;
        close(x.pan, y.pan, &w("pan"))?;
        if (x.offset, x.end, x.looping.map(|l| (l.start, l.end, l.sustain)), x.one_shot, x.group, x.off_by, x.bus, x.off)
            != (y.offset, y.end, y.looping.map(|l| (l.start, l.end, l.sustain)), y.one_shot, y.group, y.off_by, y.bus, y.off)
        {
            return Err(w("structure"));
        }
        let (Amp::Envelope(ea), Amp::Envelope(eb)) = (x.amp, y.amp) else { return Err(w("amp")) };
        for (p, q, n) in [(ea.attack, eb.attack, "attack"), (ea.decay, eb.decay, "decay"), (ea.sustain, eb.sustain, "sustain"), (ea.release, eb.release, "release")] {
            close(p, q, &w(n))?;
        }
        match (x.filter, y.filter) {
            (None, None) => {}
            (Some(f), Some(g)) => {
                close(f.cutoff_hz, g.cutoff_hz, &w("cutoff"))?;
                close(f.env_depth, g.env_depth, &w("fil depth"))?;
            }
            _ => return Err(w("filter")),
        }
        close(x.vel_curve.track, y.vel_curve.track, &w("veltrack"))?;
        for v in [0.1f32, 0.5, 0.9] {
            close(x.vel_curve.gain(v), y.vel_curve.gain(v), &w("velcurve"))?;
        }
    }
    for (i, (x, y)) in a.slots.iter().zip(b.slots.iter()).enumerate() {
        if (x.keys, x.takes.clone(), x.rr, x.trigger) != (y.keys, y.takes.clone(), y.rr, y.trigger) {
            return Err(format!("slot {i}"));
        }
        close(x.vel.0, y.vel.0, "vel lo")?;
        close(x.vel.1, y.vel.1, "vel hi")?;
    }
    Ok(())
}

#[test]
fn written_instruments_read_back_the_same() {
    for trial in 0..300u32 {
        let n = 1 + stream(trial, 0) % 12;
        let text: String = (0..n).map(|i| region(stream(trial, 100 + i)) + "\n").collect();
        let first = load(&text).unwrap_or_else(|e| panic!("trial {trial}: {:?}\n{text}", e.iter().map(ToString::to_string).collect::<Vec<_>>()));
        let names: Vec<String> = first.samples.iter().map(|p| p.display().to_string()).collect();
        let written = emit(&first.instrument, &names).expect("emits");
        let second = load(&written).unwrap_or_else(|e| panic!("trial {trial}: re-read: {e:?}\n{written}"));
        same(&first.instrument, &second.instrument).unwrap_or_else(|e| panic!("trial {trial}: {e}\n{text}\n{written}"));
        assert_eq!(first.samples, second.samples);
    }
}

#[test]
fn sequences_and_random_ranges_become_round_robin_slots() {
    let text = "<group> lokey=60 hikey=60 seq_length=3\n<region> seq_position=2 sample=b.wav\n<region> seq_position=1 sample=a.wav\n<region> seq_position=3 sample=c.wav\n\
                <group> key=62\n<region> lorand=0 hirand=0.5 sample=d.wav\n<region> lorand=0.5 hirand=1 sample=e.wav\n";
    let l = load(text).expect("loads");
    let i = &l.instrument;
    assert_eq!(i.slots.len(), 2);
    assert_eq!(i.slots[0].rr, RrMode::Cycle);
    let names: Vec<String> = i.slots[0].takes.iter().map(|&z| l.samples[i.zones[z as usize].sample as usize].file_name().unwrap().to_string_lossy().into()).collect();
    assert_eq!(names, ["a.wav", "b.wav", "c.wav"], "takes in seq_position order");
    assert_eq!(i.slots[1].rr, RrMode::Random);
    assert_eq!(&*i.slots[1].rand, &[(0.0, 0.5), (0.5, 1.0)]);
}

#[test]
fn release_triggers_keep_their_decay_whatever_the_opcode_order() {
    for text in ["<region> rt_decay=6 trigger=release sample=a.wav", "<region> trigger=release rt_decay=6 sample=a.wav"] {
        let l = load(text).expect("loads");
        assert_eq!(l.instrument.slots[0].trigger, Trigger::Release { decay_db: 6.0 }, "{text}");
    }
}

/// 10⁵ mutations in four tests (each well inside CI's per-test limit).
fn mutations(trials: core::ops::Range<u32>) {
    let base: String = (0..6).map(|i| region(stream(7, i)) + "\n").collect();
    let bytes = base.as_bytes();
    let alphabet = b"<>=/*#$ \n\tabcdefgilmnoprstuvwxyz0123456789._-";
    for trial in trials {
        let mut b = bytes.to_vec();
        for k in 0..1 + stream(trial, 0) % 4 {
            let at = stream(trial, 10 + k) as usize % b.len();
            match stream(trial, 20 + k) % 3 {
                0 => b[at] = alphabet[stream(trial, 30 + k) as usize % alphabet.len()],
                1 => {
                    b.remove(at);
                }
                _ => b.insert(at, alphabet[stream(trial, 40 + k) as usize % alphabet.len()]),
            }
        }
        let text = String::from_utf8_lossy(&b);
        if let Err(errors) = load(&text) {
            assert!(!errors.is_empty(), "trial {trial}: an error list is never empty");
            for e in &errors {
                assert!(e.line > 0 || !e.opcode.is_empty() || e.file != Path::new(""), "trial {trial}: {e} says nowhere");
            }
        }
    }
}

#[test]
fn mutated_text_never_panics_and_always_says_where_1() {
    mutations(0..25_000);
}

#[test]
fn mutated_text_never_panics_and_always_says_where_2() {
    mutations(25_000..50_000);
}

#[test]
fn mutated_text_never_panics_and_always_says_where_3() {
    mutations(50_000..75_000);
}

#[test]
fn mutated_text_never_panics_and_always_says_where_4() {
    mutations(75_000..100_000);
}

#[test]
fn every_refused_opcode_is_named() {
    let refused = [
        "sw_last=60", "sw_lokey=24", "locc64=10", "hicc1=100", "on_locc64=127", "lochan=2", "trigger=legato", "trigger=first",
        "amplfo_freq=5", "pitchlfo_depth=50", "eg1_time1=0.5", "cutoff_oncc74=1200", "polyphony=4", "loop_type=backward",
        "pitch_veltrack=100", "sample=*sine", "bend_up=200", "note_polyphony=1", "fil_type=lpf_4p", "loop_mode=bounce",
    ];
    for (i, op) in refused.iter().enumerate() {
        let name = op.split('=').next().unwrap();
        for at in 0..3 {
            if name == "sample" && at == 0 {
                continue; // the region's own sample overrides a global one
            }
            let text = match at {
                0 => format!("<global> {op}\n<region> sample=a.wav\n"),
                1 => format!("<group> lokey=1\n<region> sample=a.wav {op}\n"),
                _ => format!("<region> sample=a.wav\n<region> sample=b.wav {op} key=60\n"),
            };
            let errors = load(&text).expect_err(op);
            assert!(errors.iter().any(|e| e.opcode == name), "{i} {op} at {at}: {errors:?}");
        }
    }
    let headers = ["<curve>", "<effect>", "<midi>", "<sample>"];
    for h in headers {
        let errors = load(&format!("{h}\n<region> sample=a.wav")).expect_err(h);
        assert!(errors.iter().any(|e| e.opcode == h), "{h}: {errors:?}");
    }
}

#[test]
fn all_errors_come_back_at_once() {
    let errors = load("<region> sample=a.wav lfo1_freq=1\n<region> sample=b.wav sw_last=3 polyphony=2\n").expect_err("three refusals");
    assert_eq!(errors.len(), 3, "{errors:?}");
    assert_eq!(errors.iter().map(|e| e.line).collect::<Vec<_>>(), [1, 2, 2]);
}

#[test]
fn inheritance_matches_a_reference_flattener() {
    let names = ["lokey", "hikey", "tune", "volume", "pan", "ampeg_release"];
    for trial in 0..500u32 {
        let mut text = String::new();
        let mut expect: Vec<BTreeMap<&str, String>> = Vec::new();
        type Scope<'a> = BTreeMap<&'a str, String>;
        let (mut global, mut master, mut group): (Scope, Scope, Scope) = Default::default();
        for step in 0..30u32 {
            let r = stream(trial, step);
            let header = ["global", "master", "group", "region", "region"][r as usize % 5];
            text += &format!("<{header}>");
            let mut here = BTreeMap::new();
            for (k, n) in names.iter().enumerate() {
                if stream(r, k as u32) % 3 < 1 {
                    let v = (stream(r, 50 + k as u32) % 100).to_string();
                    text += &format!(" {n}={v}");
                    here.insert(*n, v);
                }
            }
            text += "\n";
            match header {
                "global" => {
                    global = here;
                    master.clear();
                    group.clear();
                }
                "master" => {
                    master = here;
                    group.clear();
                }
                "group" => group = here,
                _ => {
                    let mut flat = global.clone();
                    flat.extend(master.clone());
                    flat.extend(group.clone());
                    flat.extend(here);
                    expect.push(flat);
                }
            }
        }
        let parsed = parse(&text, Path::new("x.sfz"), &mut no_includes).expect("parses");
        assert_eq!(parsed.regions.len(), expect.len());
        for (r, e) in parsed.regions.iter().zip(&expect) {
            for n in names {
                assert_eq!(r.get(n).map(|o| o.value.clone()), e.get(n).cloned(), "trial {trial} {n}\n{text}");
            }
        }
    }
}

#[test]
fn keys_read_as_numbers_or_names() {
    assert_eq!(key("60", 0), Ok(60));
    assert_eq!(key("c4", 0), Ok(60));
    assert_eq!(key("C#4", 0), Ok(61));
    assert_eq!(key("db4", 0), Ok(61));
    assert_eq!(key("a-1", 0), Ok(9));
    assert_eq!(key("g9", 0), Ok(127));
    assert_eq!(key("c4", 12), Ok(72));
    assert!(key("h4", 0).is_err() && key("128", 0).is_err() && key("c4", 100).is_err());
}

fn write_wav(path: &Path, frames: &[i16], channels: u16, smpl: Option<(u32, u32)>) {
    let data_len = (frames.len() * 2) as u32;
    let mut b = Vec::new();
    let smpl_len = if smpl.is_some() { 8 + 60 } else { 0 };
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(4 + 24 + 8 + data_len + smpl_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&channels.to_le_bytes());
    b.extend_from_slice(&48_000u32.to_le_bytes());
    b.extend_from_slice(&(48_000 * 2 * u32::from(channels)).to_le_bytes());
    b.extend_from_slice(&(2 * channels).to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for f in frames {
        b.extend_from_slice(&f.to_le_bytes());
    }
    if let Some((s, e)) = smpl {
        b.extend_from_slice(b"smpl");
        b.extend_from_slice(&60u32.to_le_bytes());
        let mut c = [0u8; 60];
        c[28..32].copy_from_slice(&1u32.to_le_bytes());
        c[44..48].copy_from_slice(&s.to_le_bytes());
        c[48..52].copy_from_slice(&e.to_le_bytes());
        b.extend_from_slice(&c);
    }
    std::fs::write(path, b).expect("write a wav");
}

#[test]
fn a_file_with_defines_includes_and_wavs_loads_from_disk() {
    let dir = std::env::temp_dir().join(format!("samplecore-sfz-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("samples")).expect("temp dir");
    let tone: Vec<i16> = (0..9_600).map(|n| ((n as f32 * 0.07).sin() * 12_000.0) as i16).collect();
    write_wav(&dir.join("samples/low.wav"), &tone, 1, Some((1_000, 8_999)));
    let stereo: Vec<i16> = tone.iter().flat_map(|&x| [x, -x]).collect();
    write_wav(&dir.join("samples/high.wav"), &stereo, 2, None);
    std::fs::write(dir.join("common.sfzh"), "<global> ampeg_release=0.3\n").expect("include");
    std::fs::write(
        dir.join("piano.sfz"),
        "// a comment\n#define $SPLIT 64\n<control> default_path=samples/\n#include \"common.sfzh\"\n\
         <group> hikey=$SPLIT /* inline */\n<region> sample=low.wav lokey=0 pitch_keycenter=48\n\
         <group> lokey=65\n<region> sample=high.wav hikey=127 pitch_keycenter=72\n",
    )
    .expect("sfz");
    let l = sfz::load_file(&dir.join("piano.sfz")).unwrap_or_else(|e| panic!("{e:?}"));
    let i = &l.instrument;
    assert_eq!(i.slots.len(), 2);
    assert_eq!(i.slots[0].keys, (0, 64));
    assert_eq!(i.slots[1].keys, (65, 127));
    assert_eq!(i.samples[1].channels, 2);
    let low = &i.zones[0];
    let lp = low.looping.expect("the file's own loop, continuous by default");
    assert_eq!((lp.start, lp.end), (1_000, 9_000));
    let Amp::Envelope(e) = low.amp else { panic!("an envelope") };
    assert!((e.release - 0.3).abs() < 1e-6, "inherited through the include");
    let state = samplecore::state::State::of(&l).expect("a state");
    let back = samplecore::state::State::from_bytes(&state.to_bytes()).expect("reads back");
    assert_eq!(back, state);
    back.verify().expect("the samples are where they were");
    let reloaded = sfz::load(&back.sfz, &dir.join("session.sfz"), &mut no_includes, &mut sfz::load_wav).expect("the saved text loads alone");
    same(i, &reloaded.instrument).expect("the same instrument");
    // A changed sample is named.
    write_wav(&dir.join("samples/high.wav"), &tone, 1, None);
    let problems = back.verify().expect_err("a changed sample");
    assert!(problems.len() == 1 && problems[0].contains("high.wav"), "{problems:?}");
    let missing = sfz::load_file(&dir.join("missing.sfz")).expect_err("no file");
    assert!(!missing.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
