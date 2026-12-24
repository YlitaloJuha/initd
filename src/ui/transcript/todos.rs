//! The list an agent keeps of its own work.
use super::*;
use model::{Stage, Todo};

/// How far the agent is, such as "2 of 5 · Update the parser".
pub(in crate::ui) fn progress(list: &[Todo]) -> Option<String> {
    let total = list.len();
    if let Some(n) = list.iter().position(|t| t.0 == Stage::Current) {
        return Some(format!("{} of {total} · {}", n + 1, list[n].1));
    }
    let done = list.iter().filter(|t| t.0 == Stage::Done).count();
    (total > 0).then(|| format!("{done} of {total} done"))
}

pub(super) fn show(ui: &mut Ui, list: &[Todo]) {
    if list.is_empty() {
        return;
    }
    // Or the next one, while the agent has none.
    let first = |stage| list.iter().position(|t| t.0 == stage);
    let current = first(Stage::Current).or_else(|| first(Stage::Left));
    let named = list.iter().filter(|t| !t.1.is_empty());
    let rest = list.len() - named.clone().count();
    ui.push_id("todos", |ui| {
        let frame = Frame::new().fill(colors().surface).corner_radius(5);
        frame.inner_margin(4).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.;
            // Eight rows. A longer list scrolls and follows the current entry.
            let mut area = ScrollArea::vertical().max_height(183.);
            let id = ui.id().with("current");
            if ui.data(|d| d.get_temp(id)) != Some(current) {
                ui.data_mut(|d| d.insert_temp(id, current));
                let above = current.unwrap_or_default().saturating_sub(3);
                area = area.vertical_scroll_offset(above as f32 * 23.);
            }
            area.show(ui, |ui| {
                for (stage, text) in named {
                    let mark = match stage {
                        Stage::Done => Mark::Done,
                        Stage::Current => Mark::Running,
                        Stage::Left => Mark::Left,
                    };
                    step_row(ui, mark, text, "", None, None).on_hover_text(text);
                }
                if rest > 0 {
                    ui.label(label(format!("{rest} more")));
                }
            });
        });
    });
}
