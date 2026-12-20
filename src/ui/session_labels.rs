mod finder;
use super::*;
use crate::store::SessionTemplate;

#[derive(Default)]
pub(super) struct Editor {
    finder: Option<finder::Finder>,
    selected: Option<usize>,
    help: bool,
    roots: HashMap<PathBuf, Option<PathBuf>>,
    draft: SessionTemplate,
    pub(super) error: String,
    focus: bool,
    deleting: bool,
    reveal_selection: bool,
}

impl Editor {
    fn fields(&mut self, ui: &mut Ui) -> bool {
        ui.add_space(6.);
        let label = ui.strong("Session name");
        let text = ui.add(
            TextEdit::singleline(&mut self.draft.name)
                .desired_width(f32::INFINITY)
                .char_limit(80)
                .hint_text("e.g. Website review"),
        );
        let text = text.labelled_by(label.id);
        if std::mem::take(&mut self.focus) {
            text.request_focus();
        }
        ui.add_space(8.);
        ui.strong("Color label");
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.draft.color, None, "None");
            for (name, rgb) in [
                ("Red", [235, 87, 87]),
                ("Orange", [241, 145, 58]),
                ("Yellow", [223, 182, 38]),
                ("Green", [41, 182, 123]),
                ("Teal", [30, 180, 193]),
                ("Blue", [72, 139, 247]),
                ("Purple", [161, 113, 237]),
                ("Pink", [227, 101, 173]),
            ] {
                let [r, g, b] = rgb;
                let selected = self.draft.color == Some(rgb);
                let swatch = ui.selectable_label(
                    selected,
                    RichText::new("●")
                        .size(20.)
                        .color(Color32::from_rgb(r, g, b)),
                );
                swatch.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        true,
                        selected,
                        name,
                    )
                });
                if swatch.on_hover_text(name).clicked() {
                    self.draft.color = Some(rgb);
                }
            }
        });
        text.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
    }

    fn folder_list(&mut self, ui: &mut Ui, desk: &Desk, active: &[usize]) {
        const HELP: &str = "A worktree gives this tab its own folder and Git branch, starting at the last commit. Edits stay separate until you bring them back. Uncommitted changes stay in the original folder.";
        ui.add_space(8.);
        ui.horizontal(|ui| {
            ui.strong("Project folders");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(38.);
                if art::named(ui.small_button("(?)"), "What is a Git worktree?")
                    .on_hover_text(HELP)
                    .clicked()
                {
                    self.help = !self.help;
                }
                ui.weak("Git worktrees");
            });
        });
        if self.help {
            ui.label(HELP);
        }
        // Cache repository boundaries while the dialog is open, including
        // subdirectories of the same checkout chosen by different sessions.
        let roots = &mut self.roots;
        let mut repo = |path: &Path| {
            roots
                .entry(path.to_owned())
                .or_insert_with(|| {
                    path.ancestors()
                        .find(|p| p.join(".git").exists())
                        .map(Path::to_owned)
                })
                .clone()
        };
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            let mut remove = None;
            let worktrees = &mut self.draft.worktrees;
            for (index, path) in self.draft.folders.iter().enumerate() {
                let root = repo(path);
                let mut isolated = worktrees.contains(path);
                ui.push_id(index, |ui| {
                    ui.horizontal(|ui| {
                        let git = root.as_ref() == Some(path) || isolated;
                        let switch_width = 144.;
                        let available = ui.available_width()
                            - 38.
                            - if git {
                                switch_width + ui.spacing().item_spacing.x
                            } else {
                                0.
                            };
                        let full = path.display().to_string();
                        ui.add_sized(
                            [available, 24.],
                            egui::Label::new(format!("{}  ·  {full}", file_name(path)))
                                .truncate()
                                .halign(egui::Align::Min),
                        )
                        .on_hover_text(&full);
                        if git
                            && ui
                                .allocate_ui(egui::vec2(switch_width, 24.), |ui| {
                                    preferences::setting_switch(ui, &mut isolated, "Use worktree")
                                        .changed()
                                })
                                .inner
                        {
                            worktrees.retain(|p| p != path);
                            if isolated {
                                worktrees.push(path.clone());
                            }
                            self.error.clear();
                        }
                        if art::named(ui.button("−"), &format!("Remove {full}")).clicked() {
                            remove = Some(index);
                        }
                    });
                    if isolated {
                        return;
                    }
                    let clashes: Vec<_> = active
                        .iter()
                        .filter_map(|&i| {
                            let session = &desk.sessions[i];
                            session
                                .folders
                                .iter()
                                .any(|other| {
                                    path.starts_with(other)
                                        || other.starts_with(path)
                                        || (root.is_some() && root == repo(other))
                                })
                                .then(|| session_tabs::tab_name(session))
                        })
                        .collect();
                    if !clashes.is_empty() {
                        ui.colored_label(
                            colors().warn,
                            format!(
                                "⚠ Shared with “{}”. Edits can overwrite each other.",
                                clashes.join("”, “")
                            ),
                        );
                        if let Some(root) = root.filter(|p| p != path) {
                            ui.weak(format!(
                                "Add the repository root to use a worktree · {}",
                                root.display()
                            ));
                        }
                    }
                });
            }
            if let Some(i) = remove {
                let removed = self.draft.folders.remove(i);
                worktrees.retain(|p| p != &removed);
                self.error.clear();
            }
            ui.horizontal(|ui| {
                if ui.button("+  Add folders").clicked()
                    && let Some(paths) = rfd::FileDialog::new()
                        .set_title("Choose session folders")
                        .pick_folders()
                {
                    for path in paths {
                        let path = model::normalise(&path).unwrap_or(path);
                        if !self.draft.folders.contains(&path) {
                            self.draft.folders.push(path);
                        }
                    }
                    self.error.clear();
                }
                if ui.button("Find Git projects…").clicked() {
                    self.finder = Some(finder::Finder::default());
                }
                if self.draft.folders.is_empty()
                    && !desk.session().folders.is_empty()
                    && ui.button("Use current folders").clicked()
                {
                    self.draft.folders.clone_from(&desk.session().folders);
                    self.error.clear();
                }
            });
        });
    }

    fn validated(&self, start: bool) -> Result<SessionTemplate> {
        let name = self.draft.name.trim();
        ensure!(start || !name.is_empty(), "Enter a template name");
        let folders = if self.draft.folders.is_empty() {
            vec![]
        } else {
            model::folders(&self.draft.folders)?
        };
        let worktrees = self
            .draft
            .worktrees
            .iter()
            .map(|path| model::normalise(path))
            .collect::<Result<Vec<_>>>()?;
        ensure!(
            worktrees
                .iter()
                .all(|p| folders.contains(p) && p.join(".git").exists()),
            "Choose a Git repository root or turn off Use worktree"
        );
        Ok(SessionTemplate {
            worktrees,
            name: name.into(),
            color: self.draft.color,
            folders,
        })
    }
}

