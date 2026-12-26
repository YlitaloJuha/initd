//! Every movement in the interface starts here, so that the same thing moves
//! the same way everywhere, and Reduce motion stops all of it.
//!
//! `guard` fails when a screen brings its own version instead.

pub(super) mod dots;
#[cfg(test)]
mod guard;
pub(super) mod page;
pub(super) mod reorder;
pub(super) mod slider;
pub(super) mod tooltip;

use super::*;
use egui::Id;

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

/// Starts fast and lands softly. `t` is the part of the time that has passed.
pub(super) fn ease_out(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}
