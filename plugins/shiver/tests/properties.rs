//! Shiver's OWN properties — what a tremolo promises, measured through
//! the whole plugin. A steady (DC) input makes the output the gain
//! itself, so most of these read the wave straight off the output.
//! * DEPTH 0 is bit-exact in every mode but BIAS.
//! * AMPLITUDE's dip is the depth's, within 1 dB.
//! * The rate is right, free and synced (straight, dotted, triplet), and
//!   a synced wave starts with the song and sits on the beat.
//! * HARMONIC keeps the level steady while its bands swing in antiphase.
//! * PAN is equal-power.
//! * BIAS: harmonics rise with BIAS, the dip on a quiet note is the
//!   depth's, a loud note pushes back, the output stays bounded, and
//!   (ADAA, no oversampler, no latency) the grit lands on the harmonics.
//! * SPIRAL's bands dip a fifth of a cycle apart, climbing (or falling).
//! * CHOP holds its 16-step pattern, the same every 16 steps.
//! * WARBLE bends the pitch by its stated cents.
//! * OPTICAL dips fast and swells back slowly.
//! * Mode switches and sweeps of every control do not click.
//! * Silence in is silence out.

use stave::prelude::Transport;
use stave_shiver_vst3::{Shiver, CENTS, PATTERN};
use stave_test::PluginHarness;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;
const MODES: [&str; 7] = ["AMPLITUDE", "BIAS", "HARMONIC", "PAN", "SPIRAL", "CHOP", "WARBLE"];

fn mode(name: &str) -> f64 {
    MODES.iter().position(|m| *m == name).expect("a mode") as f64
}

fn harness(set: &[(&str, f64)]) -> PluginHarness<Shiver> {
    set.iter()
        .fold(PluginHarness::<Shiver>::builder().sample_rate(FS).block_size(BLOCK), |b, (n, v)| b.set(n, *v))
        .build()
}

/// Run `l`, `r` through `h`, the host playing at `bpm` from `ppq` when
/// given; the outputs.
fn run_at(h: &mut PluginHarness<Shiver>, l: &[f32], r: &[f32], host: Option<(f64, f64)>) -> (Vec<f32>, Vec<f32>) {
    let (mut ol, mut or) = (Vec::with_capacity(l.len()), Vec::with_capacity(l.len()));
    let mut ppq = host.map_or(0.0, |(_, p)| p);
    for (cl, cr) in l.chunks(BLOCK).zip(r.chunks(BLOCK)) {
        let n = cl.len();
        if let Some((bpm, _)) = host {
            h.set_transport(Some(Transport { playing: true, tempo_bpm: Some(bpm), ppq_position: Some(ppq), song_pos_seconds: None }));
            ppq += n as f64 * bpm / 60.0 / f64::from(FS);
        }
        let input = h.input_mut(0);
        input[..n].copy_from_slice(cl);
        input[n..].fill(0.0);
        let input = h.input_mut(1);
        input[..n].copy_from_slice(cr);
        input[n..].fill(0.0);
        h.process(&[]);
        ol.extend_from_slice(&h.outputs()[0][..n]);
        or.extend_from_slice(&h.outputs()[1][..n]);
    }
    (ol, or)
}

fn run(h: &mut PluginHarness<Shiver>, l: &[f32], r: &[f32]) -> (Vec<f32>, Vec<f32>) {
    run_at(h, l, r, None)
}

fn render(set: &[(&str, f64)], l: &[f32], r: &[f32]) -> (Vec<f32>, Vec<f32>) {
    run(&mut harness(set), l, r)
}

fn secs(s: f64) -> usize {
    (s * f64::from(FS)) as usize
}

fn sine(hz: f32, amp: f32, n: usize) -> Vec<f32> {
    (0..n).map(|i| amp * (core::f32::consts::TAU * hz * i as f32 / FS).sin()).collect()
}

fn dc(amp: f32, n: usize) -> Vec<f32> {
    vec![amp; n]
}

