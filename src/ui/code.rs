mod activity;

use super::*;
use crate::intelligence::{Index, Lookup, Mode, Results, Service, lifetime::MODES};
use egui::text_selection::text_cursor_state::byte_index_from_char_index;
use std::sync::{Arc, Weak};

pub(super) fn identifier(text: &str, cursor: usize) -> String {
    let at = byte_index_from_char_index(text, cursor);
    let separator = |c: char| !c.is_alphanumeric() && !matches!(c, '_' | '$');
    let left = text[..at].rsplit(separator).next().unwrap_or_default();
    let right = text[at..].split(separator).next().unwrap_or_default();
    format!("{left}{right}").chars().take(160).collect()
}

pub(super) enum Pick {
    Add,
    Look(Mode, String),
}

/// The menu of the open file. `selected` offers those lines for the chat and
/// `indexed` looks up the name that was clicked.
pub(super) fn menu(
    output: &egui::text_edit::TextEditOutput,
    text: &str,
    selected: bool,
    indexed: bool,
) -> Option<Pick> {
    if !selected && !indexed {
        return None;
    }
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
    egui::Popup::context_menu(response)
        .frame(chrome::menu_frame(&response.ctx))
        .show(|ui| {
            ui.set_width(216.);
            ui.spacing_mut().item_spacing.y = 0.;
            if selected && chrome::menu_row(ui, Icon::Chat, "Add to chat", None, false).clicked() {
                result = Some(Pick::Add);
                ui.close();
            }
            if !indexed {
                return;
            }
            if selected {
                chrome::menu_separator(ui);
            }
            let name = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_default();
            if !name.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(8.);
                    ui.add(egui::Label::new(label(&name).monospace()).truncate())
                        .on_hover_text(&name);
                });
                chrome::menu_separator(ui);
            }
            for (mode, icon, action) in [
                (Mode::Definitions, Icon::CodeIndex, "Find definition"),
                (Mode::References, Icon::Search, "Find references"),
                (Mode::Callers, Icon::Reply, "Show callers"),
                (Mode::Impact, Icon::Branch, "Explore impact"),
            ] {
                if chrome::menu_row(ui, icon, action, None, false).clicked() {
                    result = Some(Pick::Look(mode, name.clone()));
                    ui.close();
                }
            }
        });
    result
}

#[derive(Default)]
pub(super) struct View {
    pub service: Option<Service>,
    // A draft grant is local to one opening of the setup dialog. Nothing
    // is shared until the user also confirms with Index and share.
    share_on_start: bool,
    folder: Option<usize>,
    folder_names: Vec<String>,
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
    /// The files read so far while the first index is on its way.
    pub fn starting(&self) -> Option<usize> {
        self.service.as_ref()?.starting()
    }

