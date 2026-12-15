//! Ballast's OWN laws — the audible promises, measured. The shared
//! checks prove the plugin is SANE; these prove it is RIGHT.

use stave_ballast_vst3::Ballast;
use stave_test::PluginHarness;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;
/// One second: every test tone is a whole number of hertz, so a
/// one-second projection lands on its bin exactly (no window needed).
const SECOND: usize = 48_000;

fn harness(set: &[(&str, f64)]) -> PluginHarness<Ballast> {
    set.iter()
        .fold(PluginHarness::<Ballast>::builder().sample_rate(FS).block_size(BLOCK), |b, (name, v)| b.set(name, *v))
        .build()
}

fn run(h: &mut PluginHarness<Ballast>, input: &[f32]) -> Vec<f32> {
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

fn render(set: &[(&str, f64)], input: &[f32]) -> Vec<f32> {
    run(&mut harness(set), input)
}

fn sine(freq: f32, amplitude: f32, n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| (core::f64::consts::TAU * f64::from(freq) * i as f64 / f64::from(FS)).sin() as f32 * amplitude)
        .collect()
}

/// The amplitude at `freq` over the LAST second of `x`.
fn magnitude(x: &[f32], freq: f64) -> f64 {
    let start = x.len() - SECOND;
    let w = core::f64::consts::TAU * freq / f64::from(FS);
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for (i, v) in x[start..].iter().enumerate() {
        let t = w * (start + i) as f64;
        s += f64::from(*v) * t.sin();
        c += f64::from(*v) * t.cos();
    }
    2.0 * (s * s + c * c).sqrt() / SECOND as f64
}

fn db(x: f64) -> f64 {
    20.0 * x.max(1e-15).log10()
}

/// H2..H5 of a `fundamental` note in `out`, in dB re the note itself
/// as it leaves.
fn harmonics_dbc(out: &[f32], fundamental: f64) -> [f64; 4] {
    let f = magnitude(out, fundamental);
    [2.0, 3.0, 4.0, 5.0].map(|k| db(magnitude(out, k * fundamental) / f))
}

#[test]
fn intensity_zero_is_flat_within_a_tenth_of_a_db() {
    let freqs = [20.0f32, 31.0, 50.0, 80.0, 125.0, 200.0, 315.0, 500.0, 800.0, 1_250.0, 2_000.0, 3_150.0, 5_000.0, 8_000.0, 12_500.0, 20_000.0];
    let mut worst = 0.0f64;
    for split in [40.0, 90.0, 250.0] {
        for freq in freqs {
            let x = sine(freq, 0.5, 2 * SECOND);
            let out = render(&[("intensity", 0.0), ("original", 0.0), ("freq", split)], &x);
            let error = db(magnitude(&out, f64::from(freq)) / 0.5);
            worst = worst.max(error.abs());
            assert!(error.abs() <= 0.1, "split {split} Hz: {freq} Hz is {error:+.4} dB");
        }
    }
    eprintln!("transparency: worst magnitude error {worst:.2e} dB, 20 Hz–20 kHz, splits 40/90/250 Hz");
}

#[test]
fn a_60_hz_note_grows_harmonics_at_120_180_240_and_300_hz() {
    let x = sine(60.0, 0.5, 2 * SECOND);
    let out = render(&[("freq", 90.0)], &x);
    let h = harmonics_dbc(&out, 60.0);
    eprintln!("60 Hz note, FREQ 90, defaults: H2..H5 {:.1?} dBc", h);
    for (k, v) in h.iter().enumerate() {
        assert!(*v > -30.0, "H{} at {} Hz is only {v:.1} dBc", k + 2, 60 * (k + 2));
    }
    // And without them it was a pure note.
    let dry = render(&[("freq", 90.0), ("intensity", 0.0)], &x);
    for v in harmonics_dbc(&dry, 60.0) {
        assert!(v < -100.0, "intensity 0 grew a harmonic: {v:.1} dBc");
    }
}

#[test]
fn nothing_new_appears_below_freq() {
    // The harmonics alone: the same render with and without them,
    // subtracted (everything else is the same deterministic path).
    let x = sine(60.0, 0.5, 2 * SECOND);
    let with = render(&[("freq", 90.0), ("intensity", 1.0)], &x);
    let without = render(&[("freq", 90.0), ("intensity", 0.0)], &x);
    let added: Vec<f32> = with.iter().zip(&without).map(|(a, b)| a - b).collect();
    let fundamental = magnitude(&without, 60.0);
    let below: f64 = (20..90).map(|f| magnitude(&added, f64::from(f)).powi(2)).sum::<f64>().sqrt();
    let above: f64 = (90..1_000).map(|f| magnitude(&added, f64::from(f)).powi(2)).sum::<f64>().sqrt();
    eprintln!(
        "added below FREQ: {:.1} dBc, above: {:.1} dBc",
        db(below / fundamental),
        db(above / fundamental)
    );
    assert!(db(below / fundamental) < -60.0, "added {:.1} dBc under FREQ", db(below / fundamental));
    assert!(db(above / fundamental) > -12.0, "the harmonics went missing");
}