fn noise(seed: u32, amp: f32, n: usize) -> Vec<f32> {
    let mut s = seed | 1;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            amp * (s as f32 / u32::MAX as f32 * 2.0 - 1.0)
        })
        .collect()
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v) * f64::from(*v)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-12).log10()
}

/// The level of `hz` in `x` (Hann-windowed DFT bin, sine amplitude).
fn tone(x: &[f32], hz: f64) -> f64 {
    let n = x.len();
    let (mut re, mut im, mut wsum) = (0.0f64, 0.0f64, 0.0f64);
    for (i, v) in x.iter().enumerate() {
        let w = 0.5 - 0.5 * (core::f64::consts::TAU * i as f64 / n as f64).cos();
        let ph = core::f64::consts::TAU * hz * i as f64 / f64::from(FS);
        re += f64::from(*v) * w * ph.cos();
        im += f64::from(*v) * w * ph.sin();
        wsum += w;
    }
    2.0 * (re * re + im * im).sqrt() / wsum
}

/// RMS in consecutive windows of `w` samples.
fn envelope(x: &[f32], w: usize) -> Vec<f64> {
    x.chunks_exact(w).map(rms).collect()
}

/// The sample indices where `x` falls through `level`.
fn falls(x: &[f32], level: f32) -> Vec<usize> {
    x.windows(2).enumerate().filter(|(_, w)| w[0] >= level && w[1] < level).map(|(i, _)| i + 1).collect()
}

/// The mean spacing of `at` (samples).
fn period(at: &[usize]) -> f64 {
    assert!(at.len() >= 2, "too few cycles: {at:?}");
    (at[at.len() - 1] - at[0]) as f64 / (at.len() - 1) as f64
}

#[test]
fn depth_zero_is_bit_exact_in_every_mode_but_bias() {
    let n = secs(0.5);
    let (l, r) = (noise(1, 0.5, n), noise(2, 0.5, n));
    for m in ["AMPLITUDE", "HARMONIC", "PAN", "SPIRAL", "CHOP", "WARBLE"] {
        for extra in [&[][..], &[("shape", 1.0), ("lean", -0.6), ("stereo", 90.0), ("swing", 0.5), ("optical", 1.0), ("sync", 1.0), ("direction", 1.0)][..]] {
            let mut set = vec![("mode", mode(m)), ("depth", 0.0)];
            set.extend_from_slice(extra);
            let (ol, or) = render(&set, &l, &r);
            for i in 0..n {
                assert!(ol[i].to_bits() == l[i].to_bits() && or[i].to_bits() == r[i].to_bits(), "{m} {extra:?}: sample {i}");
            }
        }
    }
}

#[test]
fn amplitude_dips_by_the_depth() {
    let n = secs(2.0);
    let x = sine(1_000.0, 0.5, n);
    for depth in [0.5, 0.75] {
        let (ol, _) = render(&[("mode", 0.0), ("rate", 2.0), ("depth", depth)], &x, &x);
        // Windows of 2 ms: two periods of the tone.
        let env = envelope(&ol[secs(0.25)..], 96);
        let (hi, lo) = (env.iter().cloned().fold(0.0, f64::max), env.iter().cloned().fold(1.0, f64::min));
        let (got, stated) = (db(lo / hi), db(1.0 - depth));
        assert!((got - stated).abs() < 1.0, "depth {depth}: dips {got:.2} dB, stated {stated:.2} dB");
        assert!((db(hi / rms(&x)) - 0.0).abs() < 0.3, "depth {depth}: the top is not unity");
    }
}

#[test]
fn the_free_rate_is_right() {
    let n = secs(3.0);
    let x = dc(1.0, n);
    for hz in [0.7, 3.0, 11.0] {
        let (ol, _) = render(&[("mode", 0.0), ("rate", hz), ("depth", 1.0)], &x, &x);
        let p = period(&falls(&ol, 0.5));
        let want = f64::from(FS) / hz;
        assert!((p - want).abs() / want < 0.002, "{hz} Hz: a period of {p:.1} samples, want {want:.1}");
    }
}

