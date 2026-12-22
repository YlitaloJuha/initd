mod activity;

use super::*;
use crate::intelligence::{Index, Lookup, Mode, Results, Service};
use std::sync::{Arc, Weak};

pub(super) fn identifier(text: &str, cursor: usize) -> String {
    let at = text
        .char_indices()
        .nth(cursor)
        .map_or(text.len(), |(i, _)| i);
    let separator = |c: char| !c.is_alphanumeric() && !matches!(c, '_' | '$');
    let left = text[..at].rsplit(separator).next().unwrap_or_default();
    let right = text[at..].split(separator).next().unwrap_or_default();
    format!("{left}{right}").chars().take(160).collect()
}

pub(super) fn menu(output: &egui::text_edit::TextEditOutput, text: &str) -> Option<(Mode, String)> {
    let response = &output.response;
    let key = response.id.with("explore symbol");
    if response.secondary_clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        let cursor = output.galley.cursor_from_pos(pos - output.galley_pos);
        response
            .ctx
            .data_mut(|d| d.insert_temp(key, identifier(text, cursor.index)));
    }
    let mut result = None;
    response.context_menu(|ui| {
        let name = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_default();
        if !name.is_empty() {
            ui.label(label(chrome::short(&name, 40)));
        }
        for (mode, action) in [
            (Mode::Definitions, "Find definition"),
            (Mode::References, "Find references"),
            (Mode::Callers, "Show callers"),
            (Mode::Impact, "Explore impact"),
        ] {
            if ui.button(action).clicked() {
                result = Some((mode, name.clone()));
                ui.close();
            }
        }
    });
    result
}

#[derive(Default)]
pub(super) struct View {
    pub service: Option<Service>,
    mode: Mode,
    query: String,
    focus: bool,
    file: Option<PathBuf>,
    diff: Option<Receiver<Option<workspace::LineChanges>>>,
    lines: Option<workspace::LineChanges>,
    cached: Weak<Index>,
    results: Results,
    activity: activity::Panel,
    requested: bool,
    pending: Option<(f64, Lookup)>,
    error: String,
}

