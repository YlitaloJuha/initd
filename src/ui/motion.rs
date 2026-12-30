//! Every movement in the interface starts here, so that the same thing moves
//! the same way everywhere, and Reduce motion stops all of it.
//!
//! `guard` fails when a screen brings its own version instead.

pub(super) mod bar;
pub(super) mod dialog;
pub(super) mod dots;
pub(super) mod glide;
#[cfg(test)]
mod guard;
pub(super) mod page;
pub(super) mod reorder;
pub(super) mod slider;
pub(super) mod tooltip;

use super::*;
use egui::{Color32, Id, Shape, epaint::shape_transform::adjust_colors};

/// A small answer to the pointer, such as a card that lifts.
pub(super) const TOUCH: f32 = 0.07;
/// Something that shows or hides in its place.
pub(super) const SHOW: f32 = 0.12;

/// False under Reduce motion. Then a change is there at once, and a sign that
/// something runs stands still.
pub(super) fn on(ctx: &Context) -> bool {
    ctx.style().animation_time > 0.
}

/// How far something is shown, from 0 to 1. It asks for frames only on the way.
pub(super) fn shown(ctx: &Context, id: Id, show: bool, seconds: f32) -> f32 {
    if on(ctx) {
        ctx.animate_bool_with_time_and_easing(id, show, seconds, ease_out)
    } else {
        f32::from(show)
    }
}

/// Whether something has been on show for so long that a click is meant for it,
/// and not for what was in its place before.
pub(super) fn rested(ctx: &Context, id: Id, seconds: f64) -> bool {
    let now = ctx.input(|i| i.time);
    let since = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(id.with("since"), || now));
    now - since >= seconds
}

/// Files that just changed on disk. Their lines light up and fade.
#[derive(Default)]
pub(super) struct Flash {
    paths: Vec<PathBuf>,
    since: f64,
}

impl Flash {
    const SECONDS: f64 = 1.6;
    /// More than this is another branch or a new folder, and not worth a show.
    pub const MOST: usize = 200;

    pub fn new(ctx: &Context, paths: Vec<PathBuf>) -> Self {
        let since = ctx.input(|i| i.time);
        Self { paths, since }
    }

    /// How bright this line is, from 1 to 0. A closed folder stands for what is in it.
    pub fn light(&self, ctx: &Context, path: &Path, closed: bool) -> f32 {
        if self.paths.is_empty() || !on(ctx) {
            return 0.;
        }
        let part = (ctx.input(|i| i.time) - self.since) / Self::SECONDS;
        let here = |p: &PathBuf| p == path || closed && p.starts_with(path);
        if !(0. ..1.).contains(&part) || !self.paths.iter().any(here) {
            return 0.;
        }
        ctx.request_repaint_after(Duration::from_millis(30));
        (1. - part as f32).powi(2)
    }
}

/// Starts fast and lands softly. `t` is the part of the time that has passed.
pub(super) fn ease_out(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

/// Something that was painted, with only a part of its strength.
fn fade(shape: &mut Shape, part: f32) {
    match shape {
        _ if part >= 1. => {}
        Shape::Vec(shapes) => shapes.iter_mut().for_each(|shape| fade(shape, part)),
        // Without a copy of every letter.
        Shape::Text(text) => text.opacity_factor *= part,
        shape => adjust_colors(shape, move |color| {
            if *color != Color32::PLACEHOLDER {
                *color = color.gamma_multiply(part);
            }
        }),
    }
}
