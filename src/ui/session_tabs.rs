//! Open tabs are a view of saved conversations. Closing a tab never deletes a
//! conversation or stops its jobs.
use super::*;
use egui::{Align, FontId, Layout, Sense, vec2};

impl App {
    pub(super) fn folders_locked(&self, index: usize) -> bool {
        self.desk.folders_locked(index) || self.session_jobs(index).next().is_some()
    }

    pub(super) fn finish_clone(&mut self, owner: usize, path: PathBuf, ctx: &Context) {
        let active = self.desk.active;
        if active == owner {
            self.add_folders(vec![path], ctx);
            return;
        }
        let fresh = self.folders_locked(owner);
        let mut roots = if fresh {
            vec![]
        } else {
            self.desk.sessions[owner].folders.clone()
        };
        roots.push(path);
        match model::folders(&roots) {
            Ok(valid) => {
                if fresh {
                    self.desk.active = owner;
                    self.desk.new_session(false);
                    self.desk.session_mut().folders = valid;
                    self.desk.show_session(self.desk.active);
                    self.desk.active = active;
                } else {
                    self.desk.sessions[owner].folders = valid;
                }
                self.changed(ctx);
            }
            Err(e) => self.notice = e.to_string(),
        }
    }

    pub(super) fn close_tab(&mut self, ctx: &Context, i: usize) {
        let Some(n) = self.desk.open_tabs.iter().position(|&t| t == i) else {
            return;
        };
        self.desk.open_tabs.remove(n);
        if self.desk.open_tabs.is_empty() {
            self.new_chat(ctx, false);
        } else if self.desk.active == i {
            self.activate(
                ctx,
                self.desk.open_tabs[n.min(self.desk.open_tabs.len() - 1)],
            );
        }
        self.changed(ctx);
    }

