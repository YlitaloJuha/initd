use super::*;
use crate::store::SessionTemplate;

#[derive(Default)]
pub(super) struct Editor {
    selected: Option<usize>,
    draft: SessionTemplate,
    error: String,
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

    fn folder_list(&mut self, ui: &mut Ui) {
        ui.add_space(10.);
        ui.strong("Project folders");
        ui.group(|ui| {
            ui.set_min_width(ui.available_width());
            let mut remove = None;
            for (index, path) in self.draft.folders.iter().enumerate() {
                ui.horizontal(|ui| {
                    let path = path.display().to_string();
                    ui.add_sized(
                        [ui.available_width() - 38., 24.],
                        egui::Label::new(&path).truncate().halign(egui::Align::Min),
                    )
                    .on_hover_text(&path);
                    if art::named(ui.button("−"), &format!("Remove {path}")).clicked() {
                        remove = Some(index);
                    }
                });
            }
            if let Some(i) = remove {
                self.draft.folders.remove(i);
                self.error.clear();
            }
            if ui.button("+  Add folders").clicked()
                && let Some(paths) = rfd::FileDialog::new()
                    .set_title("Choose template folders")
                    .pick_folders()
            {
                self.draft.folders.extend(paths);
                self.error.clear();
            }
        });
    }

    fn validated(&self) -> Result<SessionTemplate> {
        let name = self.draft.name.trim();
        ensure!(!name.is_empty(), "Enter a session name");
        let folders = if self.draft.folders.is_empty() {
            vec![]
        } else {
            model::folders(&self.draft.folders)?
        };
        Ok(SessionTemplate {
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
        ui.strong("Saved templates");
        let mut selected = self.session_editor.selected;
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
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            for (i, t) in self.desk.session_templates.iter().enumerate() {
                                let item = ui.selectable_value(
                                    &mut selected,
                                    Some(i),
                                    chrome::short(&t.name, 28),
                                );
                                if (reveal && selected == Some(i)) || item.gained_focus() {
                                    ui.scroll_to_rect(item.rect.expand2(egui::vec2(14., 0.)), None);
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
        let editor = &mut self.session_editor;
        editor.fields(ui);
        editor.folder_list(ui);
        ui.add_space(8.);
        if !editor.error.is_empty() {
            ui.colored_label(colors().warn, &editor.error);
        }
        let mut save = false;
        let mut start = false;
        let mut delete = false;
        ui.horizontal_wrapped(|ui| {
            start = ui
                .button("Start session")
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
        let t = self.session_editor.validated()?;
        if start {
            self.desk.new_session(false);
            let s = self.desk.session_mut();
            s.title = t.name;
            s.custom_title = true;
            s.label_color = t.color;
            s.folders = t.folders;
            self.dialog = Dialog::None;
            self.activate(ctx, self.desk.active);
            self.show_tab(ctx, Tab::Files);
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
