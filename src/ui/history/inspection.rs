use super::*;
use git::Details;

struct Reading<T> {
    task: Task<T>,
    result: Option<Reply<T>>,
}
impl<T: Send + 'static> Reading<T> {
    fn new(ctx: &Context, read: impl FnOnce() -> Result<T> + Send + 'static) -> Self {
        Self {
            task: Task::start(ctx, read),
            result: None,
        }
    }
    fn show(&mut self, ui: &mut Ui) -> Option<&T> {
        if self.result.is_none() {
            self.result = self.task.poll();
        }
        match &self.result {
            None => {
                ui.label(label("Reading commit…"));
            }
            Some(Err(message)) => {
                ui.colored_label(colors().warn, message);
            }
            Some(Ok(data)) => return Some(data),
        }
        None
    }
}

pub(in crate::ui) struct Inspection {
    root: PathBuf,
    commit: Commit,
    details: Reading<Details>,
    patch: Option<(usize, Reading<Vec<String>>)>,
}

impl Inspection {
    pub(in crate::ui) fn new(ctx: &Context, root: PathBuf, commit: Commit) -> Self {
        let dir = root.clone();
        let id = commit.id.clone();
        let details = Reading::new(ctx, move || git::details(&dir, &id));
        Self {
            root,
            commit,
            details,
            patch: None,
        }
    }
    pub(in crate::ui) fn show(&mut self, ui: &mut Ui) {
        let c = &self.commit;
        ui.horizontal(|ui| {
            ui.label(label(file_name(&self.root)))
                .on_hover_text(self.root.display().to_string());
            if ui
                .small_button(format!("{}   Copy SHA", &c.id[..9]))
                .on_hover_text(&c.id)
                .clicked()
            {
                ui.ctx().copy_text(c.id.clone());
            }
            ui.add(
                egui::Label::new(label(format!("{}   ·   {}", c.author, date(c.timestamp))))
                    .truncate(),
            );
        });
        let Some(details) = self.details.show(ui) else {
            return;
        };
        ScrollArea::vertical()
            .id_salt(("message", &c.id))
            .max_height(105.)
            .show(ui, |ui| {
                ui.label(title(&c.subject));
                if let Some((_, body)) = details.message.split_once("\n\n") {
                    ui.label(body.trim());
                } else if details.message.trim() != c.subject {
                    ui.label(&details.message);
                }
                if !c.refs.is_empty() {
                    ui.colored_label(colors().blue, c.refs.join("   ·   "));
                }
                if c.parents.len() > 1 {
                    ui.label(label(format!(
                        "Merge   ·   Compared with first parent {}",
                        &c.parents[0][..7]
                    )));
                }
            });
        ui.separator();
        if details.files.is_empty() {
            ui.label(label("This commit has no file changes."));
            return;
        }
        let area = ui.available_rect_before_wrap();
        let split = area.left() + (area.width() * 0.32).clamp(210., 305.);
        let mut files = area;
        files.max.x = split - 6.;
        ui.painter()
            .vline(split, area.y_range(), Stroke::new(1_f32, colors().border));
        let mut selected = self.patch.as_ref().map_or(0, |p| p.0);
        ui.scope_builder(egui::UiBuilder::new().max_rect(files), |ui| {
            ui.label(label(format!("Changed files   {}", details.files.len())));
            ui.spacing_mut().item_spacing.y = 0.;
            ScrollArea::vertical().id_salt(("files", &c.id)).show_rows(
                ui,
                26.,
                details.files.len(),
                |ui, rows| {
                    for i in rows {
                        let (status, path) = &details.files[i];
                        let (r, resp) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 26.), Sense::click());
                        let resp = art::named(resp, path);
                        if resp.clicked() {
                            selected = i;
                        }
                        if selected == i || resp.hovered() || resp.has_focus() {
                            ui.painter().rect_filled(
                                r,
                                4.,
                                if selected == i {
                                    colors().select
                                } else {
                                    colors().hover
                                },
                            );
                        }
                        let color = match status.as_str() {
                            "A" => colors().good,
                            "D" => colors().red,
                            _ => colors().warn,
                        };
                        ui.painter().text(
                            r.left_center() + vec2(12., 0.),
                            Align2::CENTER_CENTER,
                            status,
                            FontId::monospace(12.),
                            color,
                        );
                        let mut text = r;
                        text.min.x += 25.;
                        text.max.x -= 5.;
                        chrome::line(
                            ui.painter(),
                            text,
                            path,
                            FontId::proportional(12.5),
                            colors().fg,
                        );
                    }
                },
            );
        });
        let path = &details.files[selected].1;
        if self.patch.as_ref().is_none_or(|p| p.0 != selected) {
            let (dir, id, file) = (self.root.clone(), c.id.clone(), path.clone());
            self.patch = Some((
                selected,
                Reading::new(ui.ctx(), move || {
                    let body = workspace::patch::patch(&dir, &id, &file)?;
                    Ok(body.lines().map(str::to_owned).collect())
                }),
            ));
        }
        let mut diff = area;
        diff.min.x = split + 9.;
        ui.scope_builder(egui::UiBuilder::new().max_rect(diff), |ui| {
            ui.add(egui::Label::new(label(path)).truncate())
                .on_hover_text(path);
            let Some((_, read)) = &mut self.patch else {
                return;
            };
            let Some(lines) = read.show(ui) else { return };
            if lines.is_empty() {
                ui.label(label("No patch available for this file."));
                return;
            }
            ui.spacing_mut().item_spacing.y = 0.;
            ScrollArea::both()
                .id_salt(("diff", &c.id, selected))
                .auto_shrink([false, false])
                .show_rows(ui, 18., lines.len(), |ui, rows| {
                    for line in &lines[rows] {
                        let ink = match line.as_bytes().first() {
                            Some(b'+') => colors().good,
                            Some(b'-') => colors().red,
                            Some(b'@') => colors().blue,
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
