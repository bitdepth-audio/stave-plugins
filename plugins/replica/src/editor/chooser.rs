//! A file chooser: a glass window naming the loaded file, which drops
//! down every file of its kind in the captures folder (and "none") when
//! clicked. Choosing a row moves the chooser's stepped parameter; the
//! loader turns the step into the file.

use std::sync::Arc;

use stave::face::part::Bake;
use stave::face::{leaf, Area, Gesture, Grab, Labels, MenuList, Part};
use stave::prelude::*;

use crate::library::catalog::{self, Kind};
use crate::library::Shared;
use crate::ReplicaTaps;

pub const CHOOSER_W: f64 = 196.0;
pub const CHOOSER_H: f64 = 46.0;
const WINDOW_H: f64 = 24.0;

pub struct Chooser {
    bind: Bind,
    kind: Kind,
    legend: &'static str,
    shared: Arc<Shared>,
}

impl Chooser {
    pub fn node(bind: Bind, kind: Kind, legend: &'static str, shared: &Arc<Shared>) -> FaceNode {
        leaf(Chooser { bind, kind, legend, shared: shared.clone() }, CHOOSER_W, CHOOSER_H)
    }

    fn window(r: Rect) -> Rect {
        Rect { x: r.x + 4.0, y: r.y + r.h - WINDOW_H - 4.0, w: r.w - 8.0, h: WINDOW_H }
    }

    /// What the window says: the loaded file, or why not.
    fn text(&self) -> (String, bool) {
        let s = self.shared.status();
        let (loaded, error, chosen) = match self.kind {
            Kind::Model => (s.model.as_ref().map(|m| m.name.clone()), s.model_error, s.model_path),
            Kind::Ir => (s.ir.as_ref().map(|i| i.name.clone()), s.ir_error, s.ir_path),
        };
        if error.is_some() {
            let name = chosen.map_or_else(|| "FILE".into(), |p| catalog::display_name(&p));
            return (format!("CAN'T LOAD {name}"), true);
        }
        match (loaded, chosen) {
            (Some(name), _) => (name, false),
            (None, Some(p)) => (format!("LOADING {}", catalog::display_name(&p)), false),
            (None, None) => (catalog::NONE.into(), false),
        }
    }
}

/// `text` cut to fit `chars` characters.
fn fit(text: &str, chars: usize) -> String {
    if text.chars().count() <= chars {
        text.to_string()
    } else {
        let cut: String = text.chars().take(chars.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

impl Part for Chooser {
    fn bake(&self, r: Rect, cx: &mut Bake<'_>) {
        let th = cx.theme;
        let ty = &th.typography;
        bake_window(cx, Self::window(r), 5.0, 3.0);
        let y = r.y + th.line(ty.legend_size) * 0.65;
        cx.scene.text_in(pt(r.x + r.w / 2.0, y), self.legend, ty.legend_size, th.palette.ink, ty.legend);
    }

    fn paint(&self, r: Rect, f: &Frame<'_>, s: &mut Scene) {
        let th = f.theme;
        let ty = &th.typography;
        let win = Self::window(r);
        let (text, bad) = self.text();
        let color = if bad { super::WARN } else { th.palette.phosphor };
        let chars = ((win.w - 30.0) / (ty.value_size * 0.62)) as usize;
        s.text_in(
            pt(win.x + win.w / 2.0 - 6.0, win.y + win.h / 2.0 + ty.value_size * 0.36),
            fit(&text.to_uppercase(), chars),
            ty.value_size,
            color,
            ty.value.tracking(0.04),
        );
        glass_over(f, s, win, 5.0);
        let c = if f.focus.hover { th.palette.accent } else { th.palette.ink_soft };
        let (x, y) = (win.x + win.w - 11.0, win.y + win.h / 2.0);
        s.solid(Path::new().move_to(pt(x - 3.5, y - 1.8)).line_to(pt(x + 3.5, y - 1.8)).line_to(pt(x, y + 2.4)).close(), c);
    }

    fn grabs(&self, r: Rect, _f: &Frame<'_>, out: &mut Vec<Grab>) {
        let win = Self::window(r);
        let labels = match self.kind {
            Kind::Model => Labels(catalog::model_labels),
            Kind::Ir => Labels(catalog::ir_labels),
        };
        out.push(Grab { area: Area::Rect(win), gesture: Gesture::Menu { list: MenuList::Named(self.bind, labels), anchor: win } });
    }

    fn reads(&self) -> Reads {
        Reads::params(&[self.bind]).and_taps(&[ReplicaTaps::STATUS, ReplicaTaps::MODEL, ReplicaTaps::IR])
    }
}
