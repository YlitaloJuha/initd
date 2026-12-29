//! Open tabs are a view of saved conversations. Closing a tab never deletes a
//! conversation or stops its jobs.
use super::*;
use egui::{Align, FontId, Layout, Sense, vec2};
use motion::reorder::{self, Axis, Reorder};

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
    if custom || s.folders.is_empty() || s.loose() {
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
    MoveLeft,
    MoveRight,
    Close,
}

// The tab identifies the session. Repeating its title in the menu obscures
// the source tab and pushes the action under the pointer as menus open.
//
// `place` is the number of the tab and how many there are.
fn tab_menu(
    tab: &egui::Response,
    bounds: egui::Rect,
    has_folders: bool,
    place: (usize, usize),
) -> Option<TabAction> {
    let keyed = tab.has_focus() && hints::pressed(&tab.ctx, egui::Modifiers::SHIFT, Key::F10);
    let mut menu = egui::Popup::context_menu(tab);
    if keyed {
        menu = menu.open_memory(egui::SetOpenCommand::Bool(true));
    }
    menu.anchor(bounds)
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
            // egui would look for the nearest widget, also behind the menu.
            for (key, step) in [
                (Key::ArrowDown, egui::FocusDirection::Next),
                (Key::ArrowUp, egui::FocusDirection::Previous),
            ] {
                if ui.input(|i| i.key_pressed(key)) {
                    ui.memory_mut(|m| m.move_focus(step));
                }
            }
            let mut action = None;
            let mut first = keyed;
            for (icon, label, target) in [
                (Icon::Pencil, "Rename and color…", TabAction::Edit),
                (Icon::Branch, "Switch to worktree…", TabAction::Worktree),
                (Icon::FolderPlus, duplicate, TabAction::Duplicate),
                (Icon::Back, "Move left", TabAction::MoveLeft),
                (Icon::Right, "Move right", TabAction::MoveRight),
                (Icon::Close, "Close tab", TabAction::Close),
            ] {
                let mut possible = true;
                match target {
                    TabAction::Worktree | TabAction::Duplicate if !has_folders => continue,
                    TabAction::MoveLeft | TabAction::MoveRight if place.1 < 2 => continue,
                    TabAction::MoveLeft => possible = place.0 > 0,
                    TabAction::MoveRight => possible = place.0 + 1 < place.1,
                    TabAction::Close => chrome::menu_separator(ui),
                    _ => {}
                }
                let row = ui.add_enabled_ui(possible, |ui| {
                    chrome::menu_row(ui, icon, label, None, false)
                });
                let row = row.inner;
                if std::mem::take(&mut first) {
                    row.request_focus();
                }
                if row.clicked() {
                    // From the keyboard the tab can be moved on.
                    if row.has_focus() {
                        tab.request_focus();
                    }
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
        self.moving(index)
            || self.desk.folders_locked(index)
            || self.session_jobs(index).next().is_some()
    }

    /// Everything a tab has to say, most urgent first. Its dot shows the first.
    fn tab_states(&self, i: usize) -> Vec<(&'static str, Color32)> {
        let s = &self.desk.sessions[i];
        let mut states = vec![];
        if self.session_jobs(i).any(Job::waiting_on_user) {
            states.push(("Needs you", colors().warn));
        } else if self.jobs.contains_key(&i) {
            states.push(("Working", colors().good));
        }
        if let Some(failed) = s.unread {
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
        if self.explorer.get(&i).is_some_and(Explorer::has_unsaved) {
            states.push((UNSAVED, colors().warn));
        }
        states
    }

    pub(super) fn close_tab(&mut self, ctx: &Context, i: usize) {
        let Some(n) = self.desk.open_tabs.iter().position(|&t| t == i) else {
            return;
        };
        self.desk.open_tabs.remove(n);
        self.remember_closed(i, None);
        #[cfg(any(windows, target_os = "macos"))]
        self.end_browser_access(ctx, i);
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

    pub(super) fn remember_closed(&mut self, session: usize, file: Option<PathBuf>) {
        if self.closed.len() == 20 {
            self.closed.remove(0);
        }
        self.closed.push((session, file));
    }

    fn reopen(&mut self, ctx: &Context) {
        while let Some((i, file)) = self.closed.pop() {
            if let Some(path) = file {
                let docs = self.explorer.get(&i).map_or(&[][..], |ex| &ex.docs);
                let folders = &self.desk.sessions[i].folders;
                if docs.iter().all(|d| d.path != path)
                    && folders.iter().any(|dir| path.starts_with(dir))
                    && path.is_file()
                {
                    if self.desk.active != i {
                        self.activate(ctx, i);
                    }
                    return self.open_file(ctx, path);
                }
            } else if !self.desk.open_tabs.contains(&i) {
                return self.activate(ctx, i);
            }
        }
    }

    /// Keys for the tabs of the whole window, wherever the focus is.
    pub(super) fn tab_keys(&mut self, ctx: &Context) {
        use egui::Modifiers as M;
        let free = !self.covered();
        // The side panel would take this for ⌘T.
        if free && hints::pressed(ctx, M::COMMAND | M::SHIFT, Key::T) {
            self.reopen(ctx);
        }
        // So would the find in the terminal, the file and the chat.
        if free && hints::pressed(ctx, M::COMMAND | M::SHIFT, Key::F) {
            self.find_in_files();
        }
        #[cfg(any(windows, target_os = "macos"))]
        if terminal::focused(ctx) {
            return;
        }
        // egui moves the focus on every Tab, whatever is held with it.
        let ours = |e: &egui::Event| match e {
            egui::Event::Key { key, modifiers, .. } => *key == Key::Tab && modifiers.ctrl,
            _ => false,
        };
        if ctx.input(|i| i.events.iter().any(ours)) {
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
        for (mods, back) in [(M::CTRL, false), (M::CTRL | M::SHIFT, true)] {
            if hints::pressed(ctx, mods, Key::Tab)
                && free
                && let Some(i) = self.tab_beside(back)
            {
                self.activate(ctx, i);
            }
        }
    }

    /// The next or previous open session, unless there is only one.
    fn tab_beside(&self, back: bool) -> Option<usize> {
        let tabs = &self.desk.open_tabs;
        let n = tabs.iter().position(|&i| i == self.desk.active)?;
        let step = if back { tabs.len() - 1 } else { 1 };
        (tabs.len() > 1).then(|| tabs[(n + step) % tabs.len()])
    }

    pub(super) fn session_tabs(&mut self, ctx: &Context) {
        let mut switch = None;
        let mut close = None;
        let mut setup = false;
        let mut same = None;
        let mut isolate = None;
        let mut edit = None;
        let mut moved = None;
        let mut on_tab = false;
        let next = self.tab_beside(false).filter(|_| hints::workspace(ctx));
        egui::TopBottomPanel::top("session tabs")
            .exact_height(HEIGHT)
            .frame(Frame::new())
            .show_separator_line(false)
            .show(ctx, |ui| {
                let r = ui.max_rect();
                let strip = r;
                let drag = ui.interact(r, ui.id().with("drag"), Sense::drag() - Sense::FOCUSABLE);
                // Without the button the window would stay on the pointer.
                if drag.drag_started() && !motion::dialog::lets_go(ctx) {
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
                                let tabs = &self.desk.open_tabs;
                                let step = width + ui.spacing().item_spacing.x;
                                let space = vec2(tabs.len() as f32 * step - (step - width), 36.);
                                let (all, _) = ui.allocate_exact_size(space, Sense::hover());
                                let tab_id = |i: &usize| {
                                    ui.id().with(("session", &self.desk.sessions[*i].id))
                                };
                                let order = Reorder::new(
                                    ui,
                                    ui.id().with("order"),
                                    reorder::Layout {
                                        axis: Axis::Sideways,
                                        start: all.left(),
                                        step,
                                        area: strip,
                                    },
                                    &tabs.iter().map(tab_id).collect::<Vec<_>>(),
                                    |from, to| (from..from + 1, to),
                                );
                                moved = order.dropped();
                                for n in order.rows() {
                                    let i = tabs[n];
                                    let s = &self.desk.sessions[i];
                                    let active = i == self.desk.active;
                                    let name = tab_name(s);
                                    let states = self.tab_states(i);
                                    let r = egui::Rect::from_min_size(all.min, vec2(width, 36.))
                                        .translate(vec2(n as f32 * step, 0.) + order.shift(n))
                                        .shrink2(vec2(0., 3.));
                                    let id = tab_id(&i);
                                    let x = chrome::close_rect(r);
                                    let mut target = r;
                                    target.max.x = x.left();
                                    // A single tab still moves the window.
                                    let tab = if tabs.len() > 1 {
                                        reorder::row(ui, target, id)
                                    } else {
                                        ui.interact(target, id, Sense::click())
                                    };
                                    on_tab |=
                                        tabs.len() > 1 && (tab.contains_pointer() || order.held(n));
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
                                        // The bar has no single color to land on.
                                        let fill = colors().select.gamma_multiply(order.lift());
                                        order.ground(ui, n, r, fill);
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
                                        let icon = if s.folders.is_empty() || s.loose() {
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
                                            let sign = self
                                                .session_jobs(i)
                                                .find_map(Sign::of)
                                                .filter(|_| ink == colors().good);
                                            // Hollow, as a request has the same color.
                                            if let Some(sign) = sign {
                                                let at = dot - vec2(2.5, 0.);
                                                dots::paint(&p, at, dots::SMALL, sign);
                                                label.max.x -= 5.;
                                            } else if state == UNSAVED {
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
                                    let edge = target.center_bottom();
                                    if next == Some(i) && ui.clip_rect().contains(edge) {
                                        hints::badge(ctx, edge, hints::NEXT_TAB);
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
                                        .on_hover_cursor(
                                            order.cursor(n, egui::CursorIcon::PointingHand),
                                        )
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
                                    let place = (n, tabs.len());
                                    let action = tab_menu(&tab, r, !s.folders.is_empty(), place);
                                    match action {
                                        Some(TabAction::MoveLeft | TabAction::MoveRight) => {
                                            let left = matches!(action, Some(TabAction::MoveLeft));
                                            let to = if left { n - 1 } else { n + 1 };
                                            order.glide(ctx, n..n + 1);
                                            let by = (to as f32 - n as f32) * step;
                                            ui.scroll_to_rect(r.translate(vec2(by, 0.)), None);
                                            moved = Some((n, to));
                                        }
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
        self.on_tab = on_tab;
        if let Some((from, to)) = moved {
            let tab = self.desk.open_tabs.remove(from);
            self.desk.open_tabs.insert(to, tab);
            self.changed(ctx);
        }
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
