//! Logical line numbers, the caret position and change marks across wrapped rows.
use super::*;

pub(super) fn draw(
    ui: &Ui,
    output: &egui::text_edit::TextEditOutput,
    pages: &mut Pages,
    cursor: usize,
    jumped: bool,
    right: Option<f32>,
    marks: Option<&workspace::LineChanges>,
) -> (usize, usize) {
    let mut position = (pages.line, pages.column + 1);
    let mut line = pages.line;
    let mut first = true;
    let mut offset = 0;
    let mut start = 0;
    let clip = ui.clip_rect();
    let mut shown = 0..0;
    for row in &output.galley.rows {
        let end = offset + row.glyphs.len();
        if (offset..=end).contains(&cursor) {
            let col = if line == pages.line { pages.column } else { 0 };
            position = (line, cursor.saturating_sub(start) + 1 + col);
        }
        let y = output.galley_pos.y + row.rect().center().y;
        let visible = y >= clip.top() - 10. && y <= clip.bottom() + 10.;
        if visible {
            shown = if shown.is_empty() { line } else { shown.start }..line + 1;
        }
        if let Some(right) = right
            && first
            && visible
        {
            ui.painter().text(
                egui::pos2(right - 24., y),
                Align2::RIGHT_CENTER,
                line.to_string(),
                FontId::monospace(11.5),
                colors().faint,
            );
        }
        if let Some(right) = right
            && visible
            && let Some(mark) = marks.and_then(|m| m.at(line))
        {
            let ink = match mark {
                workspace::Mark::Added => colors().good,
                workspace::Mark::Modified => colors().warn,
                workspace::Mark::Removed => colors().red,
            };
            let x = right - 15.;
            if mark == workspace::Mark::Removed {
                if first {
                    ui.painter()
                        .hline(x - 2.0..=x + 3., y - 8., Stroke::new(2_f32, ink));
                }
            } else {
                ui.painter().vline(
                    x,
                    y - 9.0..=y + 9.,
                    Stroke::new(3_f32, ink.gamma_multiply(0.65)),
                );
            }
        }
        first = row.ends_with_newline;
        offset = end + usize::from(first);
        if first {
            line += 1;
            start = offset;
        }
        if offset > cursor && y > clip.bottom() + 10. {
            break;
        }
    }
    // Nobody reads what goes by on the way to a new caret.
    let still = output.state.cursor.char_range().is_none()
        || shown.contains(&position.0)
        || !pages.shown.is_empty();
    if !jumped && still {
        pages.shown = shown;
    }
    position
}