#[test]
fn the_synced_rate_matches_the_note_value() {
    let n = secs(4.0);
    let x = dc(1.0, n);
    // At 120 bpm a beat is 24 000 samples.
    for (division, beats) in [(8.0, 0.5), (9.0, 1.0 / 3.0), (4.0, 1.5), (11.0, 0.25)] {
        let mut h = harness(&[("mode", 0.0), ("sync", 1.0), ("division", division), ("depth", 1.0)]);
        let (ol, _) = run_at(&mut h, &x, &x, Some((120.0, 0.0)));
        let p = period(&falls(&ol, 0.5));
        let want = 24_000.0 * beats;
        assert!((p - want).abs() < 2.0, "division {division}: a period of {p:.1} samples, want {want:.1}");
    }
    // At 90 bpm with no host playing, the host's tempo still counts...
    let mut h = harness(&[("mode", 0.0), ("sync", 1.0), ("division", 5.0), ("depth", 1.0)]);
    h.set_transport(Some(Transport { playing: false, tempo_bpm: Some(90.0), ppq_position: Some(0.0), song_pos_seconds: None }));
    let (ol, _) = run(&mut h, &x, &x);
    let p = period(&falls(&ol, 0.5));
    assert!((p - 32_000.0).abs() < 2.0, "a quarter at 90 bpm: {p:.1} samples");
}

#[test]
fn a_synced_wave_starts_with_the_song_and_sits_on_the_beat() {
    let n = secs(2.0);
    let x = dc(1.0, n);
    // Quarters at 120 bpm: the wave is full on every beat, the dip half
    // way between, from the first sample of the song.
    let mut h = harness(&[("mode", 0.0), ("sync", 1.0), ("division", 5.0), ("depth", 1.0)]);
    let (ol, _) = run_at(&mut h, &x, &x, Some((120.0, 0.0)));
    for beat in 0..3 {
        let at = beat * 24_000;
        assert!(ol[at + 1] > 0.999, "beat {beat}: {}", ol[at + 1]);
        assert!(ol[at + 12_000] < 0.01, "between beats {beat}: {}", ol[at + 12_000]);
    }
    // Started in the middle of a bar (beat 2.5): the dip, at once.
    let mut h = harness(&[("mode", 0.0), ("sync", 1.0), ("division", 5.0), ("depth", 1.0)]);
    let (ol, _) = run_at(&mut h, &x[..secs(0.2)], &x[..secs(0.2)], Some((120.0, 2.5)));
    assert!(ol[10] < 0.01, "a locate mid-beat did not land on the dip: {}", ol[10]);
}

#[test]
fn harmonic_keeps_the_level_while_the_bands_swing_in_antiphase() {
    // Two tones two octaves either side of the 800 Hz crossover.
    let n = secs(3.0);
    let (lo, hi) = (sine(200.0, 0.3, n), sine(3_200.0, 0.3, n));
    let x: Vec<f32> = lo.iter().zip(&hi).map(|(a, b)| a + b).collect();
    let (ol, _) = render(&[("mode", mode("HARMONIC")), ("rate", 1.5), ("depth", 1.0), ("crossover", 800.0)], &x, &x);
    let w = 960; // 20 ms: four periods of 200 Hz.
    let body = &ol[secs(0.5)..];
    let env = envelope(body, w);
    let (top, bottom) = (env.iter().cloned().fold(0.0, f64::max), env.iter().cloned().fold(1.0, f64::min));
    assert!(db(top / bottom) < 1.5, "the level swings {:.2} dB", db(top / bottom));
    let low: Vec<f64> = body.chunks_exact(w).map(|c| tone(c, 200.0)).collect();
    let high: Vec<f64> = body.chunks_exact(w).map(|c| tone(c, 3_200.0)).collect();
    let swing = |v: &[f64]| db(v.iter().cloned().fold(0.0, f64::max) / v.iter().cloned().fold(1.0, f64::min));
    assert!(swing(&low) > 10.0 && swing(&high) > 10.0, "the bands swing {:.1} and {:.1} dB", swing(&low), swing(&high));
    // Antiphase: when one band is up the other is down.
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let (ml, mh) = (mean(&low), mean(&high));
    let cov: f64 = low.iter().zip(&high).map(|(a, b)| (a - ml) * (b - mh)).sum();
    let var = |v: &[f64], m: f64| v.iter().map(|a| (a - m) * (a - m)).sum::<f64>();
    let corr = cov / (var(&low, ml) * var(&high, mh)).sqrt();
    assert!(corr < -0.9, "the bands' correlation is {corr:.2}");
}

