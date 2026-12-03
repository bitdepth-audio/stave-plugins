//! Refuses to build unless every bundled sample has an accepted-license
//! manifest row with a matching sha256 (build/manifest.rs), then embeds
//! the accepted samples in the binary (src/library.rs reads them).

#[path = "build/manifest.rs"]
mod manifest;

use std::fmt::Write as _;
use std::path::PathBuf;

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let samples = root.join("samples");
    println!("cargo:rerun-if-changed=samples");
    println!("cargo:rerun-if-changed=build/manifest.rs");
    let files = match manifest::verify(&samples) {
        Ok(files) => files,
        Err(problems) => panic!(
            "Splinter's samples do not all match their accepted-license manifest rows:\n{problems}\n\
             (the one-shots are not in git: scripts/splinter-samples.sh rebuilds them from their sources)"
        ),
    };
    let mut out = String::from("pub static BUNDLED: &[(&str, &[u8])] = &[\n");
    for f in &files {
        let abs = samples.join(f);
        writeln!(out, "    ({f:?}, include_bytes!({:?})),", abs.display().to_string()).expect("write to a String");
    }
    out.push_str("];\n");
    let dest = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets OUT_DIR")).join("bundled.rs");
    std::fs::write(dest, out).expect("write bundled.rs");
}
