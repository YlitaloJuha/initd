use super::*;
use egui::scroll_area::ScrollAreaOutput;

#[derive(Default)]
pub(in crate::ui::editor) struct ScrollSync {
    pub(super) last: [f32; 2],
    driver: usize,
}

pub(in crate::ui::editor) struct Pane {
    pub scroll: ScrollAreaOutput<()>,
    // Source byte and vertical position within the scrollable content.
    pub anchors: Vec<(usize, f32)>,
}

impl ScrollSync {
    pub fn update(&mut self, ctx: &Context, editor: Pane, preview: Pane) {
        let panes = [&editor.scroll, &preview.scroll];
        let max = panes.map(|s| (s.content_size.y - s.inner_rect.height()).max(0.));
        let current = panes.map(|s| s.state.offset.y);
        let moved = [0, 1].map(|i| (current[i] - self.last[i]).abs() > 0.5);
        self.last = current;
        if max.contains(&0.) {
            return;
        }
        match moved {
            [true, false] => self.driver = 0,
            [false, true] => self.driver = 1,
            [true, true] => {
                self.driver = usize::from(
                    ctx.pointer_hover_pos()
                        .is_some_and(|p| panes[1].inner_rect.contains(p)),
                )
            }
            _ => {}
        }
        let from = self.driver;
        let to = 1 - from;
        let pairs = preview.anchors.iter().filter_map(|&(byte, y)| {
            let n = editor.anchors.partition_point(|&(start, _)| start <= byte);
            Some([editor.anchors.get(n.checked_sub(1)?)?.1, y])
        });
        let target = interpolate(pairs, max, from, current[from]);
        if (target - current[to]).abs() > 0.5 {
            let mut state = panes[to].state;
            state.offset.y = target;
            state.store(ctx, panes[to].id);
            self.last[to] = target;
            ctx.request_repaint();
        }
    }
}

// Match block starts in both directions. Exact endpoints keep the last line
// reachable even when one side has a tall table or an image.
fn interpolate(pairs: impl Iterator<Item = [f32; 2]>, max: [f32; 2], from: usize, y: f32) -> f32 {
    let to = 1 - from;
    let mut prev = [0., 0.];
    for next in pairs.chain([max]) {
        if (0..2).any(|i| next[i] <= prev[i] || (next != max && next[i] >= max[i])) {
            continue;
        }
        if y <= next[from] {
            let t = (y.max(0.) - prev[from]) / (next[from] - prev[from]);
            return egui::lerp(prev[to]..=next[to], t);
        }
        prev = next;
    }
    max[to]
}

#[test]
fn matches_sections_in_both_directions_even_after_a_tall_image() {
    let map = |from, y| {
        interpolate(
            [[20., 25.], [20., 26.], [40., 325.], [90., 510.]].into_iter(),
            [100., 400.],
            from,
            y,
        )
    };
    assert_eq!(map(0, 30.), 175.);
    assert_eq!(map(1, 175.), 30.);
    assert_eq!(map(0, 100.), 400.);
    assert_eq!(map(1, 0.), 0.);
}