impl View {
    pub fn menu_label(&self) -> &'static str {
        #[cfg(any(windows, target_os = "macos"))]
        if self.service.as_ref().is_some_and(|s| s.sharing.is_some()) {
            return "Code intelligence · Shared…";
        }
        if self.service.is_some() {
            "Code intelligence · Local…"
        } else {
            "Code intelligence…"
        }
    }

    pub fn matches(&self, dirs: &[PathBuf]) -> bool {
        self.service.as_ref().is_some_and(|s| s.folders == dirs)
    }

    pub fn refresh(&mut self, dirs: &[PathBuf]) {
        if self.matches(dirs) {
            self.service.as_ref().unwrap().refresh();
        } else {
            *self = Self::default();
        }
    }

    fn search(&mut self, mode: Mode, name: String) {
        self.activity = activity::Panel::default();
        self.pending = None;
        self.requested = true;
        self.mode = mode;
        self.query = name;
        self.file = None;
        self.diff = None;
        self.lines = None;
        self.focus = self.query.is_empty();
        self.cached = Weak::new();
    }

    fn show(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        folders: &[PathBuf],
        ws: &Workspace,
        dirty: bool,
    ) -> Option<Action> {
        if folders.is_empty() {
            ui.label("Open a project folder to explore its code.");
            return ui
                .button("Lifetime usage")
                .clicked()
                .then_some(Action::Usage);
        }
        if self.service.is_none() {
            return self.welcome(ui, folders);
        }
        let mut usage = false;
        let index = self.controls(ui, folders, &mut usage);
        if usage {
            self.finish_search();
            return Some(Action::Usage);
        }
        let index = index?;
        if self.activity.show(ui, &self.service.as_ref()?.activity()) {
            self.finish_search();
            return None;
        }
        ui.add_space(4.);
        if !self.update_query(ui, ctx, ws, &index) {
            return None;
        }
        let draft = self.summary(ui, &index, dirty);
        let action = self.rows(ui).or(draft);
        if let Some((due, _)) = self.pending.as_ref() {
            let delay = due - ctx.input(|i| i.time);
            if action.is_some() || delay <= 0. {
                self.finish_search();
            } else {
                ctx.request_repaint_after(Duration::from_secs_f64(delay));
            }
        }
        action
    }

    fn finish_search(&mut self) {
        if let Some((_, lookup)) = self.pending.take()
            && let Some(service) = &self.service
        {
            service.record_search(lookup);
        }
    }

    fn welcome(&mut self, ui: &mut Ui, folders: &[PathBuf]) -> Option<Action> {
        ui.add_space(6.);
        ui.label(title("Find definitions and trace calls across files"));
        ui.add_space(6.);
        ui.label("Index saved Rust, JavaScript, TypeScript, TSX, Python and Go files in this tab. The index stays in memory and clears when you close the tab or change its folders.");
        ui.add_space(14.);
        card().show(ui, |ui| {
            ui.label(label("SESSION FOLDERS"));
            ScrollArea::vertical().max_height(100.).show(ui, |ui| {
                for root in folders {
                    ui.label(root.display().to_string());
                }
            });
        });
        ui.add_space(12.);
        ui.label(label(
            "Local only. You can choose to share symbol and location results with agents later.",
        ));
        if !self.error.is_empty() {
            ui.colored_label(colors().red, &self.error);
        }
        ui.add_space(8.);
        ui.label(label(
            "Usage keeps daily totals on this device. Symbol names stay in memory.",
        ));
        ui.horizontal(|ui| {
            if ui.add(primary("Index this session")).clicked() {
                Some(Action::Start)
            } else {
                ui.button("Lifetime usage")
                    .clicked()
                    .then_some(Action::Usage)
            }
        })
        .inner
    }

    fn controls(
        &mut self,
        ui: &mut Ui,
        folders: &[PathBuf],
        usage: &mut bool,
    ) -> Option<Arc<Index>> {
        let service = self.service.as_mut()?;
        let (snapshot, busy) = service.snapshot();
        let mut stop = false;
        ui.horizontal(|ui| {
            if let Some(idx) = &snapshot {
                ui.label(label(format!(
                    "{} files   ·   {} definitions",
                    idx.file_count(),
                    idx.definitions,
                )));
            } else {
                ui.label("Indexing saved files…");
            }
            if busy || snapshot.is_none() {
                ui.spinner();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                stop = ui
                    .button("Turn off")
                    .on_hover_text("Clear the index and revoke agent access")
                    .clicked();
                if ui.add_enabled(!busy, Button::new("Refresh")).clicked() {
                    service.refresh();
                }
                *usage = ui.button("Lifetime usage").clicked();
            });
        });
        if stop {
            *self = Self::default();
            return None;
        }
        let index = snapshot?;
        #[cfg(any(windows, target_os = "macos"))]
        ui.horizontal_wrapped(|ui| {
            let mut share = service.sharing.is_some();
            if ui
                .checkbox(&mut share, "Share with Claude and Codex")
                .changed()
            {
                service.share(share);
            }
            ui.label(label(
                "Allow symbol and location lookups on new regular chat turns.",
            ));
        });
        if folders.len() > 1 {
            let names = folders
                .iter()
                .enumerate()
                .map(|(i, f)| format!("{} / {}", i + 1, file_name(f)))
                .collect::<Vec<_>>()
                .join("     ");
            ui.add(egui::Label::new(label(&names)).truncate())
                .on_hover_text(names);
        }
        ui.add_space(6.);
        Some(index)
    }

    fn update_query(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        ws: &Workspace,
        index: &Arc<Index>,
    ) -> bool {
        let changed = !self.cached.ptr_eq(&Arc::downgrade(index));
        let mut update = changed;
        if let Some(path) = self.file.clone() {
            let mut back = false;
            ui.horizontal(|ui| {
                back = ui.button("All symbols").clicked();
                ui.label(title("Impact"));
                ui.add(egui::Label::new(file_name(&path)).truncate())
                    .on_hover_text(path.display().to_string());
            });
            if back {
                self.search(Mode::Definitions, String::new());
                return false;
            }
            if changed {
                self.lines = None;
                self.diff = None;
                if let Some(repo) = ws.repo_for(&path)
                    && path
                        .strip_prefix(&repo.root)
                        .ok()
                        .and_then(|p| repo.changes.status(p))
                        .is_some_and(|s| s != "??")
                {
                    let root = repo.root.clone();
                    let (tx, rx) = mpsc::channel();
                    let ctx = ctx.clone();
                    self.diff = Some(rx);
                    thread::spawn(move || {
                        let _ = tx.send(
                            workspace::line_changes(&root, &path)
                                .ok()
                                .filter(|l| l.added + l.removed > 0),
                        );
                        ctx.request_repaint();
                    });
                }
            }
        } else {
            ui.horizontal(|ui| {
                for mode in [
                    Mode::Definitions,
                    Mode::References,
                    Mode::Callers,
                    Mode::Impact,
                ] {
                    self.requested |= ui
                        .selectable_value(&mut self.mode, mode, mode.label())
                        .changed();
                }
            });
            ui.add_space(4.);
            let edit = ui.add(
                TextEdit::singleline(&mut self.query)
                    .desired_width(f32::INFINITY)
                    .char_limit(160)
                    .hint_text(if self.mode == Mode::Definitions {
                        "Search by symbol name"
                    } else {
                        "Exact name, e.g. start_autosave"
                    }),
            );
            art::field_name(&edit, "Symbol name");
            if std::mem::take(&mut self.focus) {
                edit.request_focus();
            }
            self.requested |= edit.changed();
            update |= self.requested;
        }
        self.cached = Arc::downgrade(index);
        if let Some(rx) = &self.diff {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ui.spinner();
                    return false;
                }
                lines => {
                    self.lines = lines.ok().flatten();
                    self.diff = None;
                    update = true;
                }
            }
        }
        if update {
            let start = Instant::now();
            self.results = index.query(
                self.mode,
                &self.query,
                self.file.as_deref(),
                self.lines.as_ref(),
            );
            // Ignore cache invalidations and empty browsing. Live search can
            // run once per key, so only retain a settled or acted-on query.
            if std::mem::take(&mut self.requested) {
                let name = self.query.trim();
                self.pending = (self.file.is_some() || !name.is_empty()).then(|| {
                    let lookup =
                        Lookup::new(None, self.mode, name, start.elapsed(), Some(&self.results));
                    (ctx.input(|i| i.time) + 0.45, lookup)
                });
            }
        }
        true
    }

    fn summary(&self, ui: &mut Ui, index: &Index, dirty: bool) -> Option<Action> {
        let results = &self.results;
        let mut action = None;
        ui.add_space(6.);
        let note = if self.file.is_some() {
            format!(
                "{} {} definition{}",
                results.seeds,
                if self.lines.is_some() {
                    "changed"
                } else {
                    "file"
                },
                if results.seeds == 1 { "" } else { "s" }
            )
        } else {
            match self.mode {
                Mode::Definitions => "Select a location to open it".into(),
                Mode::References => "Identifier uses, excluding the declaration".into(),
                Mode::Callers => "Direct calls by name".into(),
                Mode::Impact => "Calls or type uses, then their callers".into(),
            }
        };
        ui.horizontal(|ui| {
            let n = results.hits.len();
            ui.label(label(format!(
                "{n}{} {}   ·   {note}",
                if results.limited { "+" } else { "" },
                if n == 1 && !results.limited {
                    "match"
                } else {
                    "matches"
                }
            )));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(n > 0, primary("Add to chat"))
                    .on_hover_text("Append up to 32 results to the editable draft")
                    .clicked()
                {
                    let subject = self
                        .file
                        .as_deref()
                        .map(file_name)
                        .unwrap_or_else(|| self.query.clone());
                    action = Some(Action::Draft(results.report(self.mode, &subject)));
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(label(
                "Matches by name can miss calls or mix unrelated symbols.",
            ));
            if results.ambiguous {
                ui.colored_label(colors().warn, "Multiple definitions");
            }
            if results.partial {
                ui.colored_label(colors().warn, "Partial index")
                    .on_hover_text(format!(
                        "{} files or paths skipped or partially parsed. Limit reached: {}",
                        index.partial, index.limited
                    ));
            }
            if dirty {
                ui.colored_label(colors().warn, "Unsaved edits excluded");
            }
        });
        ui.separator();
        if results.hits.is_empty() {
            ui.add_space(8.);
            ui.label(if self.file.is_some() && results.seeds == 0 {
                "No indexed declarations in this selection. Removed code may be missing."
            } else if self.mode == Mode::Definitions {
                "No matching declarations in the indexed files."
            } else if self.query.trim().is_empty() {
                "Enter a symbol name or choose one from Definitions."
            } else {
                "No matching uses found. Check the spelling and verify in the source."
            });
        }
        action
    }

    fn rows(&mut self, ui: &mut Ui) -> Option<Action> {
        let results = &self.results;
        let mut action = None;
        let mut drill = None;
        ScrollArea::vertical()
            .id_salt(("code results", self.mode.label(), &self.query, &self.file))
            .auto_shrink([false, false])
            .show_rows(ui, 42., results.hits.len(), |ui, rows| {
                for i in rows {
                    let hit = &results.hits[i];
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 42.),
                        egui::Sense::click(),
                    );
                    let response =
                        art::named(response, &format!("{} · {}", hit.detail, hit.location));
                    if response.hovered() || response.has_focus() {
                        ui.painter().rect_filled(rect, 6., colors().hover);
                    }
                    let w = if self.mode == Mode::Definitions {
                        145.
                    } else {
                        0.
                    };
                    let mut area = rect.shrink2(egui::vec2(8., 1.));
                    area.max.x -= w;
                    let top = egui::Rect::from_min_size(area.min, egui::vec2(area.width(), 21.));
                    let base = top.translate(egui::vec2(0., 19.));
                    let ink = if hit.test { colors().good } else { colors().fg };
                    let caption = if hit.test {
                        format!("Test   ·   {}", hit.detail)
                    } else {
                        hit.detail.clone()
                    };
                    chrome::line(
                        ui.painter(),
                        top,
                        &caption,
                        egui::FontId::proportional(14.),
                        ink,
                    );
                    chrome::line(
                        ui.painter(),
                        base,
                        &hit.location,
                        egui::FontId::monospace(11.5),
                        colors().muted,
                    );
                    if self.mode == Mode::Definitions {
                        for (n, mode) in [Mode::Impact, Mode::Callers].into_iter().enumerate() {
                            let pos = rect.right_center() - egui::vec2(65. + n as f32 * 68., 12.);
                            if ui
                                .place(
                                    egui::Rect::from_min_size(pos, egui::vec2(62., 24.)),
                                    Button::new(mode.label()),
                                )
                                .clicked()
                            {
                                drill = Some((mode, hit.name.to_string()));
                            }
                        }
                    }
                    if response.on_hover_text(&hit.location).clicked() {
                        action = Some(Action::Open(crate::locations::Location {
                            path: hit.path.clone(),
                            line: hit.line,
                            column: 1,
                        }));
                    }
                }
            });
        if let Some((mode, name)) = drill {
            self.finish_search();
            self.search(mode, name);
        }
        action
    }
}

