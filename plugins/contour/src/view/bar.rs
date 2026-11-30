//! The band bar, under the spectrum: a chip per band in use (click to
//! select it, × to delete it), a + in the first empty slot to add one,
//! and the display's scale on the right.
//!
//! ```text
//!   BANDS  [● 1 ×][● 2 ×][● 3 ×][● 4 ×][+ ADD]            SCALE ±6 ±12 ±24 ±30
//! ```

use stave::face::part::Bake;
use stave::face::{leaf, Area, Gesture, Grab, Part};
use stave::prelude::*;

use super::flat::{alpha, fill_rect, frame_rect, AMBER, DIM, GROUND, INK, LINE, LINE_HI, RAISE, WELL};
use super::{BAND_KEY, COLORS, SCALE_KEY};
use crate::params::BANDS;

pub const BAR_H: f64 = 26.0;
const LEAD: f64 = 56.0;
const CHIP_W: f64 = 58.0;
const CHIP_GAP: f64 = 6.0;
const CHIP_H: f64 = 22.0;
/// The × at a chip's right end.
const CROSS_W: f64 = 18.0;
const SCALE_W: f64 = 40.0;
/// The scale buttons left to right, as SCALE pages.
const SCALE_ORDER: [u32; 4] = [1, 0, 2, 3];
const SCALE_NAMES: [&str; 4] = ["±6", "±12", "±24", "±30"];
const NUMBERS: [&str; BANDS] = ["1", "2", "3", "4", "5", "6", "7", "8"];

pub struct Bar {
    used: [Bind; BANDS],
}

impl Bar {
    pub fn node(used: [Bind; BANDS], w: f64) -> FaceNode {
        leaf(Bar { used }, w, BAR_H).id("bands")
    }

    fn chip(r: Rect, k: usize) -> Rect {
        Rect { x: r.x + LEAD + (CHIP_W + CHIP_GAP) * k as f64, y: r.y + (BAR_H - CHIP_H) / 2.0, w: CHIP_W, h: CHIP_H }
    }

    fn select_area(c: Rect) -> Rect {
        Rect { w: c.w - CROSS_W, ..c }
    }

    fn cross_area(c: Rect) -> Rect {
        Rect { x: c.x + c.w - CROSS_W, w: CROSS_W, ..c }
    }

    fn scale_button(r: Rect, i: usize) -> Rect {
        let x0 = r.x + r.w - SCALE_W * 4.0;
        Rect { x: x0 + SCALE_W * i as f64, y: r.y + (BAR_H - CHIP_H) / 2.0, w: SCALE_W, h: CHIP_H }
    }

    fn used(&self, f: &Frame<'_>, k: usize) -> bool {
        f.value(self.used[k]) >= 0.5
    }

    fn first_free(&self, f: &Frame<'_>) -> Option<usize> {
        (0..BANDS).find(|&k| !self.used(f, k))
    }
}

impl Part for Bar {
    fn bake(&self, r: Rect, cx: &mut Bake<'_>) {
        let ty = &cx.theme.typography;
        let left = ty.caption.align(TextAlign::Left);
        let y = r.y + BAR_H / 2.0 + 3.0;
        cx.scene.text_in(pt(r.x + 2.0, y), "BANDS", ty.caption_size, DIM, left);
        let x0 = Self::scale_button(r, 0).x;
        cx.scene.text_in(pt(x0 - 8.0, y), "SCALE", ty.caption_size, DIM, ty.caption.align(TextAlign::Right));
    }

    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        let ty = &f.theme.typography;
        let selected = f.page(BAND_KEY) as usize;
        let free = self.first_free(f);
        for k in 0..BANDS {
            let c = Self::chip(r, k);
            let mid = c.y + c.h / 2.0;
            if self.used(f, k) {
                fill_rect(s, c, if k == selected { RAISE } else { WELL });
                frame_rect(s, c, if k == selected { LINE_HI } else { LINE });
                s.solid(Path::circle(pt(c.x + 11.0, mid), 3.5), COLORS[k]);
                s.text_in(pt(c.x + 24.0, mid + 3.5), NUMBERS[k], ty.value_size, if k == selected { INK } else { DIM }, ty.value);
                let x = Self::cross_area(c);
                s.stroke(Path::new().move_to(pt(x.x, c.y + 4.0)).line_to(pt(x.x, c.y + c.h - 4.0)), Stroke::new(LINE, 1.0));
                s.text_in(pt(x.x + x.w / 2.0, mid + 3.5), "×", ty.value_size, DIM, ty.value);
            } else if Some(k) == free {
                fill_rect(s, c, alpha(AMBER, 0.12));
                frame_rect(s, c, alpha(AMBER, 0.6));
                s.text_in(pt(c.x + c.w / 2.0, mid + 3.0), "+ ADD", ty.caption_size + 0.5, AMBER, ty.caption);
            }
        }
        let scale = f.page(SCALE_KEY);
        for (i, page) in SCALE_ORDER.iter().enumerate() {
            let b = Self::scale_button(r, i);
            let on = *page == scale;
            fill_rect(s, Rect { x: b.x + 0.5, w: b.w - 1.0, ..b }, if on { AMBER } else { WELL });
            s.text_in(pt(b.x + b.w / 2.0, b.y + b.h / 2.0 + 3.0), SCALE_NAMES[i], ty.caption_size + 0.5, if on { GROUND } else { DIM }, ty.caption);
        }
        let first = Self::scale_button(r, 0);
        frame_rect(s, Rect { w: SCALE_W * 4.0, ..first }, LINE);
    }

    fn grabs(&self, r: Rect, f: &Frame<'_>, out: &mut Vec<Grab>) {
        let free = self.first_free(f);
        for k in 0..BANDS {
            let c = Self::chip(r, k);
            if self.used(f, k) {
                out.push(Grab { area: Area::Rect(Self::select_area(c)), gesture: Gesture::Page { key: BAND_KEY, page: k as u32 } });
                out.push(Grab { area: Area::Rect(Self::cross_area(c)), gesture: Gesture::Latch { bind: self.used[k] } });
            } else if Some(k) == free {
                out.push(Grab { area: Area::Rect(c), gesture: Gesture::Latch { bind: self.used[k] } });
            }
        }
        for (i, page) in SCALE_ORDER.iter().enumerate() {
            out.push(Grab { area: Area::Rect(Self::scale_button(r, i)), gesture: Gesture::Page { key: SCALE_KEY, page: *page } });
        }
    }

    fn reads(&self) -> Reads {
        Reads::params(&self.used)
    }
}
