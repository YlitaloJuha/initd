//! Open tabs are a view of saved conversations. Closing a tab never deletes a
//! conversation or stops its jobs.
use super::*;
use egui::{Align, FontId, Layout, Sense, vec2};

pub(super) const HEIGHT: f32 = 36.;

pub(super) fn tab_name(s: &model::Session) -> String {
    tab_preview(s, &s.title)
}

pub(super) fn tab_preview(s: &model::Session, title: &str) -> String {
    let custom = if title == s.title {
        s.custom_title
    } else {
        !title.is_empty()
    };
    if custom || s.folders.is_empty() {
        return if title.is_empty() {
            "New session".into()
        } else {
            title.into()
        };
    }
    let mut name = file_name(&s.folders[0]);
    if s.folders.len() > 1 {
        name.push_str(&format!(" +{}", s.folders.len() - 1));
    }
    if !title.is_empty() {
        name.push_str(&format!("  ·  {title}"));
    }
    name
}

const UNSAVED: &str = "Unsaved files";

enum TabAction {
    Edit,
    Worktree,
    Duplicate,
    Close,
}

// The tab identifies the session. Repeating its title in the menu obscures
// the source tab and pushes the action under the pointer as menus open.
fn tab_menu(tab: &egui::Response, bounds: egui::Rect, has_folders: bool) -> Option<TabAction> {
    egui::Popup::context_menu(tab)
        .anchor(bounds)
        .align(egui::emath::RectAlign::BOTTOM_START)
        .gap(4.)
        .frame(chrome::menu_frame(&tab.ctx))
        .show(|ui| {
            let duplicate = "New session with same folders";
            let width = if has_folders {
                let text = ui.painter().layout_no_wrap(
                    duplicate.into(),
                    FontId::proportional(14.),
                    colors().fg,
                );
                (text.size().x + 40.).max(245.)
            } else {
                200.
            };
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.;
            let mut action = None;
            for (icon, label, target) in [
                (Icon::Pencil, "Rename and color…", TabAction::Edit),
                (Icon::Branch, "Switch to worktree…", TabAction::Worktree),
                (Icon::FolderPlus, duplicate, TabAction::Duplicate),
                (Icon::Close, "Close tab", TabAction::Close),
            ] {
                match target {
                    TabAction::Worktree | TabAction::Duplicate if !has_folders => continue,
                    TabAction::Close => chrome::menu_separator(ui),
                    _ => {}
                }
                if chrome::menu_row(ui, icon, label, None, false).clicked() {
                    ui.close();
                    action = Some(target);
                }
            }
            action
        })
        .and_then(|response| response.inner)
}

impl App {
    pub(super) fn folders_locked(&self, index: usize) -> bool {
        self.desk.folders_locked(index) || self.session_jobs(index).next().is_some()
    }

    /// Everything a tab has to say, most urgent first. Its dot shows the first.
    fn tab_states(&self, i: usize) -> Vec<(&'static str, Color32)> {
        let s = &self.desk.sessions[i];
        let mut states = vec![];
        if self.session_jobs(i).any(Job::waiting_on_user) {
            states.push(("Needs you", colors().warn));
        } else if self.jobs.contains_key(&i) {
            states.push(("Working", colors().good));
        } else if s.unread {
            let failed = s.history.last().is_some_and(|e| e.failed);
            let text = if failed {
                "Failed, unread"
            } else {
                "Finished, unread"
            };
            // The accent of a theme can pass for one of the other dots.
            states.push((text, colors().fg));
        }
        if s.background.contains(&true) {
            states.push(("Background work", colors().good));
        }
        let docs = self.explorer.get(&i).map_or(&[][..], |e| &e.docs);
        if docs.iter().any(Document::dirty) {
            states.push((UNSAVED, colors().warn));
        }
        states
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
        let mut setup = false;
        let mut same = None;
        let mut isolate = None;
        let mut edit = None;
        egui::TopBottomPanel::top("session tabs")
            .exact_height(HEIGHT)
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
                    // Keep the new-tab button and a draggable gap available
                    // even when the session tabs overflow.
                    let space = ui.available_width() - 87.;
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
                                    let name = tab_name(s);
                                    let states = self.tab_states(i);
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
                                        let view = (i, space, width);
                                        if ui.data(|d| d.get_temp(key)) != Some(view) {
                                            ui.scroll_to_rect(r, None);
                                            ui.data_mut(|d| d.insert_temp(key, view));
                                        }
                                    }
                                    if ui.is_rect_visible(r) {
                                        let p = ui.painter_at(r);
                                        let color =
                                            if active { colors().fg } else { colors().muted };
                                        if dismiss.hovered() && !active {
                                            p.rect_filled(r, 6., colors().hover);
                                        } else {
                                            choice_background(
                                                ui,
                                                r,
                                                &tab,
                                                active,
                                                Color32::TRANSPARENT,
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
                                                16.,
                                                color,
                                            );
                                        }
                                        let mut label = target;
                                        label.min.x += 31.;
                                        label.max.x -= 5.;
                                        if let Some(&(state, ink)) = states.first() {
                                            let dot = label.right_center();
                                            // Hollow, as a request has the same color.
                                            if state == UNSAVED {
                                                let ring = Stroke::new(1.5_f32, ink);
                                                p.circle_stroke(dot, 2.5, ring);
                                            } else {
                                                p.circle_filled(dot, 3., ink);
                                            }
                                            label.max.x -= 9.;
                                        }
                                        chrome::line(
                                            &p,
                                            label,
                                            &name,
                                            FontId::new(
                                                13.,
                                                if active {
                                                    bold()
                                                } else {
                                                    egui::FontFamily::Proportional
                                                },
                                            ),
                                            color,
                                        );
                                        chrome::close_mark(&p, &dismiss, colors().muted);
                                    }
                                    tab.widget_info(|| {
                                        egui::WidgetInfo::selected(
                                            egui::WidgetType::SelectableLabel,
                                            tab.enabled(),
                                            active,
                                            states.iter().fold(name.clone(), |all, (state, _)| {
                                                all + " · " + state
                                            }),
                                        )
                                    });
                                    let tab = tab
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_ui(|ui| {
                                            ui.strong(s.name());
                                            for (state, _) in &states {
                                                ui.label(*state);
                                            }
                                            ui.weak("Double-click to rename or change color");
                                            for folder in &s.folders {
                                                ui.label(folder.display().to_string());
                                            }
                                        });
                                    match tab_menu(&tab, r, !s.folders.is_empty()) {
                                        Some(TabAction::Edit) => edit = Some(i),
                                        Some(TabAction::Worktree) => isolate = Some(i),
                                        Some(TabAction::Duplicate) => same = Some(i),
                                        Some(TabAction::Close) => close = Some(i),
                                        None => {}
                                    }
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
                        setup = true;
                    }
                });
            });
        if let Some(i) = edit {
            self.open_label_editor(i);
        } else if let Some(i) = isolate {
            if self.desk.active != i {
                self.activate(ctx, i);
            }
            self.switch_to_worktree();
        } else if let Some(i) = same {
            self.setup_with_folders(i);
        } else if setup {
            self.open_session_setup();
        } else if let Some(i) = close {
            self.close_tab(ctx, i);
        } else if let Some(i) = switch {
            self.activate(ctx, i);
        }
    }
}
