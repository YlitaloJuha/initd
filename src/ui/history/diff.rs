//! The lines of one file's diff with their numbers.
use super::*;
use crate::workspace::{commit::Stamp, patch::Row};

const ROW: f32 = 18.;
const DIGIT: f32 = 7.;

pub(super) struct Diff {
    /// The file when it was read, if it is one on disk.
    pub(super) stamp: Stamp,
    rows: Vec<Row>,
    /// How many digits the numbers before and after the change need.
    digits: [usize; 2],
}

impl Diff {
    pub(super) fn new(stamp: Stamp, rows: Vec<Row>) -> Self {
        let digits = [|r: &Row| r.old, |r: &Row| r.new].map(|side| {
            let last = rows.iter().rev().find_map(side);
            last.map_or(0, |n| n.to_string().len())
        });
        Self {
            stamp,
            rows,
            digits,
        }
    }

    /// The room for the numbers, which stay in place when the text scrolls sideways.
    fn gutter(&self) -> f32 {
        let width = |digits: usize| {
            if digits == 0 {
                0.
            } else {
                digits as f32 * DIGIT + 8.
            }
        };
        self.digits.into_iter().map(width).sum()
    }

    pub(super) fn show(&self, ui: &mut Ui, key: impl std::hash::Hash) {
        ui.spacing_mut().item_spacing.y = 0.;
        let gutter = self.gutter();
        ScrollArea::both()
            .id_salt(("diff", key))
            .auto_shrink([false, false])
            .show_rows(ui, ROW, self.rows.len(), |ui, rows| {
                let top = ui.cursor().top();
                for row in &self.rows[rows.clone()] {
                    let ink = match row.text.as_bytes().first() {
                        Some(b'+') => colors().good,
                        Some(b'-') => colors().red,
                        Some(b'@' | b' ') => colors().fg,
                        _ => colors().muted,
                    };
                    // Keep the original indentation on a common left margin.
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), ROW),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 0.;
                            ui.add_space(gutter);
                            let text = RichText::new(&row.text).monospace().size(12.).color(ink);
                            ui.add(egui::Label::new(text).extend());
                        },
                    );
                }
                self.numbers(ui, top, rows);
            });
    }

    /// Drawn over the text, which can be scrolled below them.
    fn numbers(&self, ui: &Ui, top: f32, rows: std::ops::Range<usize>) {
        let p = ui.painter();
        let left = ui.clip_rect().left();
        let size = vec2(self.gutter(), rows.len() as f32 * ROW);
        let area = Rect::from_min_size(egui::pos2(left, top), size);
        p.rect_filled(area, 0., colors().bar);
        for (i, row) in self.rows[rows].iter().enumerate() {
            let middle = top + (i as f32 + 0.5) * ROW;
            let mut right = left - 8.;
            for (digits, number) in self.digits.into_iter().zip([row.old, row.new]) {
                if digits == 0 {
                    continue;
                }
                right += digits as f32 * DIGIT + 8.;
                if let Some(n) = number {
                    let at = egui::pos2(right, middle);
                    let font = FontId::monospace(11.);
                    p.text(at, Align2::RIGHT_CENTER, n, font, colors().faint);
                }
            }
        }
    }
}