#[test]
fn harmonic_balance_holds_from_minus_40_to_0_dbfs() {
    let levels = [-40.0f64, -30.0, -20.0, -10.0, 0.0];
    let table: Vec<[f64; 4]> = levels
        .iter()
        .map(|l| {
            let x = sine(60.0, 10f64.powf(l / 20.0) as f32, 2 * SECOND);
            harmonics_dbc(&render(&[("freq", 90.0)], &x), 60.0)
        })
        .collect();
    for k in 0..4 {
        let column: Vec<f64> = table.iter().map(|row| row[k]).collect();
        let mean = column.iter().sum::<f64>() / column.len() as f64;
        let spread = column.iter().map(|v| (v - mean).abs()).fold(0.0, f64::max);
        eprintln!("H{}: {:.2?} dBc across {levels:?} dBFS (±{spread:.3} dB)", k + 2, column);
        assert!(spread <= 1.5, "H{} moves ±{spread:.2} dB with level", k + 2);
    }
}

#[test]
fn character_toward_odd_raises_the_third_over_the_second() {
    let x = sine(60.0, 0.5, 2 * SECOND);
    let lean = |c: f64| {
        let h = harmonics_dbc(&render(&[("freq", 90.0), ("character", c)], &x), 60.0);
        h[1] - h[0]
    };
    let steps: Vec<f64> = [0.1, 0.3, 0.5, 0.7, 0.9].iter().map(|c| lean(*c)).collect();
    eprintln!("H3 − H2 at character 0.1..0.9: {steps:.1?} dB");
    assert!(steps.windows(2).all(|w| w[1] > w[0]), "not monotone: {steps:?}");
    assert!(steps[4] - steps[0] > 12.0, "CHARACTER moved H3/H2 by only {:.1} dB", steps[4] - steps[0]);
}

#[test]
fn original_off_drops_the_low_end_by_40_db() {
    for (tone, need) in [(45.0f32, 40.0), (30.0, 40.0), (60.0, 0.0)] {
        let x = sine(tone, 0.5, 2 * SECOND);
        let on = magnitude(&render(&[("freq", 90.0)], &x), f64::from(tone));
        let off = magnitude(&render(&[("freq", 90.0), ("original", -60.0)], &x), f64::from(tone));
        let drop = db(on / off);
        eprintln!("ORIGINAL −∞, FREQ 90: {tone} Hz drops {drop:.1} dB");
        assert!(drop >= need, "{tone} Hz dropped only {drop:.1} dB");
    }
}

#[test]
fn harmonics_follow_a_decaying_note() {
    // A note dying away (τ = 400 ms): its harmonics fall with it, so the
    // balance a quarter second in is the balance a second in.
    let n = 2 * SECOND;
    let x: Vec<f32> = sine(55.0, 0.8, n)
        .iter()
        .enumerate()
        .map(|(i, v)| v * (-(i as f32) / (0.4 * FS)).exp())
        .collect();
    // Soloed, so the note's own decaying skirt cannot leak into the
    // harmonics' bins; 200 ms windows hold whole cycles of all three.
    let out = render(&[("freq", 90.0), ("solo", 1.0)], &x);
    let window = |from: usize| {
        let w = &out[from..from + 9_600];
        let x = &x[from..from + 9_600];
        let level = |s: &[f32], f: f64| {
            let k = core::f64::consts::TAU * f / f64::from(FS);
            let (a, b) = s.iter().enumerate().fold((0.0, 0.0), |(a, b), (i, v)| {
                let t = k * (from + i) as f64;
                (a + f64::from(*v) * t.sin(), b + f64::from(*v) * t.cos())
            });
            (a * a + b * b).sqrt()
        };
        [db(level(w, 110.0) / level(x, 55.0)), db(level(w, 165.0) / level(x, 55.0))]
    };
    let (early, late) = (window(12_000), window(43_200));
    eprintln!("decaying note: H2/H3 re input at 0.25 s {early:.2?}, at 1 s {late:.2?}");
    for k in 0..2 {
        assert!((early[k] - late[k]).abs() < 1.5, "H{} drifted {:.2} dB as the note decayed", k + 2, late[k] - early[k]);
    }
}