#[test]
fn pan_is_equal_power() {
    let n = secs(2.0);
    let x = dc(0.5, n);
    let (ol, or) = render(&[("mode", mode("PAN")), ("rate", 1.0), ("depth", 1.0)], &x, &x);
    for i in 0..n {
        let p = f64::from(ol[i]).powi(2) + f64::from(or[i]).powi(2);
        assert!((p - 0.5).abs() < 0.5 * 0.002, "sample {i}: power {p} (L {} R {})", ol[i], or[i]);
    }
    let (min, max) = (ol.iter().cloned().fold(1.0, f32::min), ol.iter().cloned().fold(0.0, f32::max));
    assert!(min < 0.01 && max > 0.70, "the left only swings {min}..{max}");
}

/// Harmonic levels 2..=8 of a 220 Hz tone, relative to the fundamental.
fn harmonics(x: &[f32]) -> (f64, f64) {
    let f0 = tone(x, 220.0);
    let h2 = tone(x, 440.0) / f0;
    let all = (2..=8).map(|k| (tone(x, 220.0 * k as f64) / f0).powi(2)).sum::<f64>().sqrt();
    (all, h2)
}

#[test]
fn bias_harmonics_rise_with_bias_and_stay_bounded() {
    let n = secs(0.6);
    let x = sine(220.0, 0.5, n);
    let mut last = 0.0;
    for bias in [0.0, 0.5, 1.0] {
        let (ol, _) = render(&[("mode", mode("BIAS")), ("depth", 0.0), ("bias", bias)], &x, &x);
        let (thd, h2) = harmonics(&ol[secs(0.2)..]);
        assert!(thd > last * 1.5, "bias {bias}: distortion {:.1} dB did not rise from {:.1} dB", db(thd), db(last));
        assert!(h2 > 1e-3, "bias {bias}: no even harmonics ({:.1} dB)", db(h2));
        last = thd;
    }
    assert!(db(last) > -26.0, "BIAS 100% is too clean: {:.1} dB", db(last));
    // Everything maxed, a full-scale chord with noise: bounded.
    let x: Vec<f32> = sine(82.0, 0.7, secs(1.0)).iter().zip(noise(3, 0.3, secs(1.0))).map(|(a, b)| a + b).collect();
    let (ol, or) = render(&[("mode", mode("BIAS")), ("depth", 1.0), ("bias", 1.0), ("thump", 1.0), ("rate", 9.0), ("shape", 1.0)], &x, &x);
    let peak = ol.iter().chain(&or).fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(ol.iter().chain(&or).all(|v| v.is_finite()) && peak < 2.0, "peak {peak}");
}

/// Power at `hz` in `x` (Hann-windowed DFT bin).
fn power(x: &[f32], hz: f64) -> f64 {
    tone(x, hz).powi(2)
}

