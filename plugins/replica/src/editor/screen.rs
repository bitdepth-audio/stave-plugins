//! The screen: what is loaded and how well it learned. Left, the model —
//! its name, architecture, size, trained rate and validation ESR, and
//! the capture's send level; right, the impulse response — its name,
//! length and channels — and the drive meter, the signal into the model
//! against the capture's send level.

use std::sync::Arc;

use stave::face::part::Bake;
use stave::face::{leaf, Part};
use stave::prelude::*;

use crate::library::{IrInfo, ModelInfo, Shared};
use crate::ReplicaTaps;

pub const SCREEN_W: f64 = 360.0;
pub const SCREEN_H: f64 = 120.0;
const LIP: f64 = 5.0;
/// The drive meter's span, dBFS.
const METER_FLOOR: f64 = -48.0;
const METER_TOP: f64 = 6.0;

pub struct Screen {
    shared: Arc<Shared>,
}

impl Screen {
    pub fn node(shared: &Arc<Shared>) -> FaceNode {
        leaf(Screen { shared: shared.clone() }, SCREEN_W + 2.0 * LIP, SCREEN_H + 2.0 * LIP)
    }

    fn glass(r: Rect) -> Rect {
        Rect { x: r.x + LIP, y: r.y + LIP, w: r.w - 2.0 * LIP, h: r.h - 2.0 * LIP }
    }
}

fn alpha(c: Color, a: f64) -> Color {
    Color::rgba(c.r, c.g, c.b, c.a * a)
}

fn fit(text: &str, chars: usize) -> String {
    if text.chars().count() <= chars {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(chars.saturating_sub(1)).collect::<String>())
    }
}

/// "48 kHz", "44.1 kHz".
fn khz(rate: f32) -> String {
    let k = rate / 1000.0;
    if (k - k.round()).abs() < 0.05 {
        format!("{k:.0} KHZ")
    } else {
        format!("{k:.1} KHZ")
    }
}

fn model_lines(m: &ModelInfo, host_rate: f32) -> [String; 3] {
    let size = m.size.as_ref().map_or(String::new(), |s| format!(" · {s}"));
    let arch = format!("{}{size} · {}", m.architecture, khz(m.sample_rate));
    let esr = m.validation_esr.map_or_else(|| "ESR —".into(), |e| format!("ESR {e:.4}"));
    let cal = if host_rate > 0.0 && (host_rate - m.sample_rate).abs() > 0.5 {
        format!("RUNS AT {}", khz(host_rate))
    } else {
        m.send_dbfs.map_or_else(|| "SEND LEVEL —".into(), |d| format!("SEND {d:+.1} DBFS"))
    };
    [arch, esr, cal]
}

fn ir_lines(i: &IrInfo) -> [String; 2] {
    let chans = if i.channels >= 2 { "STEREO" } else { "MONO" };
    let cut = if i.truncated { " · CUT" } else { "" };
    [format!("{:.2} S · {chans}{cut}", i.seconds), khz(i.sample_rate)]
}

impl Part for Screen {
    fn bake(&self, r: Rect, cx: &mut Bake<'_>) {
        let g = Self::glass(r);
        bake_window(cx, g, 7.0, LIP);
        let ink = alpha(cx.theme.palette.phosphor, 0.18);
        let mid = g.x + g.w * 0.56;
        cx.scene.solid(Path::rect(pt(mid, g.y + 12.0), 1.0, g.h - 24.0), ink);
    }

    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        let th = f.theme;
        let ty = &th.typography;
        let ph = th.palette.phosphor;
        let g = Self::glass(r);
        let status = self.shared.status();
        let host_rate = self.shared.rate();
        let left = ty.caption.align(TextAlign::Left);
        let mono = ty.value.align(TextAlign::Left);
        let big = Font::new(Family::Sans, 650).tracking(0.06).align(TextAlign::Left);
        let (x0, x1) = (g.x + 14.0, g.x + g.w * 0.56 + 14.0);
        let col0 = ((g.w * 0.56 - 28.0) / 6.4) as usize;
        let col1 = ((g.w * 0.44 - 28.0) / 6.4) as usize;

