//! Changed files beside the selected file's patch.
use super::*;

pub(super) struct Reading<T> {
    task: Option<Task<T>>,
    result: Option<Reply<T>>,
}
impl<T: Send + 'static> Reading<T> {
    pub(super) fn new(ctx: &Context, read: impl FnOnce() -> Result<T> + Send + 'static) -> Self {
        Self {
            task: Some(Task::start(ctx, read)),
            result: None,
        }
    }
    pub(super) fn show(&mut self, ui: &mut Ui, waiting: &str) -> Option<&T> {
        if let Some(reply) = self.task.as_ref().and_then(Task::poll) {
            self.task = None;
            self.result = Some(reply);
        }
        match &self.result {
            None => {
                ui.label(label(waiting));
            }
            Some(Err(message)) => {
                ui.colored_label(colors().warn, message);
            }
            Some(Ok(data)) => return Some(data),
        }
        None
    }
}

#[derive(Default)]
pub(super) struct Files {
    selected: String,
    patch: Option<Reading<Vec<String>>>,
}

impl Files {
    pub(super) fn show<F: FnOnce() -> Result<Vec<String>> + Send + 'static>(
        &mut self,
        ui: &mut Ui,
        key: &str,
        waiting: &str,
        files: &[(String, String)],
        read: impl Fn(&str) -> F,
    ) {
        let area = ui.available_rect_before_wrap();
        let split = area.left() + (area.width() * 0.32).clamp(210., 305.);
        let mut list = area;
        list.max.x = split - 6.;
        ui.painter()
            .vline(split, area.y_range(), Stroke::new(1_f32, colors().edge));
        if self.selected.is_empty() {
            self.selected.clone_from(&files[0].1);
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
            ui.label(label(format!("Changed files   {}", files.len())));
            ui.spacing_mut().item_spacing.y = 0.;
            ScrollArea::vertical().id_salt(("files", key)).show_rows(
                ui,
                28.,
                files.len(),
                |ui, rows| {
                    for (status, path) in &files[rows] {
                        let (r, resp) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::click());
                        let resp = art::named(resp, path);
                        if resp.clicked() && self.selected != *path {
                            self.selected.clone_from(path);
                            self.patch = None;
                        }
                        let selected = self.selected == *path;
                        choice_background(ui, r, &resp, selected, Color32::TRANSPARENT);
                        ui.painter().text(
                            r.left_center() + vec2(12., 0.),
                            Align2::CENTER_CENTER,
                            status,
                            FontId::monospace(12.),
                            status_ink(status),
                        );
                        let mut text = r;
                        text.min.x += 25.;
                        text.max.x -= 5.;
                        chrome::line(
                            ui.painter(),
                            text,
                            path,
                            FontId::proportional(13.),
                            colors().fg,
                        );
                    }
                },
            );
        });
        let path = &self.selected;
        let patch = self
            .patch
            .get_or_insert_with(|| Reading::new(ui.ctx(), read(path)));
        let mut diff = area;
        diff.min.x = split + 9.;
        ui.scope_builder(egui::UiBuilder::new().max_rect(diff), |ui| {
            ui.add(egui::Label::new(label(path)).truncate())
                .on_hover_text(path);
            let Some(lines) = patch.show(ui, waiting) else {
                return;
            };
            if lines.is_empty() {
                ui.label(label("No patch available for this file."));
                return;
            }
            ui.spacing_mut().item_spacing.y = 0.;
            ScrollArea::both()
                .id_salt(("diff", key, path))
                .auto_shrink([false, false])
                .show_rows(ui, 18., lines.len(), |ui, rows| {
                    for line in &lines[rows] {
                        let ink = match line.as_bytes().first() {
                            Some(b'+') => colors().good,
                            Some(b'-') => colors().red,
                            Some(b'@') => colors().fg,
                            Some(b' ') => colors().fg,
                            _ => colors().muted,
                        };
                        // Keep the original indentation on a common left margin.
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width(), 18.),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(line).monospace().size(12.).color(ink),
                                    )
                                    .extend(),
                                );
                            },
                        );
                    }
                });
        });
    }
}
