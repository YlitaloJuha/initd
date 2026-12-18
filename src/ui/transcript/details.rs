//! Optional disclosures stay separate from the message used by Copy, Reply
//! and Ask. Expanding one step loads only that step's saved output.
use super::*;
use std::{path::Path, sync::Arc};

pub(super) fn summary(ui: &mut Ui, text: &str, action: &mut Option<Action>) {
    if text.trim().is_empty() {
        return;
    }
    let id = ui.id().with("reasoning summary");
    let open = ui.data(|d| d.get_temp::<bool>(id).unwrap_or_default());
    let icon = if open { Icon::Down } else { Icon::Right };
    if chrome::control(
        ui,
        Some(icon),
        "Reasoning summary",
        colors().muted,
        false,
        egui::FontId::proportional(12.),
    )
    .clicked()
    {
        scroll::keep_place(ui);
        ui.data_mut(|d| d.insert_temp(id, !open));
        ui.ctx().request_repaint();
    }
    if open {
        ui.push_id("summary", |ui| {
            Frame::new()
                .fill(colors().surface)
                .corner_radius(5)
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ScrollArea::vertical()
                        .id_salt("summary text")
                        .max_height(240.)
                        .show(ui, |ui| {
                            markdown::answer(ui, text, action, false, true);
                        });
                });
        });
    }
}

#[derive(Default)]
struct OutputReader;
type Loaded = Result<Arc<String>, String>;

impl egui::cache::ComputerMut<(&Path, &str), Loaded> for OutputReader {
    fn compute(&mut self, (dir, key): (&Path, &str)) -> Loaded {
        Store::tool_output(dir, key)
            .map(Arc::new)
            .map_err(|e| e.to_string())
    }
}

pub(super) fn saved(ui: &mut Ui, mark: Mark, name: &str, detail: &model::StepDetail, dir: &Path) {
    let id = ui.id().with("expanded");
    let open = ui.data(|d| d.get_temp::<bool>(id).unwrap_or_default());
    let elapsed = detail
        .secs
        .filter(|s| *s > 0)
        .map(model::span)
        .unwrap_or_default();
    if step_row(ui, mark, name, &elapsed, Some(open)).clicked() {
        scroll::keep_place(ui);
        ui.data_mut(|d| d.insert_temp(id, !open));
        ui.ctx().request_repaint();
    }
    if !open {
        return;
    }
    let loaded = detail.output_file.as_deref().map(|key| {
        ui.memory_mut(|m| {
            m.caches
                .cache::<egui::cache::FrameCache<Loaded, OutputReader>>()
                .get((dir, key))
        })
    });
    let text = match &loaded {
        Some(Ok(text)) => text.as_str(),
        Some(Err(error)) => {
            ui.colored_label(
                colors().warn,
                format!("Saved tool output unavailable. {error}"),
            );
            if !detail.input.is_empty() {
                ui.monospace(&detail.input);
            }
            return;
        }
        None => &detail.output,
    };
    result(ui, &detail.input, text, mark == Mark::Failed, false);
    if detail.secs.is_none() {
        ui.label(label("Stopped before the result arrived."));
    }
}

// Bound the amount of text laid out at once, even for one huge line. Adjacent
// pages share the same UTF-8 boundary. Copy always uses the untouched result.
const PAGE: usize = 8192;
fn boundary(text: &str, at: usize) -> usize {
    let mut end = at.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    end
}

pub(super) fn result(ui: &mut Ui, input: &str, output: &str, failed: bool, running: bool) {
    let margin = egui::Margin {
        left: 23,
        right: 0,
        top: 1,
        bottom: 4,
    };
    Frame::new()
        .fill(colors().code_bg)
        .corner_radius(5)
        .inner_margin(8)
        .outer_margin(margin)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let id = ui.id().with("output page");
            let pages = output.len().div_ceil(PAGE).max(1);
            let mut page = ui
                .data(|d| d.get_temp::<usize>(id).unwrap_or_default())
                .min(pages - 1);
            let inline = !output.is_empty()
                && pages == 1
                && !input.contains('\n')
                && input.len() < 30
                && ui.available_width() > 265.;
            if !output.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    if inline && !input.is_empty() {
                        ui.add(
                            egui::Label::new(RichText::new(input).monospace().color(colors().fg))
                                .selectable(true),
                        );
                    }
                    if pages > 1 {
                        if ui.add_enabled(page > 0, Button::new("Previous")).clicked() {
                            page -= 1;
                        }
                        ui.label(label(format!("{} / {pages}", page + 1)));
                        if ui
                            .add_enabled(page + 1 < pages, Button::new("Next"))
                            .clicked()
                        {
                            page += 1;
                        }
                        ui.data_mut(|d| d.insert_temp(id, page));
                    }
                    if quiet(ui, "Copy output").clicked() {
                        ui.ctx().copy_text(output.to_owned());
                    }
                });
            }
            ScrollArea::vertical()
                .id_salt(("result", page))
                .min_scrolled_height(190.)
                .max_height(190.)
                .show(ui, |ui| {
                    let mono = |text: &str, ink| RichText::new(text).monospace().color(ink);
                    if !inline && !input.is_empty() {
                        ui.add(
                            egui::Label::new(mono(input, colors().fg))
                                .wrap()
                                .selectable(true),
                        );
                    }
                    if !output.is_empty() {
                        let ink = if failed {
                            colors().warn
                        } else {
                            colors().muted
                        };
                        let text = &output
                            [boundary(output, page * PAGE)..boundary(output, (page + 1) * PAGE)];
                        ui.add(egui::Label::new(mono(text, ink)).wrap().selectable(true));
                    } else if !running {
                        ui.label(label("No output."));
                    }
                });
        });
}

#[test]
fn pages_never_split_or_drop_unicode() {
    let text = format!("{}💬{}🎲 ", "a".repeat(PAGE - 1), "b".repeat(PAGE - 4));
    let pages = (0..text.len().div_ceil(PAGE))
        .map(|n| &text[boundary(&text, n * PAGE)..boundary(&text, (n + 1) * PAGE)])
        .collect::<String>();
    assert_eq!(pages, text);
}
