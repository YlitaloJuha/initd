//! Changed files beside the selected file's patch.
use super::*;
use crate::workspace::commit::Stamp;
use std::collections::BTreeSet;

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
    pub(super) fn get(&self) -> Option<&T> {
        self.result.as_ref()?.as_ref().ok()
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
    pub(super) selected: String,
    /// Shorten long paths from the front. Commits shorten them at the end.
    names: bool,
    reveal: bool,
    reread: bool,
    /// The lines, and the file they were read from when it is one on disk.
    patch: Option<Reading<(Stamp, Vec<String>)>>,
}

impl Files {
    pub(super) fn select(selected: String) -> Self {
        Self {
            selected,
            names: true,
            reveal: true,
            ..Default::default()
        }
    }

    /// Read the patch again, showing the last one until the new one arrives.
    /// False while an earlier read is still running.
    pub(super) fn reread(&mut self) -> bool {
        self.reread = self.patch.as_ref().is_none_or(|p| p.task.is_none());
        self.reread
    }

    /// Returns what the file on the screen was like when it was read.
    pub(super) fn show<F: FnOnce() -> Result<(Stamp, Vec<String>)> + Send + 'static>(
        &mut self,
        ui: &mut Ui,
        key: impl std::hash::Hash + Copy,
        files: &[(String, String)],
        // The chosen files, and whether they can be changed now.
        mut ticks: Option<(&mut BTreeSet<String>, bool)>,
        note: Option<&str>,
        read: impl Fn(&str) -> F,
    ) -> Option<Stamp> {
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
            let heading = label(format!("Changed files   {}", files.len()));
            // Git ends a nested repository with a slash. It cannot be committed here.
            let own = |path: &str| !path.ends_with('/');
            if let Some((ticks, enabled)) = &mut ticks {
                let all = || files.iter().map(|f| &f.1).filter(|path| own(path));
                let mut every = !ticks.is_empty() && ticks.len() == all().count();
                let every = ui.horizontal(|ui| {
                    ui.add_space(3.);
                    ui.add_enabled_ui(*enabled, |ui| {
                        let all = checkbox(ui, &mut every, heading);
                        let all = all.on_hover_text("Choose every file");
                        all.changed().then_some(every)
                    })
                    .inner
                });
                match every.inner {
                    Some(true) => ticks.extend(all().cloned()),
                    Some(false) => ticks.clear(),
                    None => {}
                }
            } else {
                ui.label(heading);
            }
            ui.spacing_mut().item_spacing.y = 0.;
            let mut list = ScrollArea::vertical().id_salt(("files", key));
            if std::mem::take(&mut self.reveal)
                && let Some(row) = files.iter().position(|f| f.1 == self.selected)
            {
                let room = ui.available_height();
                let end = (files.len() as f32 * 28. - room).max(0.);
                list = list.vertical_scroll_offset((row as f32 * 28. - room / 2.).clamp(0., end));
            }
            list.show_rows(ui, 28., files.len(), |ui, rows| {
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
                    let mut text = r;
                    if let Some((ticks, enabled)) = &mut ticks {
                        text.min.x += 21.;
                        let mut on = ticks.contains(path);
                        let place = egui::UiBuilder::new()
                            .max_rect(r)
                            .layout(egui::Layout::left_to_right(egui::Align::Center));
                        let mut ui = ui.new_child(place);
                        if !*enabled || !own(path) {
                            ui.disable();
                        }
                        let tick = checkbox(&mut ui, &mut on, "");
                        art::field_name(&tick, &format!("Choose {path}"));
                        if tick.changed() && on {
                            ticks.insert(path.clone());
                        } else if tick.changed() {
                            ticks.remove(path);
                        }
                    }
                    ui.painter().text(
                        text.left_center() + vec2(12., 0.),
                        Align2::CENTER_CENTER,
                        if status == "??" { "U" } else { status },
                        FontId::monospace(12.),
                        status_ink(status),
                    );
                    text.min.x += 25.;
                    text.max.x -= 5.;
                    let font = FontId::proportional(13.);
                    let mut shown = path.clone();
                    let mut rest = path.as_str();
                    while self.names
                        && let Some((_, end)) = rest.split_once('/')
                        && !end.is_empty()
                        && ui
                            .painter()
                            .layout_no_wrap(shown.clone(), font.clone(), colors().fg)
                            .size()
                            .x
                            > text.width()
                    {
                        rest = end;
                        shown = format!("…/{end}");
                    }
                    chrome::line(ui.painter(), text, &shown, font, colors().fg);
                }
            });
        });
        let path = &self.selected;
        let patch = self
            .patch
            .get_or_insert_with(|| Reading::new(ui.ctx(), read(path)));
        if std::mem::take(&mut self.reread) {
            patch.task = Some(Task::start(ui.ctx(), read(path)));
        }
        let mut diff = area;
        diff.min.x = split + 9.;
        ui.scope_builder(egui::UiBuilder::new().max_rect(diff), |ui| {
            ui.add(egui::Label::new(label(path)).truncate())
                .on_hover_text(path);
            if let Some(note) = note {
                ui.label(label(note).color(colors().warn));
            }
            let (stamp, lines) = patch.show(ui, "Reading changes…")?;
            if lines.is_empty() {
                ui.label(label("No patch available for this file."));
                return Some(*stamp);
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
            Some(*stamp)
        })
        .inner
    }
}
