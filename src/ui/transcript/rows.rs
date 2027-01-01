//! Messages out of view keep the space they took when last drawn. Their text
//! is neither laid out nor held in memory, however long the chat is.
use super::*;
use egui::{Id, Rect, Vec2};
use std::ops::Range;

/// Also draw what is this close to the view.
const NEAR: f32 = 200.;

#[derive(Clone, Default)]
pub(super) struct Rows {
    layout: Option<Layout>,
    // The entry's text, its size, and whether two draws in a row agreed on it.
    sizes: HashMap<usize, ((usize, usize), Vec2, bool)>,
    drawn: Range<usize>,
    held: Range<usize>,
    all: bool,
    focus: Option<Id>,
    focused: Option<usize>,
}
// Appearance, column width, scale, and answered background commands. An
// answer changes the message that started the command.
type Layout = (crate::store::Appearance, [f32; 2], usize);

impl Rows {
    pub(super) fn begin(ui: &Ui, prefs: crate::store::Appearance, answered: usize) -> Self {
        let ctx = ui.ctx();
        let mut rows: Self = ui.data_mut(|d| d.remove_temp(ui.id())).unwrap_or_default();
        let size = [ui.available_width(), ctx.pixels_per_point()];
        let layout = Some((prefs, size, answered));
        if rows.layout != layout {
            rows.layout = layout;
            rows.sizes.clear();
        }
        // A menu closes when its message misses a frame.
        let drawn = std::mem::take(&mut rows.drawn);
        rows.held = if egui::Popup::is_any_open(ctx) {
            drawn
        } else {
            0..0
        };
        // Tab and the arrow keys reach every message, and so does a screen reader.
        let focus = ctx.memory(|m| m.focused());
        let moved = ui.input(|i| {
            i.key_pressed(Key::Tab)
                || rows.focused.is_some()
                    && [
                        Key::ArrowUp,
                        Key::ArrowDown,
                        Key::ArrowLeft,
                        Key::ArrowRight,
                    ]
                    .iter()
                    .any(|&key| i.key_pressed(key))
        });
        rows.all =
            moved || rows.focus != focus || ctx.viewport(|v| v.this_pass.accesskit_state.is_some());
        if rows.focus != focus {
            rows.focus = focus;
            rows.focused = None;
        }
        rows
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        n: usize,
        entry: &Entry,
        add: impl FnOnce(&mut Ui),
    ) -> Rect {
        let text = (entry.body.as_ptr() as usize, entry.body.len());
        let known = self.sizes.get(&n).copied().filter(|row| row.0 == text);
        if let Some((_, size, true)) = known
            && !self.needed(ui, n, size.y)
        {
            return ui.allocate_space(size).1;
        }
        let has_focus = |ui: &Ui| {
            self.focus
                .is_some_and(|id| ui.ctx().viewport(|v| v.this_pass.widgets.contains(id)))
        };
        let before = has_focus(ui);
        let rect = ui.push_id(n, add).response.rect;
        if !before && has_focus(ui) {
            self.focused = Some(n);
        }
        let settled = known.is_some_and(|(_, size, _)| (size - rect.size()).length() < 0.1);
        self.sizes.insert(n, (text, rect.size(), settled));
        if self.drawn.is_empty() {
            self.drawn.start = n;
        }
        self.drawn.end = n + 1;
        rect
    }

    fn needed(&self, ui: &Ui, n: usize, height: f32) -> bool {
        let top = ui.cursor().top();
        let view = ui.clip_rect().y_range().expand(NEAR);
        self.all
            || self.held.contains(&n)
            || self.focused == Some(n)
            || view.intersects(egui::Rangef::new(top, top + height))
    }

    pub(super) fn end(self, ui: &Ui) {
        ui.data_mut(|d| d.insert_temp(ui.id(), self));
    }
}