impl App {
    pub(super) fn open_label_editor(&mut self, i: usize) {
        let s = &self.desk.sessions[i];
        self.session_editor = Editor {
            draft: SessionTemplate {
                name: s.title.clone(),
                color: s.label_color,
                folders: vec![],
                ..Default::default()
            },
            focus: true,
            ..Default::default()
        };
        self.dialog = Dialog::EditSession(i);
    }

    pub(super) fn edit_session_label(&mut self, ui: &mut Ui, ctx: &Context, i: usize) {
        let editor = &mut self.session_editor;
        let enter = editor.fields(ui);
        ui.add_space(12.);
        if ui.button("Save changes").clicked() || enter {
            let s = &mut self.desk.sessions[i];
            let name = editor.draft.name.trim();
            if name != s.title {
                s.custom_title = !name.is_empty();
                s.title = name.to_owned();
            }
            s.label_color = editor.draft.color;
            self.dialog = Dialog::None;
            self.changed(ctx);
        }
    }

    pub(super) fn open_session_setup(&mut self) {
        self.dialog = Dialog::SessionTemplates;
        self.session_editor = Editor {
            focus: true,
            ..Default::default()
        };
    }

    pub(super) fn start_configured_session(&mut self, ctx: &Context, t: SessionTemplate) {
        // The previous composer is absent from the new accessibility tree.
        self.dialog_return_focus = None;
        self.desk.new_session(false);
        let s = self.desk.session_mut();
        s.custom_title = !t.name.is_empty();
        s.title = t.name;
        s.label_color = t.color;
        s.folders = t.folders;
        self.dialog = Dialog::None;
        self.activate(ctx, self.desk.active);
        self.show_tab(ctx, Tab::Files);
    }

    pub(super) fn open_templates(&mut self) {
        self.dialog = Dialog::SessionTemplates;
        self.select_template((!self.desk.session_templates.is_empty()).then_some(0));
    }

    fn select_template(&mut self, selected: Option<usize>) {
        self.session_editor = Editor {
            selected,
            draft: selected.map_or_else(
                || {
                    let s = self.desk.session();
                    SessionTemplate {
                        name: if s.custom_title {
                            s.title.clone()
                        } else {
                            String::new()
                        },
                        color: s.label_color,
                        folders: s.folders.clone(),
                        ..Default::default()
                    }
                },
                |i| self.desk.session_templates[i].clone(),
            ),
            focus: selected.is_none(),
            reveal_selection: true,
            ..Default::default()
        };
    }

