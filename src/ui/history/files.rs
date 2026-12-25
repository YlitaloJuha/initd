//! Changed files beside the selected file's patch.
use super::comments::Notes;
use super::diff::{Diff, Page, View};
use super::*;
use crate::{
    review::{Comment, Subject},
    workspace::commit::Stamp,
};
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
    /// What is there by now.
    pub(super) fn poll(&mut self) -> Option<&T> {
        if let Some(reply) = self.task.as_ref().and_then(Task::poll) {
            self.task = None;
            self.result = Some(reply);
        }
        self.get()
    }
    pub(super) fn show(&mut self, ui: &mut Ui, waiting: &str) -> Option<&T> {
        self.poll();
        match &self.result {
            None => {
                dots::line(ui, Sign::Load, label(waiting));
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
    patch: Option<Reading<Diff>>,
    view: View,
}

/// The files to choose from, and what else is shown with them.
pub(super) struct Listing<'a> {
    pub(super) files: &'a [(String, String)],
    /// The chosen files, and whether they can be changed now.
    pub(super) ticks: Option<(&'a mut BTreeSet<String>, bool)>,
    /// Something to know about the file on the screen.
    pub(super) note: Option<&'a str>,
}

/// What a comment on a listed file is about.
type Subjects<'a> = &'a dyn Fn(&str) -> Subject;

/// One row of the list.
enum Item<'a> {
    File(&'a str, &'a str),
    Heading(&'static str),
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

    /// Shows another file.
    fn open(&mut self, path: &str) {
        self.selected = path.into();
        self.patch = None;
        self.view = View::default();
    }

    /// Shows a comment and lets the person go on writing it.
    pub(super) fn jump(&mut self, file: &str, id: u64) {
        if self.selected != file {
            self.open(file);
            self.reveal = true;
        }
        self.view.goto = Some(id);
    }

    /// Read the patch again, showing the last one until the new one arrives.
    /// False while an earlier read is still running.
    pub(super) fn reread(&mut self) -> bool {
        self.reread = self.patch.as_ref().is_none_or(|p| p.task.is_none());
        self.reread
    }

    /// Returns what the file on the screen was like when it was read. With the comments comes
    /// what one on a listed file is about.
    pub(super) fn show<F: FnOnce() -> Result<Page> + Send + 'static>(
        &mut self,
        ui: &mut Ui,
        key: impl std::hash::Hash + Copy,
        Listing {
            files,
            mut ticks,
            note,
        }: Listing,
        mut notes: Option<(&mut Notes, Subjects)>,
        read: impl Fn(&str, Vec<Comment>) -> F,
    ) -> Option<Stamp> {
        if let Some((notes, _)) = &mut notes {
            notes.tidy(ui.ctx(), self.view.goto);
        }
        let only = notes.iter().flat_map(|(notes, subject)| {
            let any = subject("");
            let here = notes.list.iter();
            let here = here.filter(move |c| c.subject.past().is_none() && c.subject.beside(&any));
            here.map(|c| c.subject.file.clone())
        });
        let mut only: Vec<_> = only
            .filter(|file| !files.iter().any(|(_, path)| path == file))
            .collect();
        only.sort();
        only.dedup();
        let mut items: Vec<_> = files.iter().map(|(s, path)| Item::File(s, path)).collect();
        if !only.is_empty() {
            items.push(Item::Heading("No longer changed"));
            items.extend(only.iter().map(|path| Item::File("", path)));
        }
        let area = ui.available_rect_before_wrap();
        let split = area.left() + (area.width() * 0.32).clamp(210., 305.);
        let mut list = area;
        list.max.x = split - 6.;
        ui.painter()
            .vline(split, area.y_range(), Stroke::new(1_f32, colors().edge));
        if self.selected.is_empty() {
            let first = files.first().map(|(_, path)| path).or(only.first());
            self.selected = first.cloned().unwrap_or_default();
        }
        let mut open = None;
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
                && let Some(row) = items
                    .iter()
                    .position(|item| matches!(item, Item::File(_, path) if *path == self.selected))
            {
                let room = ui.available_height();
                let end = (items.len() as f32 * 28. - room).max(0.);
                list = list.vertical_scroll_offset((row as f32 * 28. - room / 2.).clamp(0., end));
            }
            list.show_rows(ui, 28., items.len(), |ui, rows| {
                for (n, item) in items.iter().enumerate().take(rows.end).skip(rows.start) {
                    let size = vec2(ui.available_width(), 28.);
                    let (status, path) = match item {
                        Item::File(status, path) => (*status, *path),
                        Item::Heading(text) => {
                            let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                            let font = FontId::proportional(12.5);
                            let r = r.shrink2(vec2(3., 0.));
                            chrome::line(ui.painter(), r, text, font, colors().muted);
                            continue;
                        }
                    };
                    let comments = notes.as_ref();
                    let comments = comments.map_or(0, |(notes, s)| notes.count(&s(path)));
                    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                    let mut name = path.to_owned();
                    if comments > 0 {
                        name += &format!(", {}", model::count(comments, "comment"));
                    }
                    let resp = art::named(resp, &name);
                    if resp.clicked() && self.selected != *path {
                        open = Some(path.to_owned());
                    }
                    let selected = self.selected == *path;
                    choice_background(ui, r, &resp, selected, Color32::TRANSPARENT);
                    let mut text = r;
                    if let Some((ticks, enabled)) = ticks.as_mut().filter(|_| n < files.len()) {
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
                            ticks.insert(path.into());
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
                    if comments > 0 {
                        let font = FontId::proportional(12.);
                        let count = ui.painter();
                        let count =
                            count.layout_no_wrap(comments.to_string(), font, colors().accent);
                        let size = vec2(count.size().x.max(8.) + 10., 18.);
                        let middle = text.right_center() - vec2(size.x / 2., 0.);
                        let edge = Stroke::new(1_f32, colors().accent);
                        let place = Rect::from_center_size(middle, size);
                        let inside = egui::StrokeKind::Inside;
                        ui.painter().rect_stroke(place, 9., edge, inside);
                        let at = middle - count.size() / 2.;
                        ui.painter().galley(at, count, colors().accent);
                        text.max.x = place.left() - 5.;
                    }
                    let font = FontId::proportional(13.);
                    let mut shown = path.to_owned();
                    let mut rest = path;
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
        if let Some(path) = open {
            self.open(&path);
        }
        let path = &self.selected;
        let read = |notes: &Option<(&mut Notes, Subjects)>| {
            let comments = notes.iter().flat_map(|(notes, subject)| {
                let subject = subject(path);
                let here = notes.list.iter();
                here.filter(move |c| c.subject.same(&subject)).cloned()
            });
            let read = read(path, comments.collect());
            move || read().map(Diff::new)
        };
        let patch = self
            .patch
            .get_or_insert_with(|| Reading::new(ui.ctx(), read(&notes)));
        if std::mem::take(&mut self.reread) {
            patch.task = Some(Task::start(ui.ctx(), read(&notes)));
        }
        let mut diff = area;
        diff.min.x = split + 9.;
        ui.scope_builder(egui::UiBuilder::new().max_rect(diff), |ui| {
            ui.add(egui::Label::new(label(path)).truncate())
                .on_hover_text(path);
            if let Some(note) = note {
                ui.label(label(note).color(colors().warn));
            }
            let diff = patch.show(ui, "Reading changes…")?;
            let mut notes = notes.map(|(notes, _)| notes);
            if !diff.settle(&mut self.view, notes.as_deref_mut()) {
                self.reread = true;
                ui.ctx().request_repaint();
            }
            diff.show(ui, (key, path), &mut self.view, notes);
            Some(diff.stamp)
        })
        .inner
    }
}