        // The model.
        s.text_in(pt(x0, g.y + 18.0), "MODEL", ty.caption_size, alpha(ph, 0.55), left);
        match (&status.model, &status.model_error) {
            (_, Some(e)) => {
                s.text_in(pt(x0, g.y + 40.0), "LOAD FAILED", 13.0, super::WARN, big);
                s.text_in(pt(x0, g.y + 60.0), fit(&e.to_uppercase(), col0), 7.5, alpha(super::WARN, 0.8), mono);
            }
            (Some(m), None) => {
                s.text_in(pt(x0, g.y + 40.0), fit(&m.name.to_uppercase(), col0 * 10 / 13), 13.0, ph, big);
                let [arch, esr, cal] = model_lines(m, host_rate);
                s.text_in(pt(x0, g.y + 60.0), arch, ty.value_size, alpha(ph, 0.8), mono);
                s.text_in(pt(x0, g.y + 80.0), esr, 12.0, ph, mono);
                s.text_in(pt(x0, g.y + 98.0), cal, ty.value_size, alpha(ph, 0.7), mono);
            }
            (None, None) => {
                s.text_in(pt(x0, g.y + 40.0), "NO MODEL", 13.0, alpha(ph, 0.45), big);
                s.text_in(pt(x0, g.y + 60.0), "CHOOSE ONE ABOVE", ty.value_size, alpha(ph, 0.4), mono);
            }
        }

        // The response.
        s.text_in(pt(x1, g.y + 18.0), "IMPULSE", ty.caption_size, alpha(ph, 0.55), left);
        match (&status.ir, &status.ir_error) {
            (_, Some(e)) => {
                s.text_in(pt(x1, g.y + 40.0), "LOAD FAILED", 11.0, super::WARN, big);
                s.text_in(pt(x1, g.y + 56.0), fit(&e.to_uppercase(), col1), 7.5, alpha(super::WARN, 0.8), mono);
            }
            (Some(i), None) => {
                s.text_in(pt(x1, g.y + 40.0), fit(&i.name.to_uppercase(), col1 * 10 / 12), 11.0, ph, big);
                let [len, rate] = ir_lines(i);
                s.text_in(pt(x1, g.y + 56.0), len, ty.value_size, alpha(ph, 0.8), mono);
                s.text_in(pt(x1, g.y + 70.0), rate, ty.value_size, alpha(ph, 0.6), mono);
            }
            (None, None) => {
                s.text_in(pt(x1, g.y + 40.0), "NO IR", 11.0, alpha(ph, 0.45), big);
            }
        }

        // The drive meter: the signal into the model, dBFS, with the
        // capture's send level marked.
        let (mx, my, mw, mh) = (x1, g.y + g.h - 26.0, g.x + g.w - 14.0 - x1, 6.0);
        let to_x = |db: f64| mx + ((db - METER_FLOOR) / (METER_TOP - METER_FLOOR)).clamp(0.0, 1.0) * mw;
        s.text_in(pt(mx, my - 5.0), "DRIVE", ty.caption_size, alpha(ph, 0.55), left);
        s.solid(Path::rect(pt(mx, my), mw, mh), alpha(ph, 0.12));
        let drive = f.tap(ReplicaTaps::DRIVE).max(1e-9);
        let db = 20.0 * drive.log10();
        s.solid(Path::rect(pt(mx, my), to_x(db) - mx, mh), if db > -0.5 { super::WARN } else { ph });
        if let Some(send) = status.model.as_ref().and_then(|m| m.send_dbfs) {
            let x = to_x(f64::from(send));
            s.solid(Path::rect(pt(x - 0.75, my - 3.0), 1.5, mh + 6.0), th.palette.ink);
        }
        let right = ty.caption.align(TextAlign::Right);
        s.text_in(pt(mx + mw, my - 5.0), if db < METER_FLOOR { "—".to_string() } else { format!("{db:+.0} DBFS") }, ty.caption_size, alpha(ph, 0.55), right);
        glass_over(f, s, g, 7.0);
    }

    fn reads(&self) -> Reads {
        Reads::taps(&[ReplicaTaps::STATUS, ReplicaTaps::MODEL, ReplicaTaps::IR, ReplicaTaps::DRIVE])
    }

    fn id(&self) -> Option<PartId> {
        Some(PartId::Name("screen"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_read_as_people_say_them() {
        assert_eq!(khz(48_000.0), "48 KHZ");
        assert_eq!(khz(44_100.0), "44.1 KHZ");
    }
}
