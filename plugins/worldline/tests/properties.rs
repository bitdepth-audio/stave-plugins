//! Worldline's OWN properties — what a drawn path through the past
//! promises, measured through the whole plugin (history → the line →
//! grains → playback head → fold → mix). With no host clock the cycle
//! runs at TEMPO: one bar at 120 is 2 s, a step is 125 ms.
//! * MIX 0 is bit-exact dry; silence stays silent.
//! * A line held at NOW plays the input as it was.
//! * A JUMP back is a delay of that many steps, and a repeat.
//! * Speed is pitch at DOPPLER 100% and is not at 0.
//! * A frozen playhead is silent as tape and still sounds as a stretch.
//! * A negative speed plays the past backwards.
//! * Reading faster than time never aliases.
//! * A stretch is as loud as what it stretches.
//! * FOLD makes the line's depth an echo; maxed, it stays bounded.
//! * The cycle follows the host's tempo.

use stave::prelude::Transport;
use stave_test::PluginHarness;
use stave_worldline_vst3::Worldline;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;
/// One step at 120 bpm, one bar a cycle.
const STEP: usize = 6_000;
/// The closest the grains read to NOW (the read kernel's latency).
const HEAD: usize = 16;

type Set = Vec<(String, f64)>;

/// Every step at `speed`, no jumps, no glide, the grains short and
/// wet only: a line to draw on.
fn line(speed: f64) -> Set {
    let mut set: Set = (1..=16).flat_map(|k| [(format!("v{k}"), speed), (format!("j{k}"), 0.0)]).collect();
    for (name, v) in [("glide", 0.0), ("mix", 1.0), ("size", 12.0), ("spray", 0.0), ("fold", 0.0), ("doppler", 1.0)] {
        set.push((name.into(), v));
    }
    set
}

fn with(mut base: Set, more: &[(&str, f64)]) -> Set {
    for (name, v) in more {
        base.retain(|(n, _)| n != name);
        base.push(((*name).into(), *v));
    }
    base
}

fn render_on(set: &Set, transport: Option<Transport>, input: &[f32]) -> Vec<f32> {
    let mut h = set
        .iter()
        .fold(PluginHarness::<Worldline>::builder().sample_rate(FS).block_size(BLOCK), |b, (n, v)| b.set(n.as_str(), *v))
        .build();
    h.set_transport(transport);
    let mut out = Vec::with_capacity(input.len());
    for chunk in input.chunks(BLOCK) {
        for ch in h.inputs_mut() {
            ch[..chunk.len()].copy_from_slice(chunk);
            ch[chunk.len()..].fill(0.0);
        }
        h.process(&[]);
        out.extend_from_slice(&h.outputs()[0][..chunk.len()]);
    }
    out
}

fn render(set: &Set, input: &[f32]) -> Vec<f32> {
    render_on(set, None, input)
}

fn secs(s: f32) -> usize {
    (s * FS) as usize
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn noise(n: usize, amp: f32) -> Vec<f32> {
    let mut s = 0x1234_5678u32;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            (s as f32 / u32::MAX as f32 * 2.0 - 1.0) * amp
        })
        .collect()
}

/// Band-limited noise, about 300 Hz – 1 kHz (two poles on top, so
/// nothing is left near Nyquist for the read kernel to take), and
/// clear of the playback head's 12 Hz corner.
fn soft_noise(n: usize, amp: f32) -> Vec<f32> {
    let (mut top, mut top2, mut low) = (0.0f32, 0.0f32, 0.0f32);
    noise(n, amp * 8.0)
        .into_iter()
        .map(|x| {
            top += 0.12 * (x - top);
            top2 += 0.12 * (top - top2);
            low += 0.04 * (top2 - low);
            top2 - low
        })
        .collect()
}

fn tone(n: usize, hz: f32, amp: f32) -> Vec<f32> {
    (0..n).map(|i| (2.0 * std::f32::consts::PI * hz * i as f32 / FS).sin() * amp).collect()
}

/// A short click at `at` s inside `total` s of silence.
fn click(at: f32, total: f32) -> Vec<f32> {
    let mut x = vec![0.0f32; secs(total)];
    for (i, v) in x[secs(at)..].iter_mut().take(48).enumerate() {
        *v = 0.8 * (1.0 - i as f32 / 48.0);
    }
    x
}

/// Where the loudest moment of `x` falls between `from` and `to` s.
fn loudest_at(x: &[f32], from: f32, to: f32) -> f32 {
    let k = (secs(from)..secs(to)).max_by(|p, q| x[*p].abs().total_cmp(&x[*q].abs())).unwrap();
    k as f32 / FS
}

/// The strongest frequency in `x`, 100 Hz – 4 kHz.
fn peak_hz(x: &[f32]) -> f32 {
    let n = x.len();
    let mag = |f: f32| {
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, v) in x.iter().enumerate() {
            let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos();
            let ph = 2.0 * std::f64::consts::PI * f64::from(f) * i as f64 / f64::from(FS);
            re += f64::from(*v) * w * ph.cos();
            im += f64::from(*v) * w * ph.sin();
        }
        re.hypot(im)
    };
    let mut best = (0.0f32, 0.0f64);
    let mut f = 100.0f32;
    while f < 4_000.0 {
        let m = mag(f);
        if m > best.1 {
            best = (f, m);
        }
        f *= 1.01;
    }
    best.0
}