enum Action {
    Start,
    Usage,
    Open(crate::locations::Location),
    Draft(String),
}

impl App {
    pub(super) fn explore_code(&mut self, mode: Mode, name: String) {
        let ex = self.explorer.entry(self.desk.active).or_default();
        ex.code.search(mode, name);
        self.dialog = Dialog::Code;
    }

    pub(super) fn explore_file(&mut self, ctx: &Context, path: PathBuf) {
        self.explore_code(Mode::Impact, String::new());
        let ex = self.explorer.get_mut(&self.desk.active).unwrap();
        ex.code.file = Some(path);
        if let Some(service) = &ex.code.service {
            service.refresh();
        }
        ctx.request_repaint();
    }

    pub(super) fn code_panel(&mut self, ui: &mut Ui, ctx: &Context) {
        let ex = self.explorer.entry(self.desk.active).or_default();
        let action = ex.code.show(
            ui,
            ctx,
            &self.desk.session().folders,
            &ex.workspace,
            ex.docs.iter().any(Document::dirty),
        );
        let Some(action) = action else { return };
        match action {
            Action::Start => {
                match Service::tracked(
                    self.desk.session().folders.clone(),
                    ctx.clone(),
                    self.store.code_usage.recorder(),
                ) {
                    Ok(service) => {
                        ex.code.service = Some(service);
                        ex.code.error.clear();
                    }
                    Err(e) => ex.code.error = e.to_string(),
                }
                ctx.request_repaint();
            }
            Action::Usage => {
                self.stats.show_code_usage();
                self.dialog = Dialog::Stats;
            }
            Action::Open(location) => {
                self.dialog = Dialog::None;
                self.hide_editor = false;
                self.open_at(ctx, location.path.clone(), Some(location));
            }
            Action::Draft(report) => {
                self.dialog = Dialog::None;
                let text = &mut self.desk.session_mut().draft.text;
                if !text.is_empty() {
                    text.push_str("\n\n");
                }
                text.push_str(&report);
                self.hide_chat = false;
                chat::focus_end(ctx, self.desk.active);
                self.changed(ctx);
            }
        }
    }
}