#[test]
fn bias_grit_lands_on_the_harmonics_without_oversampling() {
    // A 3.1 kHz note through the hottest pair, breathing deep (the worst
    // case: its harmonics fold first). ADAA keeps every bin off the
    // harmonics 50 dB under the note, all of them together 45 dB under.
    let f0 = 3_100.0;
    let x = sine(f0 as f32, 0.7, secs(0.6));
    let (ol, _) = render(&[("mode", mode("BIAS")), ("depth", 0.9), ("bias", 1.0), ("rate", 4.0), ("thump", 0.0)], &x, &x);
    let s = &ol[secs(0.2)..secs(0.2) + 16_384];
    let note = power(s, f0);
    let (mut worst, mut off) = (0.0f64, 0.0f64);
    let mut f = 100.0;
    while f < 20_000.0 {
        let k: f64 = f / f0;
        if (k - k.round()).abs() * f0 > 80.0 {
            let p = power(s, f);
            worst = worst.max(p);
            off += p;
        }
        f += 3.0;
    }
    let (spur, floor) = (10.0 * (worst / note).log10(), 10.0 * (off / note).log10());
    assert!(spur < -50.0, "an inharmonic spur at {spur:.1} dB");
    assert!(floor < -45.0, "the inharmonic floor sums to {floor:.1} dB");
}

#[test]
fn bias_dips_a_quiet_note_by_the_depth_and_a_loud_one_pushes_back() {
    let n = secs(2.0);
    let dip = |amp: f32| {
        let x = sine(1_000.0, amp, n);
        let (ol, _) = render(&[("mode", mode("BIAS")), ("rate", 2.0), ("depth", 0.5), ("bias", 0.5), ("thump", 0.0)], &x, &x);
        let env = envelope(&ol[secs(0.25)..], 96);
        db(env.iter().cloned().fold(1.0, f64::min) / env.iter().cloned().fold(0.0, f64::max))
    };
    let (quiet, loud) = (dip(0.01), dip(0.8));
    assert!((quiet - db(0.5)).abs() < 1.5, "a quiet note dips {quiet:.2} dB");
    assert!(loud > quiet + 1.0, "a loud note dips {loud:.2} dB, a quiet one {quiet:.2}: no push back");
}

#[test]
fn spiral_bands_dip_a_fifth_of_a_cycle_apart() {
    // A tone in each band: the inner three at their centres (800 Hz ×
    // 3^(k − 2)), the outer two well past the outer edges (154, 4 157 Hz).
    let centres = [60.0, 266.7, 800.0, 2_400.0, 12_000.0];
    let n = secs(4.5);
    let x: Vec<f32> = (0..n)
        .map(|i| centres.iter().map(|hz| 0.15 * (core::f64::consts::TAU * hz * i as f64 / f64::from(FS)).sin()).sum::<f64>() as f32)
        .collect();
    for (down, sign) in [(0.0, 1.0), (1.0, -1.0)] {
        let (ol, _) = render(&[("mode", mode("SPIRAL")), ("rate", 0.5), ("depth", 0.8), ("crossover", 800.0), ("direction", down)], &x, &x);
        // One cycle (2 s) after settling, in 40 ms windows.
        let body = &ol[secs(2.0)..secs(4.0)];
        let w = 1_920;
        let dips: Vec<f64> = centres
            .iter()
            .map(|hz| {
                let lv: Vec<f64> = body.chunks_exact(w).map(|c| tone(c, *hz)).collect();
                let k = lv.iter().enumerate().min_by(|a, b| a.1.total_cmp(b.1)).map(|(k, _)| k).unwrap();
                (k as f64 + 0.5) / lv.len() as f64
            })
            .collect();
        // The bands overlap (second-order splits), so a tone's dip is
        // pulled a little toward its neighbours' — but they climb in
        // order, about a fifth of a cycle apart.
        let lags: Vec<f64> = (1..centres.len()).map(|b| (sign * (dips[b] - dips[0])).rem_euclid(1.0)).collect();
        let mut last = 0.0;
        for (b, lag) in lags.iter().enumerate() {
            let step = lag - last;
            assert!((0.1..=0.3).contains(&step), "direction {down}: band {} dips {step:.2} of a cycle after band {b} (lags {lags:?})", b + 1);
            last = *lag;
        }
        assert!(last >= 0.65, "direction {down}: the bank spans only {last:.2} of a cycle ({lags:?})");
    }
}

