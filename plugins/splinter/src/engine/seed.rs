//! A hit's seed, split into independent streams (one per use), so the
//! round robin and each variation axis never read correlated bits.

/// Stream `salt` of `seed`: the splitmix32 finaliser over their mix.
pub fn stream(seed: u32, salt: u32) -> u32 {
    let mut z = seed ^ salt.wrapping_mul(0x9E37_79B9);
    z = (z ^ (z >> 16)).wrapping_mul(0x85EB_CA6B);
    z = (z ^ (z >> 13)).wrapping_mul(0xC2B2_AE35);
    z ^ (z >> 16)
}

/// `x` as a uniform value in [−1, 1).
pub fn bipolar(x: u32) -> f32 {
    (x >> 8) as f32 / (1u32 << 23) as f32 - 1.0
}

/// `x` as a uniform value in [0, 1).
pub fn unit(x: u32) -> f32 {
    (x >> 8) as f32 / (1u32 << 24) as f32
}