    pub(super) fn session_tabs(&mut self, ctx: &Context) {
        let mut switch = None;
        let mut close = None;
        let mut new = None;
        let mut edit = None;
        let mut templates = false;
        let mut trees = false;
        egui::TopBottomPanel::top("session tabs")
            .exact_height(36.)
            .frame(Frame::new())
            .show_separator_line(false)
            .show(ctx, |ui| {
                let r = ui.max_rect();
                let drag = ui.interact(r, ui.id().with("drag"), Sense::drag() - Sense::FOCUSABLE);
                if drag.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.;
                    ui.add_space(if cfg!(target_os = "macos") && !cfg!(test) {
                        86.
                    } else {
                        6.
                    });
                    let overlap = self.concurrent_folders();
                    let branch = self.current_branch().map(|name| {
                        let short = chrome::short(name, 19);
                        (name, if overlap { format!("⚠ {short}") } else { short })
                    });
                    // Keep the new-tab button and a draggable gap available
                    // even when the session tabs overflow.
                    let branch_width = branch
                        .as_ref()
                        .map_or(0., |(_, text)| 42. + 7.6 * text.chars().count() as f32);
                    let space = ui.available_width() - 112. - branch_width;
                    let width = ((space - 4.) / self.desk.open_tabs.len().max(1) as f32 - 2.)
                        .clamp(142., 218.);
                    ScrollArea::horizontal()
                        .id_salt("open conversations")
                        .max_width(space)
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            ui.spacing_mut().interact_size.y = 36.;
                            ui.horizontal(|ui| {
                                for &i in &self.desk.open_tabs {
                                    let s = &self.desk.sessions[i];
                                    let active = i == self.desk.active;
                                    let mut name = s
                                        .folders
                                        .first()
                                        .map_or_else(|| s.name().to_owned(), |p| file_name(p));
                                    if s.folders.len() > 1 {
                                        name.push_str(&format!(" +{}", s.folders.len() - 1));
                                    }
                                    if !s.title.is_empty() && !s.folders.is_empty() {
                                        name.push_str(&format!("  ·  {}", s.title));
                                    }
                                    if s.custom_title {
                                        name.clone_from(&s.title);
                                    }
                                    let (area, _) =
                                        ui.allocate_exact_size(vec2(width, 36.), Sense::hover());
                                    let r = area.shrink2(vec2(0., 3.));
                                    let id = ui.id().with(("session", &s.id));
                                    let x = chrome::close_rect(r);
                                    let mut target = r;
                                    target.max.x = x.left();
                                    let tab = ui.interact(target, id, Sense::click());
                                    let dismiss = ui.interact(x, id.with("close"), Sense::click());
                                    if active {
                                        let key = ui.id().with("active session");
                                        if ui.data(|d| d.get_temp::<usize>(key)) != Some(i) {
                                            tab.scroll_to_me(None);
                                            ui.data_mut(|d| d.insert_temp(key, i));
                                        }
                                    }
                                    if ui.is_rect_visible(r) {
                                        let p = ui.painter_at(r);
                                        let color =
                                            if active { colors().fg } else { colors().muted };
                                        if active
                                            || tab.hovered()
                                            || tab.has_focus()
                                            || dismiss.hovered()
                                        {
                                            p.rect_filled(
                                                r,
                                                10.,
                                                if active {
                                                    colors().bar.gamma_multiply(0.82)
                                                } else {
                                                    colors().select.gamma_multiply(0.6)
                                                },
                                            );
                                        } else {
                                            p.vline(
                                                r.right() - 1.,
                                                (r.top() + 7.)..=(r.bottom() - 7.),
                                                Stroke::new(1_f32, colors().border),
                                            );
                                        }
                                        let icon = if s.folders.is_empty() {
                                            Icon::Home
                                        } else {
                                            Icon::Folder
                                        };
                                        if let Some([r8, g, b]) = s.label_color {
                                            p.circle_filled(
                                                r.left_center() + vec2(17., 0.),
                                                5.,
                                                Color32::from_rgb(r8, g, b),
                                            );
                                        } else {
                                            icon.draw(
                                                &p,
                                                r.left_center() + vec2(17., 0.),
                                                15.,
                                                if active {
                                                    colors().blue
                                                } else {
                                                    colors().muted
                                                },
                                            );
                                        }
                                        let mut label = target;
                                        label.min.x += 31.;
                                        label.max.x -= 5.;
                                        if self.jobs.contains_key(&i)
                                            || s.background.contains(&true)
                                            || self
                                                .explorer
                                                .get(&i)
                                                .is_some_and(|e| e.docs.iter().any(Document::dirty))
                                        {
                                            p.circle_filled(
                                                label.right_center(),
                                                3.,
                                                if self.jobs.contains_key(&i)
                                                    || s.background.contains(&true)
                                                {
                                                    colors().good
                                                } else {
                                                    colors().warn
                                                },
                                            );
                                            label.max.x -= 9.;
                                        }
                                        chrome::line(
                                            &p,
                                            label,
                                            &name,
                                            FontId::new(
                                                12.5,
                                                if active {
                                                    bold()
                                                } else {
                                                    egui::FontFamily::Proportional
                                                },
                                            ),
                                            color,
                                        );
                                        chrome::close_mark(&p, &dismiss, color);
                                    }
                                    tab.widget_info(|| {
                                        egui::WidgetInfo::selected(
                                            egui::WidgetType::SelectableLabel,
                                            tab.enabled(),
                                            active,
                                            &name,
                                        )
                                    });
                                    let tab = tab
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_ui(|ui| {
                                            ui.strong(s.name());
                                            ui.weak("Double-click to rename or change color");
                                            for folder in &s.folders {
                                                ui.label(folder.display().to_string());
                                            }
                                        });
                                    tab.context_menu(|ui| {
                                        if ui.button("Rename and color…").clicked() {
                                            edit = Some(i);
                                            ui.close();
                                        }
                                    });
                                    if active && tab.double_clicked() {
                                        edit = Some(i);
                                    } else if tab.clicked() && !active {
                                        switch = Some(i);
                                    }
                                    if art::named(dismiss, "Close tab · Reopen from Sessions")
                                        .clicked()
                                        || tab.middle_clicked()
                                    {
                                        close = Some(i);
                                    }
                                }
                            });
                        });
                    ui.add_space(4.);
                    let plus = Icon::Add.button(
                        ui,
                        27.,
                        false,
                        &format!("New session · {}", shortcut("N")),
                    );
                    if hints::workspace(ctx) {
                        hints::badge(ctx, plus.rect.right_bottom() - vec2(1., 3.), "N");
                    }
                    if plus.clicked() {
                        new = Some(false);
                    }
                    let more = Icon::Down.button(ui, 23., false, "New session options");
                    egui::Popup::menu(&more).show(|ui| {
                        if ui
                            .add_enabled(
                                !self.desk.session().folders.is_empty(),
                                Button::new("Start session with previous folders"),
                            )
                            .on_disabled_hover_text("This session has no folders")
                            .clicked()
                        {
                            new = Some(true);
                            ui.close();
                        }
                        if ui.button("Git worktrees…").clicked() {
                            trees = true;
                            ui.close();
                        }
                        if ui.button("Start session with label template…").clicked() {
                            templates = true;
                            ui.close();
                        }
                    });
                    if let Some((name, text)) = branch {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_space(10.);
                            if chrome::control(
                                ui,
                                Some(Icon::Branch),
                                &text,
                                colors().muted,
                                false,
                                FontId::monospace(11.5),
                            )
                            .on_hover_text(if overlap {
                                format!("{name}\nConcurrent agents can overwrite shared files. Choose Git worktrees from New session options.\nCopy branch name")
                            } else {
                                format!("{name}\nCopy branch name")
                            })
                            .clicked()
                            {
                                ctx.copy_text(name.to_owned());
                            }
                        });
                    }
                });
            });
        if let Some(i) = edit {
            self.open_label_editor(i);
        } else if trees {
            self.open_trees();
        } else if templates {
            self.open_templates();
        } else if let Some(same) = new {
            self.new_chat(ctx, same);
        } else if let Some(i) = close {
            self.close_tab(ctx, i);
        } else if let Some(i) = switch {
            self.activate(ctx, i);
        }
    }
}