#[test]
fn chop_holds_its_pattern_every_sixteen_steps() {
    // Sixteenths at 120 bpm: a step is 6 000 samples.
    let n = 34 * 6_000;
    let x = dc(1.0, n);
    let mut h = harness(&[("mode", mode("CHOP")), ("sync", 1.0), ("division", 11.0), ("depth", 1.0), ("shape", 1.0)]);
    let (ol, _) = run_at(&mut h, &x, &x, Some((120.0, 0.0)));
    for step in 0..32 {
        let mid = step * 6_000 + 3_000;
        let want = PATTERN[step % 16] as f32;
        assert!((ol[mid] - want).abs() < 1e-4, "step {step}: {} want {want}", ol[mid]);
        // Held: flat across the middle half of the step.
        let held = &ol[step * 6_000 + 1_500..step * 6_000 + 4_500];
        assert!(held.iter().all(|v| (v - want).abs() < 1e-4), "step {step} is not held");
    }
}

#[test]
fn warble_bends_the_pitch_by_its_cents() {
    let n = secs(3.0);
    let x = sine(1_000.0, 0.5, n);
    let (ol, _) = render(&[("mode", mode("WARBLE")), ("rate", 2.0), ("depth", 1.0)], &x, &x);
    // The instantaneous frequency from rising zero crossings, one cycle
    // of the wave (0.5 s) after settling.
    let body = &ol[secs(1.0)..secs(2.0)];
    let ups: Vec<f64> = body
        .windows(2)
        .enumerate()
        .filter(|(_, w)| w[0] < 0.0 && w[1] >= 0.0)
        .map(|(i, w)| i as f64 + f64::from(w[0] / (w[0] - w[1])))
        .collect();
    let cents: Vec<f64> = ups.windows(2).map(|w| 1_200.0 * (f64::from(FS) / (w[1] - w[0]) / 1_000.0).log2()).collect();
    let (hi, lo) = (cents.iter().cloned().fold(-1e9, f64::max), cents.iter().cloned().fold(1e9, f64::min));
    assert!(hi > 0.7 * CENTS && hi < 1.3 * CENTS, "sharpest {hi:.1} cents");
    assert!(lo < -0.7 * CENTS && lo > -1.3 * CENTS, "flattest {lo:.1} cents");
    // ... and the level dips too.
    let env = envelope(body, 96);
    let swing = db(env.iter().cloned().fold(0.0, f64::max) / env.iter().cloned().fold(1.0, f64::min));
    assert!(swing > 20.0, "the level only swings {swing:.1} dB");
}

/// A square wave's (fall, rise) through `gain`: samples from 90% to 10%
/// around its first dip, and from 10% back to 90%.
fn edges(gain: &[f32]) -> (usize, usize) {
    let down = gain.windows(2).position(|w| w[0] >= 0.5 && w[1] < 0.5).expect("a dip");
    let up = gain[down..].windows(2).position(|w| w[0] <= 0.5 && w[1] > 0.5).expect("a swell") + down;
    let last = |to: usize, ok: &dyn Fn(f32) -> bool| gain[..to].iter().rposition(|v| ok(*v)).expect("before");
    let next = |from: usize, ok: &dyn Fn(f32) -> bool| gain[from..].iter().position(|v| ok(*v)).expect("after") + from;
    let fall = next(down, &|v| v <= 0.1) - last(down, &|v| v >= 0.9);
    let rise = next(up, &|v| v >= 0.9) - last(up, &|v| v <= 0.1);
    (fall, rise)
}

#[test]
fn optical_dips_fast_and_swells_back_slowly() {
    let n = secs(2.0);
    let x = dc(1.0, n);
    let set = [("mode", 0.0), ("rate", 2.0), ("depth", 1.0), ("shape", 1.0)];
    let (plain, _) = render(&set, &x, &x);
    let (fall, rise) = edges(&plain[secs(1.0)..]);
    assert!(fall.abs_diff(rise) * 5 < fall.max(rise), "a plain square is lopsided: fall {fall}, rise {rise}");
    let (lit, _) = render(&[set.as_slice(), &[("optical", 1.0)]].concat(), &x, &x);
    let (fall, rise) = edges(&lit[secs(1.0)..]);
    assert!(rise > 3 * fall, "the photocell falls in {fall} samples and rises in {rise}");
}