    pub(super) fn session_templates(&mut self, ui: &mut Ui, ctx: &Context) {
        if self.session_editor.finding() {
            self.session_editor.project_browser(ui, ctx);
            return;
        }
        if self.trees.busy {
            ui.spinner();
            ui.label("Creating worktrees…");
            return;
        }
        let mut selected = self.session_editor.selected;
        if !self.desk.session_templates.is_empty() {
            ui.strong("Saved templates");
            let reveal = std::mem::take(&mut self.session_editor.reveal_selection);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.selectable_value(&mut selected, None, "+ New template");
                    ui.separator();
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.style_mut().always_scroll_the_only_direction = true;
                        let row = ScrollArea::horizontal()
                            .id_salt("saved templates")
                            .auto_shrink([false, true])
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                            )
                            .show(ui, |ui| {
                                for (i, t) in self.desk.session_templates.iter().enumerate() {
                                    let item = ui.selectable_value(
                                        &mut selected,
                                        Some(i),
                                        chrome::short(&t.name, 28),
                                    );
                                    if (reveal && selected == Some(i)) || item.gained_focus() {
                                        ui.scroll_to_rect(
                                            item.rect.expand2(egui::vec2(14., 0.)),
                                            None,
                                        );
                                    }
                                    if t.name.chars().count() > 28 {
                                        item.on_hover_text(&t.name);
                                    }
                                }
                            });
                        fade_edges(ui, &row);
                    });
                });
            });
            if selected != self.session_editor.selected {
                self.select_template(selected);
            }
            ui.separator();
        }
        let mut active = self.desk.open_tabs.clone();
        for i in self
            .jobs
            .keys()
            .copied()
            .chain(self.background_jobs.keys().map(|(i, _)| *i))
        {
            if !active.contains(&i) {
                active.push(i);
            }
        }
        let editor = &mut self.session_editor;
        ScrollArea::vertical()
            .id_salt("session setup fields")
            .max_height((ui.available_height() - 44.).max(60.))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                editor.fields(ui);
                editor.folder_list(ui, &self.desk, &active);
                if !editor.error.is_empty() {
                    ui.colored_label(colors().warn, &editor.error)
                        .scroll_to_me(None);
                }
            });
        ui.separator();
        let mut save = false;
        let mut start = false;
        let mut delete = false;
        ui.horizontal_wrapped(|ui| {
            start = ui
                .add(primary("Start session"))
                .on_hover_text("Use these settings once without changing saved templates")
                .clicked();
            save = ui.button("Save template").clicked();
            if selected.is_some() {
                if editor.deleting {
                    delete = ui.button("Confirm delete").clicked();
                    if ui.button("Cancel").clicked() {
                        editor.deleting = false;
                    }
                } else {
                    editor.deleting = ui.button("Delete template…").clicked();
                }
            }
        });
        if delete && let Some(i) = selected {
            self.desk.session_templates.remove(i);
            self.open_templates();
            self.changed(ctx);
        } else if (start || save)
            && let Err(e) = self.apply_template(ctx, start)
        {
            self.session_editor.error = e.to_string();
        }
    }

    fn apply_template(&mut self, ctx: &Context, start: bool) -> Result<()> {
        let t = self.session_editor.validated(start)?;
        if start {
            if t.worktrees.is_empty() {
                self.start_configured_session(ctx, t);
            } else {
                let topic = t.name.clone();
                self.create_worktrees(ctx, t, topic);
            }
        } else {
            let templates = &mut self.desk.session_templates;
            let selected = self.session_editor.selected;
            ensure!(
                !templates
                    .iter()
                    .enumerate()
                    .any(|(i, other)| Some(i) != selected
                        && other.name.eq_ignore_ascii_case(&t.name)),
                "A template with that name already exists"
            );
            let index = selected.unwrap_or(templates.len());
            if let Some(i) = selected {
                templates[i] = t;
            } else {
                templates.push(t);
            }
            self.select_template(Some(index));
            self.changed(ctx);
        }
        Ok(())
    }
}

fn fade_edges(ui: &Ui, row: &egui::scroll_area::ScrollAreaOutput<()>) {
    let rect = row.inner_rect;
    let hidden = row.content_size.x - rect.width() - row.state.offset.x;
    for (left, overflow) in [(true, row.state.offset.x), (false, hidden)] {
        if overflow > 0.5 {
            let fill = ui.visuals().window_fill();
            for i in 0..14 {
                let d = i as f32;
                let x = if left {
                    rect.left() + d
                } else {
                    rect.right() - d - 1.
                };
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(
                        egui::pos2(x, rect.top()),
                        egui::vec2(1., rect.height()),
                    ),
                    0.,
                    fill.gamma_multiply(1. - d / 14.),
                );
            }
        }
    }
}