#[test]
fn mix_zero_is_bit_exact_dry() {
    let input = noise(24_000, 0.5);
    let out = render(&with(line(-1.0), &[("mix", 0.0), ("fold", 1.0), ("spray", 1.0), ("pitch", 7.0)]), &input);
    for (i, x) in input.iter().enumerate() {
        assert!(x.to_bits() == out[i].to_bits(), "sample {i}");
    }
}

#[test]
fn silence_is_silent() {
    let out = render(&with(line(0.5), &[("fold", 1.0), ("spray", 1.0), ("doppler", 0.0)]), &vec![0.0f32; 96_000]);
    assert!(out.iter().all(|x| *x == 0.0), "the line made noise from nothing");
}

#[test]
fn a_line_held_at_now_plays_the_input_as_it_was() {
    let input = soft_noise(secs(3.0), 0.3);
    let out = render(&line(1.0), &input);
    // The playback head's 12 Hz corner moves the lows a little; the
    // rest arrives HEAD samples late and otherwise untouched.
    let (a, b) = (secs(0.5), secs(3.0));
    let err: Vec<f32> = (a..b).map(|i| out[i] - input[i - HEAD]).collect();
    let ratio = rms(&err) / rms(&input[a..b]);
    assert!(ratio < 0.05, "held at NOW the line changed the sound: error {:.1} dB", 20.0 * ratio.log10());
}

#[test]
fn a_jump_back_is_a_delay_of_that_many_steps() {
    for steps in [2.0f32, 4.0] {
        let out = render(&with(line(1.0), &[("j1", f64::from(steps))]), &click(0.3, 1.5));
        let at = loudest_at(&out, 0.31, 1.4);
        let want = 0.3 + steps * 0.125;
        assert!((at - want).abs() < 0.002, "{steps} steps back: the click came at {at:.4} s, expected {want}");
    }
}

#[test]
fn a_jump_repeats_the_step_before() {
    // Step 2 leaps one step back: it plays step 1 again.
    let input = soft_noise(secs(1.0), 0.3);
    let out = render(&with(line(1.0), &[("j2", 1.0), ("size", 8.0)]), &input);
    // Past the strike's few milliseconds, to the end of the step.
    let (a, b) = (STEP + secs(0.02), 2 * STEP - secs(0.005));
    let err: Vec<f32> = (a..b).map(|i| out[i] - input[i - STEP - HEAD]).collect();
    let ratio = rms(&err) / rms(&input[a - STEP..b - STEP]);
    assert!(ratio < 0.08, "step 2 was not step 1 again: error {:.1} dB", 20.0 * ratio.log10());
}

#[test]
fn speed_is_pitch_as_tape_and_not_as_a_stretch() {
    let input = tone(secs(2.0), 1_000.0, 0.3);
    let heard = |doppler: f64| {
        let out = render(&with(line(0.5), &[("doppler", doppler), ("size", 45.0)]), &input);
        peak_hz(&out[secs(0.8)..secs(0.8) + 8_192])
    };
    let (tape, stretch) = (heard(1.0), heard(0.0));
    assert!((tape - 500.0).abs() < 12.0, "half speed as tape played {tape:.0} Hz, expected 500");
    assert!((stretch - 1_000.0).abs() < 25.0, "half speed as a stretch played {stretch:.0} Hz, expected 1000");
}

#[test]
fn half_speed_as_tape_is_a_clean_tone() {
    // Grains moving with the line read the same place: the tone comes
    // back whole, not chopped into grains.
    let out = render(&with(line(0.5), &[("size", 45.0)]), &tone(secs(2.0), 1_000.0, 0.3));
    let x = &out[secs(0.6)..secs(1.6)];
    let level = rms(x);
    let ripple = x.chunks(480).map(rms).fold(0.0f32, |m, r| m.max((r - level).abs())) / level;
    assert!((level - 0.3 / 2f32.sqrt()).abs() < 0.01, "level {level}");
    assert!(ripple < 0.02, "the tone's level wavers by {:.1}%", ripple * 100.0);
}

#[test]
fn a_frozen_playhead_is_silent_as_tape_and_sounds_as_a_stretch() {
    let input = noise(secs(4.0), 0.3);
    let held = |doppler: f64| {
        let out = render(&with(line(0.0), &[("doppler", doppler), ("size", 45.0)]), &input);
        rms(&out[secs(2.6)..secs(3.9)])
    };
    let (tape, stretch) = (held(1.0), held(0.0));
    assert!(tape < 2e-3, "a stopped tape still played (rms {tape})");
    assert!(stretch > 0.03, "a frozen stretch went quiet (rms {stretch})");
}

