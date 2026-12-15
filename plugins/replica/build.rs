// Build stamp: every binary knows when it was compiled, and the
// `build` tap reports it, so a bench render can never silently come
// from a stale bundle.
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    println!("cargo:rustc-env=STAVE_BUILD_STAMP={stamp}");
    println!("cargo:rerun-if-changed=/nonexistent-force-restamp");
}
