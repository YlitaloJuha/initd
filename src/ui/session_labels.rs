mod finder;
use super::*;
use crate::store::SessionTemplate;
use egui::{Align, Layout, Sense, vec2};

#[derive(Default)]
pub(super) struct Editor {
    finder: Option<finder::Finder>,
    selected: Option<usize>,
    roots: HashMap<PathBuf, Option<PathBuf>>,
    draft: SessionTemplate,
    pub(super) error: String,
    focus: bool,
    deleting: bool,
    reveal_selection: bool,
}

impl Editor {
    pub(super) fn add_folder(&mut self, path: PathBuf) {
        let path = model::normalise(&path).unwrap_or(path);
        if !self.draft.folders.contains(&path) {
            self.draft.folders.push(path);
        }
        self.error.clear();
    }

    fn name_field(&mut self, ui: &mut Ui, label: egui::Id, padding: i8) -> bool {
        let c = colors();
        let input = Frame::new()
            .fill(c.surface)
            .corner_radius(5)
            .inner_margin(egui::Margin::symmetric(10, padding))
            .stroke(Stroke::new(1_f32, c.border))
            .show(ui, |ui| {
                ui.add(
                    TextEdit::singleline(&mut self.draft.name)
                        .frame(false)
                        .desired_width(f32::INFINITY)
                        .char_limit(80)
                        .hint_text("e.g. Website review"),
                )
                .labelled_by(label)
            });
        let text = input.inner;
        if std::mem::take(&mut self.focus) {
            text.request_focus();
        }
        if text.has_focus() {
            ui.painter().rect_stroke(
                input.response.rect,
                5.,
                Stroke::new(1.3_f32, c.accent),
                egui::StrokeKind::Inside,
            );
        }
        text.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
    }

    fn fields(&mut self, ui: &mut Ui) {
        let name = ui.label(RichText::new("Session name").family(bold()).size(13.));
        self.name_field(ui, name.id, 9);
        ui.add_space(10.);
        ui.label(RichText::new("Color label").family(bold()).size(13.));
        self.swatches(ui, false);
    }