    pub fn index_hint(&self) -> &'static str {
        if self.starting().is_some() {
            return "Code index · Indexing saved files…";
        }
        #[cfg(any(windows, target_os = "macos"))]
        if self.service.as_ref().is_some_and(|s| s.sharing.is_some()) {
            return "Code index · Shared with agents";
        }
        if self.service.is_some() {
            "Code index · Local only"
        } else {
            "Code index · Indexing off"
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
        self.share_on_start = false;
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
        let index = self.controls(ui, &mut usage);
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
        if self.folder_names.is_empty() {
            self.folder_names = folder_names(&index.folders);
        }
        let multi = self.file.is_none() && self.folder_names.len() > 1;
        if multi && ui.available_width() >= 745. {
            let width = (ui.available_width() * 0.275).clamp(222., 272.);
            return ui
                .horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(width);
                        Frame::new()
                            .fill(colors().canvas)
                            .inner_margin(7)
                            .corner_radius(6)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 3.;
                                ui.label(
                                    label(format!("Folders   ·   {}", index.folders.len()))
                                        .family(bold()),
                                );
                                self.folders(ui, &index, false);
                            });
                    });
                    ui.add_space(7.);
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        self.results_panel(ui, ctx, ws, dirty, &index)
                    })
                    .inner
                })
                .inner;
        }
        if multi {
            let selected = self.folder.map_or_else(
                || format!("All folders ({})", index.folders.len()),
                |i| self.folder_names[i].clone(),
            );
            egui::ComboBox::from_id_salt("folder filter")
                .width(ui.available_width())
                .truncate()
                .selected_text(selected)
                .show_ui(ui, |ui| self.folders(ui, &index, true));
        }
        self.results_panel(ui, ctx, ws, dirty, &index)
    }

    fn folders(&mut self, ui: &mut Ui, index: &Index, menu: bool) {
        ui.spacing_mut().item_spacing.y = 1.;
        let before = self.folder;
        if folder_row(ui, "All folders", None, self.folder.is_none()).clicked() {
            self.folder = None;
        }
        let mut rows = |ui: &mut Ui| {
            for (i, name) in self.folder_names.iter().enumerate() {
                let stats = &index.folder_stats[i];
                let info = format!(
                    "{} · {}",
                    model::count(stats.files, "file"),
                    model::count(stats.definitions, "definition")
                );
                if folder_row(ui, name, Some(&info), self.folder == Some(i))
                    .on_hover_text(index.folders[i].display().to_string())
                    .clicked()
                {
                    self.folder = Some(i);
                }
            }
        };
        if menu {
            rows(ui);
        } else {
            ScrollArea::vertical()
                .id_salt("indexed folders")
                .auto_shrink([false, false])
                .show(ui, rows);
        }
        if before != self.folder {
            self.requested = true;
            if menu {
                ui.close();
            }
        }
    }

    fn results_panel(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        ws: &Workspace,
        dirty: bool,
        index: &Arc<Index>,
    ) -> Option<Action> {
        if !self.update_query(ui, ctx, ws, index) {
            return None;
        }
        let draft = self.summary(ui, index, dirty);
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
        ui.label("Index saved Rust, JavaScript, TypeScript, TSX, Python and Go files. Hidden files, ignored files and unsaved edits are excluded.");
        ui.add_space(6.);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(label("Session folders").family(bold()));
            ScrollArea::vertical().max_height(100.).show(ui, |ui| {
                for root in folders {
                    ui.label(root.display().to_string());
                }
            });
        });
        ui.add_space(6.);
        ui.label(label(
            "The index stays in memory until you close this tab or change its folders.",
        ));
        #[cfg(any(windows, target_os = "macos"))]
        {
            preferences::setting_switch(
                ui,
                &mut self.share_on_start,
                "Share with Claude and Codex",
            );
            ui.label(label("Allow read-only lookups of symbol names, relative paths and line numbers in new regular chat turns in this tab."));
        }
        if !self.error.is_empty() {
            ui.colored_label(colors().red, &self.error);
        }
        ui.add_space(8.);
        ui.label(label(
            "Usage keeps daily totals on this device. Symbol names stay in memory.",
        ));
        ui.horizontal(|ui| {
            let start = if self.share_on_start {
                "Index and share"
            } else {
                "Index this session"
            };
            if ui
                .add(primary(start).min_size(egui::vec2(144., 26.)))
                .clicked()
            {
                Some(Action::Start)
            } else {
                ui.button("Lifetime usage")
                    .clicked()
                    .then_some(Action::Usage)
            }
        })
        .inner
    }

    fn controls(&mut self, ui: &mut Ui, usage: &mut bool) -> Option<Arc<Index>> {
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
                // Behind the text, which stays in its place.
                if busy {
                    dots::show(ui, Sign::Load);
                }
            } else {
                let text = match service.starting().filter(|n| *n > 0) {
                    Some(n) => format!("Indexing saved files… {}", stats::number(n as u64)),
                    None => "Indexing saved files…".into(),
                };
                dots::line(ui, Sign::Load, text);
                // The sign asks for no frames while it stands still, and the number goes on.
                ui.ctx().request_repaint_after(Duration::from_millis(250));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                stop = ui
                    .button("Turn off")
                    .tip("Clear the index and revoke agent access")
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
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            let mut share = service.sharing.is_some();
            if preferences::setting_switch(ui, &mut share, "Share with Claude and Codex").changed()
            {
                service.share(share);
            }
            ui.label(label(
                "Allow lookups across all indexed folders in new regular chat turns.",
            ));
        });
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
                    && repo.status(&path).is_some_and(|s| s != "??")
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
            self.requested |= chrome::segments(ui, &mut self.mode, &MODES.map(|m| (m, m.label())));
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
                    dots::line(ui, Sign::Load, label("Reading changes…"));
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
            self.results = index.query_in(
                self.mode,
                &self.query,
                self.file.as_deref(),
                self.lines.as_ref(),
                self.folder,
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
            let kind = if self.lines.is_some() {
                "changed definition"
            } else {
                "file definition"
            };
            model::count(results.seeds, kind)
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
                    .tip("Append up to 32 results to the editable draft")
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
        // The two-line rows already include their own padding. Avoid a
        // second gap so three results fit above the minimum window's edge.
        ui.spacing_mut().item_spacing.y = 0.;
        let row_height = 42.;
        let room = ui.available_height();
        let whole_rows = (room / row_height).floor().max(1.);
        ScrollArea::vertical()
            .max_height((whole_rows * row_height).min(room))
            .id_salt((
                "code results",
                self.folder,
                self.mode.label(),
                &self.query,
                &self.file,
            ))
            .auto_shrink([false, false])
            .show_rows(ui, row_height, results.hits.len(), |ui, rows| {
                let mut visible_group = None;
                for i in rows {
                    let hit = &results.hits[i];
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), row_height),
                        egui::Sense::click(),
                    );
                    let location = if self.folder_names.len() > 1 {
                        let path = hit
                            .location
                            .split_once('/')
                            .map_or(hit.location.as_str(), |(_, path)| path);
                        if self.folder.is_none() {
                            format!("{}  /  {path}", self.folder_names[hit.folder])
                        } else {
                            path.to_owned()
                        }
                    } else {
                        hit.location.clone()
                    };
                    let response = art::named(response, &format!("{} · {}", hit.detail, location));
                    choice_background(ui, rect, &response, false, Color32::TRANSPARENT);
                    let w = if self.mode == Mode::Definitions {
                        145.
                    } else {
                        0.
                    };
                    let mut area = rect.shrink2(egui::vec2(8., 1.));
                    area.max.x -= w;
                    if self.mode == Mode::Impact && area.width() > 265. {
                        // Keep the distance visible even after scrolling past
                        // the first match in a long group of callers.
                        if visible_group != Some(hit.indirect)
                            && rect.center().y >= ui.clip_rect().top()
                        {
                            visible_group = Some(hit.indirect);
                            ui.painter().hline(
                                rect.x_range(),
                                rect.top() - 2.,
                                Stroke::new(1_f32, colors().border),
                            );
                            chrome::line(
                                ui.painter(),
                                area,
                                if hit.indirect { "Indirect" } else { "Direct" },
                                egui::FontId::proportional(12.),
                                colors().accent,
                            );
                        }
                        area.min.x += 76.;
                    }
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
                        &location,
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
                    if response
                        .tip(format!("{} · line {}", hit.path.display(), hit.line))
                        .clicked()
                    {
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

fn folder_names(roots: &[PathBuf]) -> Vec<String> {
    roots
        .iter()
        .map(|root| {
            let mut parts = root.components().rev();
            let mut suffix = PathBuf::from(parts.next().unwrap().as_os_str());
            while roots
                .iter()
                .filter(|p| p.ends_with(&suffix))
                .nth(1)
                .is_some()
            {
                let Some(parent) = parts.next() else { break };
                suffix = std::path::Path::new(parent.as_os_str()).join(suffix);
            }
            suffix.display().to_string()
        })
        .collect()
}

fn folder_row(ui: &mut Ui, name: &str, info: Option<&str>, selected: bool) -> egui::Response {
    use egui::{FontId, vec2};
    let (r, resp) = ui.allocate_exact_size(
        vec2(ui.available_width(), if info.is_some() { 42. } else { 31. }),
        egui::Sense::click(),
    );
    let resp = art::named(resp, name).on_hover_cursor(egui::CursorIcon::PointingHand);
    if ui.is_rect_visible(r) {
        choice_background(ui, r, &resp, selected, Color32::TRANSPARENT);
        let c = colors();
        let ink = c.fg;
        let slot = r.shrink2(vec2(8., 3.));
        let y = if info.is_some() {
            slot.top() + 10.
        } else {
            slot.center().y
        };
        Icon::Folder.draw(
            ui.painter(),
            egui::pos2(slot.left() + 8., y),
            15.,
            if selected { ink } else { c.muted },
        );
        let mut line = slot.with_min_x(slot.left() + 24.);
        line.max.x -= 20.;
        if selected {
            Icon::Check.draw(ui.painter(), slot.right_center() - vec2(7., 0.), 15., c.fg);
        }
        line.set_center(egui::pos2(line.center().x, y));
        let font = if selected {
            FontId::new(13., bold())
        } else {
            FontId::proportional(13.)
        };
        chrome::line(ui.painter(), line, name, font, ink);
        if let Some(info) = info {
            chrome::line(
                ui.painter(),
                line.translate(vec2(0., 17.)),
                info,
                FontId::proportional(11.5),
                c.muted,
            );
        }
    }
    resp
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
        ex.code.folder = None;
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
                        #[cfg(any(windows, target_os = "macos"))]
                        if std::mem::take(&mut ex.code.share_on_start) {
                            ex.code.service.as_mut().unwrap().share(true);
                        }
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
                self.add_to_draft(ctx, &report);
            }
        }
    }
}