#[test]
fn high_tones_make_no_harmonics() {
    // The generator only ever sees the low band: a 2 kHz tone at the
    // highest split and full intensity comes out untouched (so there is
    // nothing up high to alias).
    let x = sine(2_000.0, 0.5, 2 * SECOND);
    let with = render(&[("freq", 250.0), ("intensity", 1.0)], &x);
    let without = render(&[("freq", 250.0), ("intensity", 0.0)], &x);
    let residual = with.iter().zip(&without).skip(SECOND).map(|(a, b)| f64::from(a - b).powi(2)).sum::<f64>();
    let level = residual / SECOND as f64 / 0.125;
    eprintln!("2 kHz tone, harmonics re input: {:.1} dB", 10.0 * level.max(1e-30).log10());
    assert!(10.0 * level.max(1e-30).log10() < -90.0);
}

#[test]
fn solo_plays_the_harmonics_alone() {
    let x = sine(60.0, 0.5, 2 * SECOND);
    let out = render(&[("freq", 90.0), ("solo", 1.0)], &x);
    let fundamental = magnitude(&out, 60.0);
    let second = magnitude(&out, 120.0);
    eprintln!("solo: 60 Hz {:.1} dB, 120 Hz {:.1} dB re input", db(fundamental / 0.5), db(second / 0.5));
    assert!(db(fundamental / 0.5) < -30.0, "the note leaks into solo: {:.1} dB", db(fundamental / 0.5));
    assert!(db(second / 0.5) > -20.0);
}

#[test]
fn sweeping_any_control_does_not_click() {
    let n = 64 * BLOCK;
    let x: Vec<f32> = sine(55.0, 0.4, n).iter().zip(sine(82.0, 0.3, n)).map(|(a, b)| a + b).collect();
    let max_step = |v: &[f32]| v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let moves: &[(&str, &[f64])] = &[
        ("freq", &[40.0, 250.0, 90.0, 60.0, 180.0]),
        ("intensity", &[1.0, 0.0, 0.6, 1.0, 0.2]),
        ("character", &[1.0, 0.0, 0.5, 1.0, 0.0]),
        ("original", &[-60.0, 0.0, -20.0, -60.0, 0.0]),
        ("solo", &[1.0, 0.0, 1.0, 0.0, 1.0]),
        ("output", &[12.0, -12.0, 0.0, 12.0, 0.0]),
    ];
    for (name, values) in moves {
        // The steadiest the output gets at the loudest of these values.
        let bound = values
            .iter()
            .map(|v| max_step(&render(&[(name, *v), ("intensity", 1.0)], &x)[n / 2..]))
            .fold(0.0f32, f32::max)
            * 1.5;
        let mut h = harness(&[("intensity", 1.0)]);
        let mut out = Vec::new();
        for (k, chunk) in x.chunks(n / 8).enumerate() {
            if k > 0 {
                h.set(*name, values[(k - 1) % values.len()]);
            }
            out.extend(run(&mut h, chunk));
        }
        let step = max_step(&out[BLOCK..]);
        assert!(step <= bound, "{name}: a step of {step} (bound {bound})");
    }
}

#[test]
fn silence_in_is_silence_out() {
    let zero = vec![0.0f32; 16 * BLOCK];
    for set in [&[][..], &[("intensity", 1.0), ("character", 1.0), ("output", 12.0)][..], &[("solo", 1.0)][..]] {
        assert!(render(set, &zero).iter().all(|v| *v == 0.0), "{set:?}");
    }
}

#[test]
fn hostile_input_stays_finite_and_normal() {
    let n = 32 * BLOCK;
    let mut seed = 0x1234_5678u32;
    let mut noise = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32 * 2.0 - 1.0
    };
    let inputs: Vec<Vec<f32>> = vec![
        (0..n).map(|_| noise()).collect(),
        (0..n).map(|i| if i % 4_000 == 0 { 1.0 } else { 0.0 }).collect(),
        vec![1.0; n],
        (0..n).map(|i| if i < n / 2 { 1e-30 } else { 0.0 }).collect(),
    ];
    for x in &inputs {
        let out = render(&[("intensity", 1.0), ("character", 0.5), ("freq", 40.0)], x);
        for (i, v) in out.iter().enumerate() {
            assert!(v.is_finite() && (*v == 0.0 || v.is_normal()), "sample {i}: {v:e}");
        }
    }
}