fn max_step(x: &[f32]) -> f32 {
    x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max)
}

#[test]
fn mode_switches_and_sweeps_do_not_click() {
    let n = 64 * BLOCK * 4;
    let (l, r) = (sine(220.0, 0.5, n), sine(330.0, 0.5, n));
    let bound = 4.0 * max_step(&l).max(max_step(&r));
    let moves: &[(&str, &[f64])] = &[
        ("mode", &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 0.0, 4.0, 1.0, 6.0, 2.0]),
        ("depth", &[0.0, 1.0, 0.3, 1.0, 0.0]),
        ("rate", &[20.0, 0.1, 7.0, 0.5, 15.0]),
        ("shape", &[1.0, 0.0, 0.5, 1.0, 0.2]),
        ("lean", &[-1.0, 1.0, 0.0, 1.0, -1.0]),
        ("stereo", &[180.0, 0.0, 90.0, 180.0, 0.0]),
        ("swing", &[1.0, 0.0, 0.5, 1.0, 0.0]),
        ("sync", &[1.0, 0.0, 1.0, 0.0, 1.0]),
        ("division", &[13.0, 0.0, 9.0, 4.0, 11.0]),
        ("optical", &[1.0, 0.0, 1.0, 0.0, 1.0]),
        ("direction", &[1.0, 0.0, 1.0, 0.0, 1.0]),
        ("crossover", &[3_000.0, 200.0, 900.0, 3_000.0, 200.0]),
        ("bias", &[1.0, 0.0, 0.6, 1.0, 0.0]),
        ("thump", &[1.0, 0.0, 1.0, 0.5, 0.0]),
        ("mix", &[0.0, 1.0, 0.5, 0.0, 1.0]),
        ("output", &[6.0, -6.0, 0.0, 6.0, 0.0]),
    ];
    for start in ["AMPLITUDE", "BIAS", "HARMONIC", "SPIRAL", "CHOP", "WARBLE"] {
        for (name, values) in moves {
            if *name == "mode" && start != "AMPLITUDE" {
                continue;
            }
            let mut h = harness(&[("mode", mode(start)), ("depth", 0.7), ("shape", 0.6), ("sync", 1.0)]);
            let (mut ol, mut or) = (Vec::new(), Vec::new());
            // Whole blocks a move, so the host's clock runs on unbroken.
            let len = n / (values.len() + 1) / BLOCK * BLOCK;
            for (k, (cl, cr)) in l.chunks(len).zip(r.chunks(len)).take(values.len() + 1).enumerate() {
                if k > 0 {
                    h.set(*name, values[k - 1]);
                }
                let (a, b) = run_at(&mut h, cl, cr, Some((120.0, (k * len) as f64 * 2.0 / f64::from(FS))));
                ol.extend(a);
                or.extend(b);
            }
            for out in [&ol, &or] {
                let step = max_step(out);
                assert!(step <= bound, "{start}, moving {name}: a step of {step} (bound {bound})");
            }
        }
    }
}

#[test]
fn silence_in_is_silence_out() {
    let n = secs(1.0);
    let zero = vec![0.0f32; n];
    for m in MODES {
        for set in [&[][..], &[("depth", 1.0), ("shape", 1.0), ("bias", 1.0), ("thump", 1.0), ("rate", 12.0), ("stereo", 180.0), ("output", 24.0)][..]] {
            let mut set = set.to_vec();
            set.push(("mode", mode(m)));
            let (ol, or) = render(&set, &zero, &zero);
            assert!(ol.iter().chain(&or).all(|v| *v == 0.0), "{m} {set:?}");
        }
    }
}
