//! Golden renders: every articulation at a soft and a hard velocity,
//! through the default kit (room, variation and all), reduced to a 10 ms
//! RMS envelope and held against tests/golden/renders.csv. A sample
//! rebuild, a voice change or a bus change that moves any of them fails
//! here; when the move is intended, re-bless and review the diff:
//!
//! ```sh
//! SPLINTER_BLESS=1 cargo test -p stave-splinter-vst3 --test golden
//! ```

use std::fmt::Write as _;
use std::path::PathBuf;

use stave::prelude::*;
use stave_splinter_vst3::kit::ARTICULATIONS;
use stave_splinter_vst3::Splinter;
use stave_test::PluginHarness;

const RATE: f32 = 48_000.0;
const WINDOW: usize = 480;
const WINDOWS: usize = 60;
const VELOCITIES: [f64; 2] = [0.45, 0.95];
/// Envelope tolerance, dB, where the golden is above the floor.
const TOLERANCE_DB: f32 = 0.5;
const FLOOR_DB: f32 = -90.0;

fn envelope(key: i16, velocity: f64) -> Vec<f32> {
    let mut h = PluginHarness::<Splinter>::builder().sample_rate(RATE).block_size(128).build();
    let out = h.run(WINDOW * WINDOWS, &[Event::note(0, NoteEvent::on(key, velocity))]);
    (0..WINDOWS)
        .map(|w| {
            let s = w * WINDOW;
            let p: f32 = (s..s + WINDOW).map(|i| out[0][i].powi(2) + out[1][i].powi(2)).sum::<f32>() / (2 * WINDOW) as f32;
            (10.0 * (p + 1e-30).log10()).max(-140.0)
        })
        .collect()
}

fn renders() -> Vec<(String, Vec<f32>)> {
    ARTICULATIONS
        .iter()
        .flat_map(|a| VELOCITIES.iter().map(move |&v| (format!("{}@{v}", a.id), envelope(a.key, v))))
        .collect()
}

#[test]
fn every_articulation_renders_as_blessed() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden/renders.csv");
    let now = renders();
    if std::env::var_os("SPLINTER_BLESS").is_some() {
        let mut s = String::from("# articulation@velocity, then the 10 ms RMS envelope (dB) of the first 600 ms\n");
        for (name, env) in &now {
            let cols: Vec<String> = env.iter().map(|x| format!("{x:.2}")).collect();
            writeln!(s, "{name},{}", cols.join(",")).expect("write to a String");
        }
        std::fs::create_dir_all(path.parent().expect("tests/golden")).expect("create tests/golden");
        std::fs::write(&path, s).expect("write the goldens");
        return;
    }
    let text = std::fs::read_to_string(&path).expect("tests/golden/renders.csv (bless with SPLINTER_BLESS=1)");
    let golden: Vec<(String, Vec<f32>)> = text
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let mut it = l.split(',');
            let name = it.next().expect("a name").to_string();
            (name, it.map(|x| x.parse().expect("a dB value")).collect())
        })
        .collect();
    assert_eq!(golden.len(), now.len(), "articulations or velocities changed: re-bless");
    let mut failures = Vec::new();
    for ((gn, g), (nn, n)) in golden.iter().zip(&now) {
        assert_eq!(gn, nn);
        for (w, (a, b)) in g.iter().zip(n).enumerate() {
            if a.max(*b) > FLOOR_DB && (a - b).abs() > TOLERANCE_DB {
                failures.push(format!("{gn} at {} ms: golden {a:.2} dB, now {b:.2} dB", w * 10));
                break;
            }
        }
    }
    assert!(failures.is_empty(), "renders moved:\n{}", failures.join("\n"));
}
