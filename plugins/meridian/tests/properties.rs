//! Meridian's OWN properties — what a panner and image tool promises,
//! measured through the whole plugin:
//! * Pan C at width 100% is bit-exact, and comes back bit-exact after a move.
//! * Width 0 is a mono sum: L == R.
//! * Hard left silences the right (a point source; and in BALANCE).
//! * Each pan law hits its stated centre attenuation.
//! * Width 200% is the side +6 dB, the mid untouched.
//! * MONO BELOW takes the side out under the cutoff and keeps it above.
//! * TIME PAN delays the far channel by |pan| × ms.
//! * Sweeping any control does not click.
//! * Silence in is silence out, whatever the settings.

use stave_meridian_vst3::Meridian;
use stave_test::PluginHarness;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;

fn harness(set: &[(&str, f64)]) -> PluginHarness<Meridian> {
    set.iter()
        .fold(PluginHarness::<Meridian>::builder().sample_rate(FS).block_size(BLOCK), |b, (n, v)| b.set(n, *v))
        .build()
}

/// Run `l`, `r` through `h`; the outputs.
fn run(h: &mut PluginHarness<Meridian>, l: &[f32], r: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let (mut ol, mut or) = (Vec::with_capacity(l.len()), Vec::with_capacity(l.len()));
    for (cl, cr) in l.chunks(BLOCK).zip(r.chunks(BLOCK)) {
        let n = cl.len();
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

fn render(set: &[(&str, f64)], l: &[f32], r: &[f32]) -> (Vec<f32>, Vec<f32>) {
    run(&mut harness(set), l, r)
}

fn sine(hz: f32, amp: f32, n: usize) -> Vec<f32> {
    (0..n).map(|i| amp * (core::f32::consts::TAU * hz * i as f32 / FS).sin()).collect()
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
    20.0 * x.log10()
}

/// The settled second half.
fn tail(x: &[f32]) -> &[f32] {
    &x[x.len() / 2..]
}

#[test]
fn pan_centre_at_full_width_is_bit_exact() {
    let n = 16 * BLOCK;
    let (l, r) = (noise(1, 0.5, n), noise(2, 0.5, n));
    let (ol, or) = render(&[], &l, &r);
    for i in 0..n {
        assert_eq!((l[i].to_bits(), r[i].to_bits()), (ol[i].to_bits(), or[i].to_bits()), "sample {i}");
    }
}

#[test]
fn a_move_and_back_returns_to_bit_exact() {
    let n = 48_000;
    let (l, r) = (noise(3, 0.5, n), noise(4, 0.5, n));
    let mut h = harness(&[]);
    h.set("pan", 0.7);
    h.set("width", 1.6);
    h.set("law", 3.0);
    run(&mut h, &l[..12_000], &r[..12_000]);
    h.set("pan", 0.0);
    h.set("width", 1.0);
    h.set("law", 1.0);
    let (ol, or) = run(&mut h, &l, &r);
    // Settled well inside a second: the rest is the input itself.
    for i in 24_000..n {
        assert_eq!((l[i].to_bits(), r[i].to_bits()), (ol[i].to_bits(), or[i].to_bits()), "sample {i}");
    }
}

#[test]
fn width_zero_is_a_mono_sum() {
    let n = 8 * BLOCK;
    let (l, r) = (noise(5, 0.5, n), sine(300.0, 0.4, n));
    let (ol, or) = render(&[("width", 0.0)], &l, &r);
    let g = core::f32::consts::FRAC_1_SQRT_2; // −3 dB law: each channel at the middle
    for i in 0..n {
        assert!((ol[i] - or[i]).abs() <= 1e-6, "sample {i}: {} vs {}", ol[i], or[i]);
        assert!((ol[i] - g * (l[i] + r[i])).abs() <= 1e-5, "sample {i}: not the sum");
    }
}

#[test]
fn hard_left_silences_the_right() {
    let n = 8 * BLOCK;
    let x = noise(6, 0.5, n);
    // A point source (width 0) hard left, and BALANCE hard left at full width.
    for set in [&[("pan", -1.0), ("width", 0.0)][..], &[("pan", -1.0), ("mode", 1.0)][..]] {
        let (ol, or) = render(set, &x, &x);
        assert!(or.iter().all(|v| *v == 0.0), "{set:?}: the right is not silent");
        assert!(rms(&ol) > 0.1, "{set:?}: the left went quiet too");
    }
}

#[test]
fn each_law_hits_its_centre_attenuation() {
    let n = 8 * BLOCK;
    let x = sine(1_000.0, 0.5, n);
    let zero = vec![0.0; n];
    for (law, stated) in [(0.0, 0.0), (1.0, -3.0), (2.0, -4.5), (3.0, -6.0)] {
        // One channel as a point source, panned to the middle.
        let (ol, or) = render(&[("width", 0.0), ("law", law)], &x, &zero);
        for out in [&ol, &or] {
            let got = db(rms(tail(out)) / rms(tail(&x)));
            assert!((got - stated).abs() < 0.1, "law {law}: {got:.3} dB, stated {stated} dB");
        }
    }
}

#[test]
fn width_200_doubles_the_side_and_keeps_the_mid() {
    let n = 16 * BLOCK;
    let (m, s) = (sine(440.0, 0.3, n), sine(1_300.0, 0.2, n));
    let l: Vec<f32> = m.iter().zip(&s).map(|(m, s)| m + s).collect();
    let r: Vec<f32> = m.iter().zip(&s).map(|(m, s)| m - s).collect();
    let (ol, or) = render(&[("width", 2.0)], &l, &r);
    let om: Vec<f32> = ol.iter().zip(&or).map(|(l, r)| 0.5 * (l + r)).collect();
    let os: Vec<f32> = ol.iter().zip(&or).map(|(l, r)| 0.5 * (l - r)).collect();
    let side = db(rms(tail(&os)) / rms(tail(&s)));
    let mid = db(rms(tail(&om)) / rms(tail(&m)));
    assert!((side - 6.02).abs() < 0.05, "side {side:.3} dB");
    assert!(mid.abs() < 0.01, "mid {mid:.3} dB");
}

#[test]
fn mono_below_takes_the_side_out_under_the_cutoff() {
    let n = 48_000;
    let side = |hz: f32| {
        let x = sine(hz, 0.4, n);
        let neg: Vec<f32> = x.iter().map(|v| -v).collect();
        let (ol, or) = render(&[("mono below", 200.0)], &x, &neg);
        let os: Vec<f32> = ol.iter().zip(&or).map(|(l, r)| 0.5 * (l - r)).collect();
        db(rms(tail(&os)) / rms(tail(&x)))
    };
    let under = side(100.0);
    assert!(under < -30.0, "an octave under: {under:.1} dB");
    let over = side(800.0);
    assert!(over > -0.1, "two octaves over: {over:.2} dB");
    // The mid is never touched.
    let x = sine(60.0, 0.4, n);
    let (ol, _) = render(&[("mono below", 200.0)], &x, &x);
    assert!(db(rms(tail(&ol)) / rms(tail(&x))).abs() < 0.01);
}

#[test]
fn time_pan_delays_the_far_channel() {
    // Panned halfway right with 1 ms: the left waits 0.5 ms = 24 samples.
    let n = 8 * BLOCK;
    let mut x = vec![0.0f32; n];
    x[1_000] = 1.0;
    let (ol, or) = render(&[("pan", 0.5), ("width", 0.0), ("time pan", 1.0)], &x, &x);
    let peak = |v: &[f32]| v.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).map(|(i, _)| i).unwrap();
    assert_eq!(peak(&or), 1_000, "the near channel waits");
    assert_eq!(peak(&ol), 1_024, "the far channel is not 24 samples late");
    assert!(ol[1_024] > 0.1 && ol[1_023] == 0.0 && ol[1_025] == 0.0, "an integer delay is a clean shift");
}

#[test]
fn sweeping_any_control_does_not_click() {
    let n = 64 * BLOCK;
    let (l, r) = (sine(220.0, 0.5, n), sine(330.0, 0.5, n));
    let max_in = |x: &[f32]| x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let bound = 4.0 * max_in(&l).max(max_in(&r));
    let moves: &[(&str, &[f64])] = &[
        ("pan", &[-1.0, 1.0, 0.0, -0.4, 1.0]),
        ("width", &[0.0, 2.0, 0.5, 1.0, 0.0]),
        ("law", &[0.0, 3.0, 1.0, 2.0, 0.0]),
        ("mode", &[1.0, 0.0, 1.0, 0.0, 1.0]),
        ("time pan", &[2.0, 0.0, 1.0, 2.0, 0.0]),
        ("mono below", &[400.0, 0.0, 100.0, 20.0, 300.0]),
        ("swap", &[1.0, 0.0, 1.0, 0.0, 1.0]),
        ("flip L", &[1.0, 0.0, 1.0, 0.0, 1.0]),
        ("flip R", &[1.0, 0.0, 1.0, 0.0, 1.0]),
        ("mono check", &[1.0, 0.0, 1.0, 0.0, 1.0]),
        ("output", &[6.0, -6.0, 0.0, 6.0, 0.0]),
    ];
    for (name, values) in moves {
        // Off-centre, so pan-sensitive moves (time pan, balance) act.
        let mut h = harness(&[("pan", 0.3)]);
        let (mut ol, mut or) = (Vec::new(), Vec::new());
        for (k, chunk) in l.chunks(n / 8).zip(r.chunks(n / 8)).enumerate() {
            if k > 0 {
                h.set(*name, values[(k - 1) % values.len()]);
            }
            let (a, b) = run(&mut h, chunk.0, chunk.1);
            ol.extend(a);
            or.extend(b);
        }
        for out in [&ol, &or] {
            let step = max_in(out);
            assert!(step <= bound, "{name}: a step of {step} (bound {bound})");
        }
    }
}

#[test]
fn silence_in_is_silence_out() {
    let n = 16 * BLOCK;
    let zero = vec![0.0f32; n];
    for set in [
        &[][..],
        &[("width", 2.0), ("mono below", 400.0), ("time pan", 2.0), ("pan", -0.6), ("output", 24.0)][..],
        &[("mode", 1.0), ("pan", 1.0), ("law", 0.0), ("swap", 1.0), ("flip L", 1.0), ("mono check", 1.0)][..],
    ] {
        let (ol, or) = render(set, &zero, &zero);
        assert!(ol.iter().chain(&or).all(|v| *v == 0.0), "{set:?}");
    }
}
