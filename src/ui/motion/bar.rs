//! A progress bar for work that does not say how far it is, such as the updater of a CLI: a light
//! runs along a row of dots. It moves in the same steps as the other signs, so it costs as little.

use super::*;
use egui::{Rect, Vec2, emath::GuiRounding as _, pos2, vec2};

const DOTS: u8 = 14;
const DOT: f32 = 3.;
const GAP: f32 = 2.;
/// How many dots the light and its tail cover.
const TAIL: u8 = 6;
/// How much of its color a dot has that is not lit.
const DIM: f32 = 0.22;

pub(in crate::ui) const SIZE: Vec2 = vec2(DOTS as f32 * (DOT + GAP) - GAP, DOT);

/// How bright a dot is, from 0 to 1. The light leaves at the end before it starts over.
fn light(step: u64, dot: u8) -> f32 {
    let round = u64::from(DOTS + TAIL);
    let head = (step % round) as u8;
    match head.checked_sub(dot) {
        Some(behind) if behind < TAIL => 1. - f32::from(behind) / f32::from(TAIL),
        _ => 0.,
    }
}

/// Stands still under Reduce motion, and while another window is in front.
pub(in crate::ui) fn paint(p: &egui::Painter, center: egui::Pos2) {
    let slot = Rect::from_center_size(center, SIZE);
    if !p.is_visible() || !p.clip_rect().intersects(slot) {
        return;
    }
    let step = dots::step(p.ctx()).unwrap_or(u64::from(DOTS / 2 + TAIL / 2));
    let ink = colors().accent;
    let mut row = egui::Mesh::default();
    for n in 0..DOTS {
        let left = slot.left() + f32::from(n) * (DOT + GAP);
        let dot = Rect::from_min_size(pos2(left, slot.top()), Vec2::splat(DOT));
        let light = egui::lerp(DIM..=1., light(step, n));
        row.add_colored_rect(
            dot.round_to_pixels(p.pixels_per_point()),
            ink.gamma_multiply(light),
        );
    }
    p.add(row);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_light_runs_from_the_first_dot_to_the_last_and_leaves() {
        let round = u64::from(DOTS + TAIL);
        let row = |step| (0..DOTS).map(|n| light(step, n)).collect::<Vec<_>>();
        for step in 0..u64::from(DOTS) {
            let row = row(step);
            let head = step as usize;
            assert_eq!(row[head], 1.);
            assert!(row[head + 1..].iter().all(|&l| l == 0.));
            assert!(row[..head].is_sorted(), "{row:?}");
        }
        assert_eq!(row(round), row(0));
        assert!(row(round - 1).iter().all(|&l| l == 0.));
    }
}
