use super::*;
use egui::scroll_area::ScrollAreaOutput;

/// Matched editor and preview panes with a shared header.
pub(in crate::ui::editor) fn split(ui: &mut Ui, write: bool) -> (Ui, Ui) {
    let (_, header) = ui.allocate_space(vec2(ui.available_width(), 25.));
    let font = FontId::new(12., bold());
    ui.painter().text(
        header.left_center() + vec2(12., 0.),
        Align2::LEFT_CENTER,
        if write { "Write" } else { "Source" },
        font.clone(),
        colors().muted,
    );
    ui.painter().text(
        header.center() + vec2(14., 0.),
        Align2::LEFT_CENTER,
        "Live preview",
        font,
        colors().fg,
    );
    ui.painter().text(
        header.right_center() - vec2(10., 0.),
        Align2::RIGHT_CENTER,
        "Linked",
        FontId::proportional(12.),
        colors().accent,
    );
    ui.painter().hline(
        header.x_range(),
        header.bottom(),
        Stroke::new(1_f32, colors().edge),
    );
    ui.add_space(4.);
    let (_, r) = ui.allocate_space(ui.available_size());
    let x = r.center().x;
    ui.painter()
        .vline(x, r.y_range(), Stroke::new(1_f32, colors().edge));
    let a = r.with_max_x(x - 4.);
    (pane(ui, a), pane(ui, r.with_min_x(x + 4.)))
}

/// Map source line starts to their actual vertical positions after wrapping.
pub(in crate::ui::editor) fn anchors(
    ui: &Ui,
    body: &str,
    output: &egui::text_edit::TextEditOutput,
) -> Vec<(usize, f32)> {
    let starts = std::iter::once(0).chain(body.match_indices('\n').map(|(i, _)| i + 1));
    let mut first = true;
    let ys = output.galley.rows.iter().filter_map(|row| {
        let line_start = first;
        first = row.ends_with_newline;
        line_start.then(|| output.galley_pos.y + row.rect().top() - ui.max_rect().top())
    });
    starts.zip(ys).collect()
}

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