#[test]
fn a_negative_speed_plays_the_past_backwards() {
    // 1 kHz then 2 kHz through the back half of bar one; bar two runs
    // backwards from its start, so it meets the 2 kHz first.
    let mut input = vec![0.0f32; secs(4.0)];
    input[secs(1.0)..secs(1.5)].copy_from_slice(&tone(secs(0.5), 1_000.0, 0.3));
    input[secs(1.5)..secs(2.0)].copy_from_slice(&tone(secs(0.5), 2_000.0, 0.3));
    let out = render(&with(line(-1.0), &[("size", 30.0)]), &input);
    let (first, second) = (peak_hz(&out[secs(2.15)..secs(2.15) + 8_192]), peak_hz(&out[secs(2.65)..secs(2.65) + 8_192]));
    assert!((first - 2_000.0).abs() < 50.0, "bar two opened on {first:.0} Hz, expected the 2 kHz that ended bar one");
    assert!((second - 1_000.0).abs() < 25.0, "then {second:.0} Hz, expected the 1 kHz before it");
}

#[test]
fn reading_faster_than_time_never_aliases() {
    // 15 kHz read at twice its speed is 30 kHz: over Nyquist, so it
    // must vanish, not fold back to 18 kHz. Once by PITCH, once by a
    // line catching up (8 steps frozen, then 8 at double speed).
    let input = tone(secs(3.0), 15_000.0, 0.3);
    let pitched = render(&with(line(1.0), &[("pitch", 12.0), ("size", 45.0)]), &input);
    let mut catching = line(0.0);
    for k in 9..=16 {
        catching = with(catching, &[(format!("v{k}").as_str(), 2.0)]);
    }
    let caught = render(&with(catching, &[("size", 45.0)]), &input);
    for (what, out, from) in [("PITCH +12", &pitched, secs(1.0)), ("catching up ×2", &caught, secs(1.1))] {
        let level = 20.0 * (rms(&out[from..from + secs(0.8)]) / rms(&input)).log10();
        assert!(level < -40.0, "{what}: 15 kHz folded back at {level:.1} dB");
    }
}

#[test]
fn a_stretch_is_as_loud_as_what_it_stretches() {
    // Grains reading unrelated moments add in power: noise and a tone,
    // stretched to half speed and frozen, keep their level within 1.5 dB
    // (the read kernel takes the top 3 kHz off white noise, a little).
    let n = secs(4.0);
    for (what, input) in [("noise", noise(n, 0.3)), ("tone", tone(n, 440.0, 0.3))] {
        for speed in [0.5, 0.0] {
            let out = render(&with(line(speed), &[("doppler", 0.0), ("size", 90.0)]), &input);
            let a = secs(1.0);
            let level = 20.0 * (rms(&out[a..]) / rms(&input[a..])).log10();
            assert!(level.abs() < 1.5, "{what} stretched at speed {speed}: {level:+.1} dB");
        }
    }
}

#[test]
fn fold_makes_the_depth_an_echo() {
    // Two steps back (250 ms): the click, and with FOLD its repeats.
    let third = |fold: f64| {
        let out = render(&with(line(1.0), &[("j1", 2.0), ("fold", fold)]), &click(0.1, 1.5));
        out[secs(0.84)..secs(0.86)].iter().fold(0.0f32, |m, x| m.max(x.abs()))
    };
    let (dry, folded) = (third(0.0), third(0.8));
    assert!(dry < 1e-4, "no FOLD, yet a third echo ({dry})");
    assert!(folded > 0.02, "FOLD made no third echo ({folded})");
}

#[test]
fn everything_maxed_is_bounded() {
    let input = noise(secs(6.0), 0.9);
    let set = with(line(-2.0), &[("fold", 1.0), ("spray", 1.0), ("pitch", 12.0), ("size", 250.0), ("glide", 1.0), ("j5", 8.0), ("j9", -8.0)]);
    let out = render(&set, &input);
    let peak = out.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(out.iter().all(|x| x.is_finite()) && peak < 3.0, "peak {peak}");
}

#[test]
fn the_cycle_follows_the_hosts_tempo() {
    // At 60 bpm a step is 250 ms: four steps back is a whole second.
    let host = Transport { playing: false, tempo_bpm: Some(60.0), ..Transport::default() };
    let out = render_on(&with(line(1.0), &[("j1", 4.0)]), Some(host), &click(0.3, 2.0));
    let at = loudest_at(&out, 0.31, 1.9);
    assert!((at - 1.3).abs() < 0.002, "the click came at {at:.4} s, expected 1.3");
}

#[test]
fn a_playing_host_places_the_cycle() {
    // The host is half way through a bar: the line is too. Steps 9–16
    // sit four steps back, steps 1–8 at NOW; a click now is heard late.
    let set = with(line(1.0), &[("j9", 4.0)]);
    let host = |ppq: f64| Transport { playing: true, tempo_bpm: Some(120.0), ppq_position: Some(ppq), ..Transport::default() };
    let input = click(0.0, 0.25);
    let early = render_on(&set, Some(host(0.0)), &input[..BLOCK]);
    let late = render_on(&set, Some(host(2.0)), &input[..BLOCK]);
    assert!(early.iter().any(|x| x.abs() > 0.1), "at the top of the bar the line is at NOW");
    assert!(late.iter().all(|x| x.abs() < 1e-3), "half way through, the playhead is four steps back");
}
