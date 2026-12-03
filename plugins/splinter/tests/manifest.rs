//! The license gate: every bundled sample has an accepted-license
//! manifest row with its sha256, and the gate build.rs runs refuses
//! anything else (proven on scratch copies of the samples directory).

#[path = "../build/manifest.rs"]
mod manifest;

use std::fs;
use std::path::{Path, PathBuf};

use stave_splinter_vst3::library;

fn samples() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples")
}

#[test]
fn every_bundled_sample_has_an_accepted_license_row() {
    let files = manifest::verify(&samples()).unwrap_or_else(|e| panic!("{e}"));
    let rows = manifest::read_manifest(&samples()).expect("manifest.csv");
    let bundled: Vec<&str> = library::BUNDLED.iter().map(|(p, _)| *p).collect();
    assert_eq!(files, bundled, "the binary embeds exactly the verified files");
    for f in &files {
        let row = &rows[f];
        assert!(manifest::ACCEPTED.contains(&row.license.as_str()), "{f}: {}", row.license);
        assert!(row.url.starts_with("https://"), "{f}: {}", row.url);
    }
}

#[test]
fn the_sha256_is_sha256() {
    assert_eq!(manifest::sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    assert_eq!(manifest::sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    let long = vec![b'a'; 1_000];
    assert_eq!(manifest::sha256_hex(&long), "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3");
}

/// A scratch copy of the manifest, credits and one sample, edited by `f`.
fn scratch(name: &str, f: impl FnOnce(&Path, &mut String)) -> Result<Vec<String>, String> {
    let dir = std::env::temp_dir().join(format!("splinter-manifest-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("sticks")).expect("scratch dir");
    let src = samples();
    let text = fs::read_to_string(src.join("manifest.csv")).expect("manifest.csv");
    let mut lines: Vec<&str> = text.lines().take(1).collect();
    lines.extend(text.lines().filter(|l| l.starts_with("sticks/sticks_v1_rr1.wav,")));
    let mut manifest = lines.join("\n") + "\n";
    fs::copy(src.join("sticks/sticks_v1_rr1.wav"), dir.join("sticks/sticks_v1_rr1.wav")).expect("copy a sample");
    fs::copy(src.join("CREDITS.md"), dir.join("CREDITS.md")).expect("copy credits");
    f(&dir, &mut manifest);
    fs::write(dir.join("manifest.csv"), manifest).expect("write manifest");
    let result = manifest::verify(&dir);
    let _ = fs::remove_dir_all(&dir);
    result
}

#[test]
fn the_gate_accepts_a_clean_copy() {
    assert_eq!(scratch("clean", |_, _| {}), Ok(vec!["sticks/sticks_v1_rr1.wav".to_string()]));
}

#[test]
fn the_gate_refuses_a_sample_without_a_row() {
    let err = scratch("norow", |dir, _| {
        fs::copy(dir.join("sticks/sticks_v1_rr1.wav"), dir.join("sticks/sticks_v9_rr1.wav")).expect("copy");
    })
    .expect_err("an unlisted sample is refused");
    assert!(err.contains("sticks/sticks_v9_rr1.wav: no manifest row"), "{err}");
}

#[test]
fn the_gate_refuses_an_unaccepted_license() {
    for bad in ["CC-BY-SA-4.0", "CC-BY-NC-4.0", "royalty-free", ""] {
        let err = scratch("license", |_, m| *m = m.replace(",CC0-1.0,", &format!(",{bad},")))
            .expect_err("an unaccepted license is refused");
        assert!(err.contains("is not accepted"), "{bad}: {err}");
    }
}

#[test]
fn the_gate_refuses_a_changed_file() {
    let err = scratch("sha", |dir, _| {
        let p = dir.join("sticks/sticks_v1_rr1.wav");
        let mut bytes = fs::read(&p).expect("read");
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        fs::write(&p, bytes).expect("write");
    })
    .expect_err("a file that is not the manifest's is refused");
    assert!(err.contains("does not match"), "{err}");
}

#[test]
fn the_gate_refuses_a_row_without_its_file() {
    let err = scratch("nofile", |dir, _| {
        fs::remove_file(dir.join("sticks/sticks_v1_rr1.wav")).expect("remove");
    })
    .expect_err("a dangling row is refused");
    assert!(err.contains("manifest row without a file"), "{err}");
}
