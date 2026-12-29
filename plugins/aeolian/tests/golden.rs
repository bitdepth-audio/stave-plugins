//! Aeolian's rendered samples are pinned: moving its string loop and
//! drift into `bowcore` (Rosin step 1) must not change one bit. The
//! hashes were recorded on stave-plugins main f5e81fc, before the move,
//! on Linux x86_64 (libm's `exp`/`powf` differ by platform, so other
//! targets only check the render is finite; `bowcore`'s own oracle test
//! covers the primitives everywhere).

use stave_aeolian_vst3::Aeolian;
use stave_test::PluginHarness;

const FS: f32 = 48_000.0;
const BLOCK: usize = 256;

fn render(set: &[(&str, f64)], input: &[f32]) -> Vec<f32> {
    let mut h = set
        .iter()
        .fold(PluginHarness::<Aeolian>::builder().sample_rate(FS).block_size(BLOCK), |b, (n, v)| b.set(n, *v))
        .build();
    let mut out = Vec::with_capacity(2 * input.len());
    for chunk in input.chunks(BLOCK) {
        for ch in h.inputs_mut() {
            ch[..chunk.len()].copy_from_slice(chunk);
            ch[chunk.len()..].fill(0.0);
        }
        h.process(&[]);
        out.extend_from_slice(&h.outputs()[0][..chunk.len()]);
        out.extend_from_slice(&h.outputs()[1][..chunk.len()]);
    }
    out
}

/// A three-note pluck chord over a little noise.
fn input() -> Vec<f32> {
    let mut s = 0x1234_5678u32;
    (0..(FS * 2.0) as usize)
        .map(|i| {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            let t = i as f32 / FS;
            let env = if t < 0.8 { (-t * 3.0).exp() } else { 0.0 };
            let w = 2.0 * std::f32::consts::PI * t;
            let chord = (220.0 * w).sin() + 0.7 * (277.18 * w).sin() + 0.5 * (329.63 * w).sin();
            0.2 * env * chord + 0.01 * (s as f32 / u32::MAX as f32 * 2.0 - 1.0)
        })
        .collect()
}

/// FNV-1a over the samples' bits.
fn hash(x: &[f32]) -> u64 {
    x.iter().fold(0xcbf2_9ce4_8422_2325, |h, v| {
        v.to_bits().to_le_bytes().iter().fold(h, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
    })
}

/// A case: its name, the parameters it sets and its pinned hash.
type Case = (&'static str, &'static [(&'static str, f64)], u64);

const CASES: [Case; 3] = [
    ("default", &[("mix", 1.0)], 0x169c_a05c_2d37_fcc9),
    ("drift and sway", &[("mix", 1.0), ("drift", 1.0), ("sway", 1.0), ("tone", 0.8), ("register", 1.0)], 0x6dda_9fd5_cef5_041f),
    ("self-oscillating", &[("mix", 1.0), ("wind", 1.0), ("sustain", 1.0), ("drift", 0.5)], 0x78b2_e3b5_464d_77f8),
];

#[test]
fn renders_are_bit_identical_to_main_before_bowcore() {
    let input = input();
    let mut got = Vec::new();
    for (name, set, want) in CASES {
        let out = render(set, &input);
        assert!(out.iter().all(|x| x.is_finite()), "{name}: non-finite output");
        let h = hash(&out);
        got.push(format!("{name}: {h:#018x}"));
        if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            assert_eq!(h, want, "{name}: render changed; all: {got:?}");
        }
    }
}
