//! The curve in plain words: which parts of the sound Lucid is bringing
//! up and which it is calming, biggest first.

use crate::bands::{centre, BANDS};

/// The regions a person names, and where they end (Hz).
const REGIONS: [(&str, f64); 4] = [("lows", 250.0), ("mids", 2_000.0), ("upper mids", 6_000.0), ("highs", f64::INFINITY)];
/// A region's average move under this (dB) is not worth a word.
const QUIET_DB: f64 = 0.4;

/// The curve (dB per band) in words: "Bringing up the mids, calming the
/// highs"; "Sounds balanced" when nothing moves.
pub fn describe(curve: &[f32]) -> String {
    let mut moves: Vec<(&str, f64)> = Vec::new();
    let mut lo = 0.0;
    for (name, hi) in REGIONS {
        let ks: Vec<usize> = (0..BANDS.min(curve.len())).filter(|&k| centre(k) >= lo && centre(k) < hi).collect();
        lo = hi;
        if ks.is_empty() {
            continue;
        }
        let avg = ks.iter().map(|&k| f64::from(curve[k])).sum::<f64>() / ks.len() as f64;
        // A narrow move counts too: half the region's peak.
        let peak = ks.iter().map(|&k| f64::from(curve[k])).fold(0.0f64, |m, g| if g.abs() > m.abs() { g } else { m });
        let v = if (0.5 * peak).abs() > avg.abs() { 0.5 * peak } else { avg };
        if v.abs() >= QUIET_DB {
            moves.push((name, v));
        }
    }
    let list = |up: bool| -> Vec<&str> {
        let mut m: Vec<&(&str, f64)> = moves.iter().filter(|(_, v)| (*v > 0.0) == up).collect();
        m.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
        m.iter().take(2).map(|(n, _)| *n).collect()
    };
    let join = |names: Vec<&str>| names.iter().map(|n| format!("the {n}")).collect::<Vec<_>>().join(" and ");
    let (up, down) = (list(true), list(false));
    let mut parts = Vec::new();
    if !up.is_empty() {
        parts.push(format!("bringing up {}", join(up)));
    }
    if !down.is_empty() {
        parts.push(format!("calming {}", join(down)));
    }
    if parts.is_empty() {
        return "Sounds balanced".into();
    }
    let mut s = parts.join(", ");
    s[..1].make_ascii_uppercase();
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(f: impl Fn(f64) -> f32) -> Vec<f32> {
        (0..BANDS).map(|k| f(centre(k))).collect()
    }

    #[test]
    fn it_names_what_goes_up_and_what_comes_down() {
        assert_eq!(describe(&[0.0; BANDS]), "Sounds balanced");
        let c = curve(|hz| if (300.0..1_500.0).contains(&hz) { 3.0 } else if hz > 6_000.0 { -2.0 } else { 0.0 });
        assert_eq!(describe(&c), "Bringing up the mids, calming the highs");
        let c = curve(|hz| if hz < 200.0 { -4.0 } else { 0.0 });
        assert_eq!(describe(&c), "Calming the lows");
    }
}