    fn swatches(&mut self, ui: &mut Ui, compact: bool) {
        let c = colors();
        let size = if compact { 24. } else { 28. };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = if compact { 2. } else { 6. };
            for (name, rgb) in [
                ("None", None),
                ("Red", Some([235, 87, 87])),
                ("Orange", Some([241, 145, 58])),
                ("Yellow", Some([223, 182, 38])),
                ("Green", Some([41, 182, 123])),
                ("Teal", Some([30, 180, 193])),
                ("Blue", Some([72, 139, 247])),
                ("Purple", Some([161, 113, 237])),
                ("Pink", Some([227, 101, 173])),
            ] {
                let selected = self.draft.color == rgb;
                let (r, swatch) = ui.allocate_exact_size(vec2(size, size), Sense::click());
                let p = ui.painter();
                let center = r.center();
                let ink = rgb.map_or(c.muted, |[r, g, b]| Color32::from_rgb(r, g, b));
                if selected || swatch.hovered() || swatch.has_focus() {
                    p.circle_stroke(
                        center,
                        size * 0.5 - 1.5,
                        Stroke::new(1.5_f32, if selected { c.fg } else { c.muted }),
                    );
                }
                if rgb.is_some() {
                    p.circle_filled(center, if compact { 7.5 } else { 8.5 }, ink);
                } else {
                    let pen = Stroke::new(1.25_f32, c.muted);
                    p.circle_stroke(center, 8., pen);
                    let d = vec2(5.5, -5.5);
                    p.line_segment([center - d, center + d], pen);
                }
                swatch.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        swatch.enabled(),
                        selected,
                        name,
                    )
                });
                if swatch
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(name)
                    .clicked()
                {
                    self.draft.color = rgb;
                }
            }
        });
    }

    fn folder_list(&mut self, ui: &mut Ui, desk: &Desk, active: &[usize]) -> bool {
        let mut github = false;
        let mut picked = Vec::new();
        const HELP: &str = "A worktree gives this tab its own folder and Git branch, starting at the last commit. Edits stay separate until you bring them back. Uncommitted changes stay in the original folder.";
        ui.add_space(10.);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Project folders").family(bold()).size(13.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let caption = ui.add(
                    egui::Label::new(label("Git worktrees"))
                        .selectable(false)
                        .sense(Sense::hover()),
                );
                ui.ctx()
                    .accesskit_node_builder(caption.id, |node| node.set_description(HELP));
                let (slot, icon) = ui.allocate_exact_size(vec2(14., 14.), Sense::hover());
                Icon::Info.draw(ui.painter(), slot.center(), 13., colors().muted);
                caption.union(icon).on_hover_text(HELP);
            });
        });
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
        Frame::new()
            .corner_radius(7)
            .stroke(Stroke::new(1_f32, colors().edge))
            .inner_margin(12)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if self.draft.folders.is_empty() {
                    ui.horizontal(|ui| {
                        let (_, r) = ui.allocate_space(vec2(18., 18.));
                        Icon::Folder.draw(ui.painter(), r.center(), 17., colors().muted);
                        ui.label(label("Start blank or choose a workspace.").size(12.5));
                    });
                    ui.add_space(6.);
                }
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
                                        preferences::setting_switch(
                                            ui,
                                            &mut isolated,
                                            "Use worktree",
                                        )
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
                            ui.label(label("Separate worktree · starts at the last commit"));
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
                        if clashes.is_empty() && root.as_ref() == Some(path) {
                            ui.label(label("Shared checkout · uses the current files"));
                        }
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
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().button_padding = vec2(9., 6.);
                    if ui.button("+  Add folders").clicked()
                        && let Some(paths) = rfd::FileDialog::new()
                            .set_title("Choose session folders")
                            .pick_folders()
                    {
                        picked = paths;
                    }
                    github = ui.button("Clone from GitHub…").clicked();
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
        for path in picked {
            self.add_folder(path);
        }
        github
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
        let c = colors();
        fn row<R>(ui: &mut Ui, caption: &str, body: impl FnOnce(&mut Ui, egui::Id) -> R) -> R {
            ui.painter().hline(
                ui.available_rect_before_wrap().x_range().shrink(16.),
                ui.cursor().top(),
                Stroke::new(1_f32, colors().edge),
            );
            Frame::new()
                .inner_margin(egui::Margin::symmetric(16, 13))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let label = ui
                            .allocate_ui_with_layout(
                                vec2(90., 24.),
                                Layout::left_to_right(Align::Center),
                                |ui| {
                                    ui.set_min_width(90.);
                                    ui.label(RichText::new(caption).family(bold()).size(12.5))
                                },
                            )
                            .inner;
                        body(ui, label.id)
                    })
                    .inner
                })
                .inner
        }
        row(ui, "Tab preview", |ui, _| {
            let name = editor.draft.name.trim();
            Frame::new()
                .fill(c.surface)
                .corner_radius(5)
                .inner_margin(7)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if let Some(color) = editor.draft.color {
                            let (_, dot) = ui.allocate_space(vec2(10., 10.));
                            ui.painter().circle_filled(dot.center(), 4., rgb(color));
                        }
                        ui.add(
                            egui::Label::new(session_tabs::tab_preview(
                                &self.desk.sessions[i],
                                name,
                            ))
                            .truncate(),
                        );
                    });
                });
        });
        let enter = row(ui, "Session name", |ui, id| editor.name_field(ui, id, 6));
        row(ui, "Color label", |ui, _| editor.swatches(ui, true));
        let mut save = false;
        Frame::new()
            .fill(c.surface)
            .corner_radius(egui::CornerRadius {
                sw: 8,
                se: 8,
                ..Default::default()
            })
            .inner_margin(egui::Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        save = ui
                            .add(primary("Save changes").min_size(vec2(115., 33.)))
                            .clicked();
                        if ui
                            .add(Button::new("Cancel").min_size(vec2(65., 33.)))
                            .clicked()
                        {
                            self.dialog = Dialog::None;
                        }
                    });
                });
            });
        if save || enter {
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

    pub(super) fn setup_with_folders(&mut self, index: usize) {
        self.open_session_setup();
        // Keep overlap warnings and worktree choices in the normal setup flow.
        self.session_editor
            .draft
            .folders
            .clone_from(&self.desk.sessions[index].folders);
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
                    theme::choice(ui, &mut selected, None, "+ New template");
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
                                    let item = theme::choice(
                                        ui,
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
            .max_height((ui.available_height() - 55.).max(60.))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                editor.fields(ui);
                if editor.folder_list(ui, &self.desk, &active) {
                    self.dialog = Dialog::GitHub;
                }
                if !editor.error.is_empty() {
                    ui.colored_label(colors().warn, &editor.error)
                        .scroll_to_me(None);
                }
            });
        ui.separator();
        let mut save = false;
        let mut start = false;
        let mut delete = false;
        ui.add_space(5.);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().interact_size.y = 34.;
                start = ui
                    .add(primary("Start session").min_size(vec2(117., 34.)))
                    .on_hover_text("Use these settings once without changing saved templates")
                    .clicked();
                save = ui
                    .add(Button::new("Save template").min_size(vec2(105., 34.)))
                    .clicked();
                if selected.is_some() {
                    if editor.deleting {
                        delete = ui.add(danger("Confirm delete")).clicked();
                        if ui.button("Cancel").clicked() {
                            editor.deleting = false;
                        }
                    } else {
                        editor.deleting = ui.button("Delete template…").clicked();
                    }
                }
            })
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
