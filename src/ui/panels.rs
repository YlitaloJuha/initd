use super::*;

impl App {
    pub(super) fn frame(&mut self, ctx: &Context) {
        self.tab_keys(ctx);
        let keys = !self.covered();
        #[cfg(any(windows, target_os = "macos"))]
        if keys {
            self.dock.shortcuts(ctx, &mut self.dialog);
        }
        #[cfg(any(windows, target_os = "macos"))]
        let keys = keys && !terminal::focused(ctx) && !self.dock.writing(ctx);
        if keys && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::U)) {
            self.dialog = Dialog::Stats;
        }
        if keys && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::N)) {
            self.open_session_setup()
        }
        let writing = keys && self.writing_markdown(ctx);
        if keys && !writing && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::B)) {
            self.toggle_workspace(ctx);
        }
        if keys && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::O)) {
            self.show_tab(ctx, Tab::Files);
            self.pick(ctx);
        }
        if keys && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::L)) {
            self.focus_prompt = true;
        }
        if keys
            && hints::pressed(ctx, egui::Modifiers::COMMAND, Key::J)
            && (self.session_jobs(self.desk.active)).any(Job::waiting_on_user)
        {
            self.focus_request = true;
            self.hide_chat = false;
        }
        for (key, back) in [(Key::ArrowLeft, true), (Key::ArrowRight, false)] {
            let mods = egui::Modifiers::COMMAND | egui::Modifiers::ALT;
            if keys && hints::pressed(ctx, mods, key) {
                // egui moves the focus on every arrow, whatever is held with it.
                ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
                self.travel(ctx, back);
            }
        }
        if keys
            && self.asking.is_some()
            && !self.hide_chat
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            self.focus_prompt = true;
        }
        if keys && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::K)) {
            self.open_palette();
        }
        if keys {
            let zoom = ctx.input_mut(|i| {
                let mut pressed = |key| i.consume_key(egui::Modifiers::COMMAND, key);
                if pressed(Key::Equals) || pressed(Key::Plus) {
                    Some(Some(true))
                } else if pressed(Key::Minus) {
                    Some(Some(false))
                } else if pressed(Key::Num0) {
                    Some(None)
                } else {
                    None
                }
            });
            if let Some(up) = zoom {
                let scale = theme::scale_step(self.desk.appearance.scale, up);
                if scale != self.desk.appearance.scale {
                    self.desk.appearance.scale = scale;
                    self.changed(ctx);
                }
            }
        }
        if keys {
            #[cfg(any(windows, target_os = "macos"))]
            self.dock.tool_shortcuts(ctx);
            for (key, tab) in [
                (Key::Num1, Tab::Files),
                (Key::Num2, Tab::Changes),
                (Key::Num3, Tab::Sessions),
            ] {
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key)) {
                    self.show_tab(ctx, tab);
                }
            }
        }
        if self.focus_prompt {
            self.hide_chat = false;
        }
        hints::begin(ctx, !self.covered(), keys, writing);
        frame_glow(ctx, &self.desk);
        self.session_tabs(ctx);
        self.status(ctx);
        let idx = self.desk.active;
        let editor = self.explorer[&idx].active.is_some() && !self.hide_editor;
        // Before the message box, where Ctrl+W deletes a word on Windows.
        let close = keys && editor && hints::pressed(ctx, egui::Modifiers::COMMAND, Key::W);
        let wide = ctx.content_rect().width() >= 1060.;
        let sidebar = self.sidebar && (!editor || wide || self.hide_chat);
        #[cfg(not(any(windows, target_os = "macos")))]
        self.tools(ctx, sidebar, editor);
        #[cfg(any(windows, target_os = "macos"))]
        let (sidebar, editor) = {
            let (visible, _) = self.dock.layout(sidebar, editor, self.hide_chat);
            self.tools(ctx, visible, editor);
            self.side_panel(ctx);
            if self.desk.active != idx {
                ctx.request_discard("Switched session");
                return;
            }
            self.dock.layout(sidebar, editor, self.hide_chat)
        };
        // A search in the terminal is drawn first and takes the key itself.
        if self.free(ctx) && hints::pressed(ctx, egui::Modifiers::COMMAND, Key::F) {
            if editor {
                self.find_in_file();
            } else {
                self.find_in_chat();
            }
        }
        if let Some((back, _)) = self.side_button.take()
            && !self.covered()
        {
            self.travel(ctx, back);
        }
        if sidebar {
            let max_sidebar = if editor && !self.hide_chat {
                (ctx.available_rect().width() - 670.).clamp(210., 410.)
            } else {
                (ctx.available_rect().width() - 390.).clamp(205., 410.)
            };
            egui::SidePanel::left("explorer")
                .width_range(205.0..=max_sidebar)
                .default_width(264.)
                .frame(side_frame(
                    colors().canvas,
                    egui::Margin {
                        right: 4,
                        ..Default::default()
                    },
                ))
                .show_separator_line(false)
                .show(ctx, |ui| self.sidebar(ui, ctx));
            if self.desk.active != idx {
                ctx.request_discard("Switched session");
                return;
            }
        }
        if editor {
            if !self.hide_chat {
                let room = ctx.available_rect().width();
                let width = (room * 0.405).clamp(345., 530.);
                egui::SidePanel::right("chat")
                    .width_range(335.0..=(room - 290.).max(335.))
                    .default_width(width)
                    .frame(chat_frame())
                    .show_separator_line(false)
                    .show(ctx, |ui| self.chat(ui, ctx));
            }
            egui::CentralPanel::default()
                .frame(Frame::new().fill(colors().canvas))
                .show(ctx, |ui| self.editor(ui, keys, close));
        } else {
            egui::CentralPanel::default()
                .frame(chat_frame())
                .show(ctx, |ui| self.chat(ui, ctx));
        }
    }
    /// Notices float over the conversation just above the composer, or above
    /// the status bar while the chat is hidden, so one appearing never moves
    /// the layout. A notice stays until it is dismissed or replaced.
    pub(super) fn notice_popover(&mut self, ctx: &Context) {
        let composer = self.composer_area.take();
        if self.notice.is_empty() {
            return;
        }
        let screen = ctx.content_rect();
        let (bottom, room) = match composer {
            Some(r) => (r.center_top() - egui::vec2(0., 8.), r.width()),
            None => (
                egui::pos2(screen.center().x, screen.bottom() - 30.),
                screen.width() - 80.,
            ),
        };
        let width = room.clamp(200., 620.);
        let text: String = self.notice.chars().take(500).collect();
        let mut dismiss = false;
        egui::Area::new(egui::Id::new("notice"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(bottom)
            .show(ctx, |ui| {
                let margin = egui::Margin {
                    left: 12,
                    right: 6,
                    top: 6,
                    bottom: 6,
                };
                Frame::popup(ui.style())
                    .fill(colors().bar)
                    .corner_radius(8)
                    .inner_margin(margin)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.scope(|ui| {
                                ui.set_max_width(width - 44.);
                                let text = RichText::new(text).color(colors().warn);
                                ui.add(egui::Label::new(text).wrap());
                            });
                            let size = egui::vec2(20., 20.);
                            let (_, x) = ui.allocate_exact_size(size, egui::Sense::click());
                            let x = art::named(x, "Dismiss");
                            chrome::close_mark(ui.painter(), &x, colors().muted);
                            dismiss = x.clicked();
                        });
                    });
            });
        if dismiss {
            self.notice.clear();
        }
    }
    fn toggle_workspace(&mut self, ctx: &Context) {
        #[cfg(any(windows, target_os = "macos"))]
        if self.dock.open {
            let editor = self.explorer[&self.desk.active].active.is_some() && !self.hide_editor;
            if !self.dock.layout(self.sidebar, editor, self.hide_chat).0 {
                self.show_tab(ctx, self.tab);
                return;
            }
        }
        if ctx.content_rect().width() < 1060.
            && self.explorer[&self.desk.active].active.is_some()
            && !self.hide_editor
            && !self.hide_chat
        {
            self.hide_editor = true;
            self.sidebar = true;
        } else {
            self.sidebar = !self.sidebar;
        }
    }
    pub(super) fn pick(&mut self, ctx: &Context) {
        let title = if self.folders_locked(self.desk.active) {
            "Choose folders for a new session"
        } else {
            "Choose folders for this session"
        };
        if let Some(paths) = rfd::FileDialog::new().set_title(title).pick_folders() {
            self.add_folders(paths, ctx);
        }
    }

    pub(super) fn remove_folder(&mut self, ctx: &Context, root: &Path) {
        let idx = self.desk.active;
        if self.folders_locked(idx) {
            self.notice = "Start a new session to use different folders.".into();
            return;
        }
        let Some(n) = self.desk.session().folders.iter().position(|p| p == root) else {
            return;
        };
        let ex = self.explorer.get_mut(&idx).unwrap();
        if ex.saving.iter().any(|p| p.starts_with(root))
            || ex
                .docs
                .iter()
                .any(|doc| doc.path.starts_with(root) && doc.dirty())
        {
            self.notice = "Save or close unsaved files before removing a folder.".into();
            return;
        }
        ex.forget_folders(|path| path.starts_with(root));
        if ex.active.is_none() {
            self.hide_chat = false;
        }
        let session = self.desk.session_mut();
        let removed = session.folders.remove(n);
        session
            .draft
            .references
            .retain(|(_, p)| !p.starts_with(&removed));
        self.refresh(ctx, idx);
        self.changed(ctx);
        ctx.request_discard("Updated session folders");
    }

    fn sidebar(&mut self, ui: &mut Ui, ctx: &Context) {
        let index = self.desk.active;
        let heading = match self.tab {
            Tab::Sessions => "Sessions",
            Tab::Files => "Files",
            Tab::Changes => "Git changes",
            Tab::Agents => "Agents",
        };
        let project_view = matches!(self.tab, Tab::Files | Tab::Changes);
        let empty = self.desk.session().folders.is_empty();
        let locked = project_view && self.folders_locked(index);
        let mut add_file = false;
        ui.spacing_mut().item_spacing.y = 0.;
        ui.horizontal(|ui| {
            ui.set_height(32.);
            ui.add_space(7.);
            if self.tab == Tab::Agents {
                self.agent_heading(ui);
            } else {
                ui.label(RichText::new(heading).family(bold()).size(14.));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 1.;
                if project_view && !empty {
                    let busy = self.explorer[&index].loading;
                    // The sign says it to the eye only.
                    let hint = match busy {
                        true => "Reading folders…",
                        false => "Refresh folders and changes",
                    };
                    if dots::button(ui, Icon::Refresh, 26., false, busy, hint).clicked() {
                        self.refresh(ctx, index);
                    }
                    let add = if locked {
                        "Choose folders for a new session"
                    } else {
                        "Add folders to this session"
                    };
                    if Icon::FolderPlus
                        .button(ui, 26., false, &format!("{add} · {}", shortcut("O")))
                        .hint("O")
                        .clicked()
                    {
                        self.pick(ctx);
                    }
                    if self.tab == Tab::Files {
                        add_file = Icon::NewFile.button(ui, 26., false, "Add file").clicked();
                    }
                } else if self.tab == Tab::Sessions
                    && Icon::Add.button(ui, 26., false, "New session").clicked()
                {
                    self.open_session_setup();
                }
            });
        });
        if self.tab == Tab::Agents {
            ui.add_space(6.);
        }
        if self.desk.active != index {
            return;
        }
        if project_view && !empty {
            ui.add_space(4.);
            if self.desk.session().loose() {
                self.loose_card(ui, ctx);
            } else {
                self.tree_badge(ui);
            }
            ui.add_space(6.);
        }
        if project_view && empty {
            ui.add_space(10.);
            ui.spacing_mut().item_spacing.y = 7.;
            let size = [ui.available_width(), 31.];
            if ui
                .add_sized(size, primary("Choose folders…"))
                .hint("O")
                .tip(shortcut("O"))
                .clicked()
            {
                self.pick(ctx);
            }
            if self.tab == Tab::Files {
                loose::hint(ui);
            }
            return;
        }
        ui.spacing_mut().item_spacing.y = if project_view { 0. } else { 4. };
        let mut open = None;
        let mut impact = None;
        let mut review = None;
        let mut push = None;
        let mut new_in = None;
        let mut switch = None;
        let mut list = vec![];
        let mut root = None;
        if project_view {
            let state = self.explorer.get_mut(&index).unwrap();
            let mut remove = None;
            let dir = workspace_root(ui, state, index, self.tab, locked, &mut remove);
            if let Some(path) = remove {
                self.remove_folder(ctx, &path);
                return;
            }
            let Some(dir) = dir else {
                return;
            };
            if self.tab == Tab::Changes
                && let Some(commit) = self.commits.panel(ui, &dir, (index, state.generation))
            {
                self.commit = Some(commit);
                self.outbox.opened();
                self.dialog = Dialog::Commit;
            }
            if add_file {
                new_in = Some(dir.clone());
            }
            root = Some(dir);
        }
        ScrollArea::vertical()
            .id_salt(("side", index, self.tab as u8, &root))
            .auto_shrink([false, false])
            .show(ui, |ui| match self.tab {
                Tab::Sessions => {
                    use egui::{Align2, FontId, Sense, vec2};

                    // Repeated sessions for the same project don't need a qualifier.
                    let mut roots = HashMap::<_, HashSet<&Path>>::new();
                    for dir in self.desk.sessions.iter().flat_map(|s| &s.folders) {
                        roots.entry(dir.file_name()).or_default().insert(dir);
                    }
                    let project = |dir: &Path| {
                        let peers = &roots[&dir.file_name()];
                        for parent in dir.ancestors().skip(1) {
                            let suffix = dir.strip_prefix(parent).unwrap_or(dir);
                            if !peers.iter().any(|&p| p != dir && p.ends_with(suffix)) {
                                return suffix.display().to_string();
                            }
                        }
                        dir.display().to_string()
                    };
                    for (i, s) in self.desk.sessions.iter().enumerate().rev() {
                        let selected = i == index;
                        let (status, status_ink) = if self.session_jobs(i).any(Job::waiting_on_user)
                        {
                            ("Needs you", colors().warn)
                        } else if self.jobs.contains_key(&i) {
                            ("Working", colors().good)
                        } else if s.unread.is_some() {
                            ("Unread", colors().fg)
                        } else if s.background.contains(&true) {
                            ("Background", colors().good)
                        } else if s.paused && (!s.queue.is_empty() || self.automated(i)) {
                            ("Paused", colors().muted)
                        } else {
                            (s.order.route.name(), colors().muted)
                        };
                        let names = match s.folders.as_slice() {
                            [] => "No folders".into(),
                            [_] if s.loose() => "Temporary folder".into(),
                            [one] => project(one),
                            [first, second, ..] => {
                                format!("{} · {}", project(first), project(second))
                            }
                        };
                        let (r, response) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::click());
                        response.widget_info(|| {
                            egui::WidgetInfo::selected(
                                egui::WidgetType::SelectableLabel,
                                response.enabled(),
                                selected,
                                format!("{} · {names} · {status}", s.name()),
                            )
                        });
                        let response = response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_ui(|ui| {
                                ui.strong(s.name());
                                for dir in &s.folders {
                                    ui.label(dir.display().to_string());
                                }
                            });
                        if ui.is_rect_visible(r) {
                            let p = ui.painter();
                            choice_background(ui, r, &response, selected, Color32::TRANSPARENT);
                            let mut top = r.shrink2(vec2(8., 5.));
                            let mut bottom = top;
                            top.max.y = r.center().y;
                            bottom.min.y = r.center().y;
                            let small = FontId::proportional(11.5);
                            let badge = p.text(
                                top.right_center(),
                                Align2::RIGHT_CENTER,
                                status,
                                small.clone(),
                                status_ink,
                            );
                            top.max.x = badge.left() - 8.;
                            let sign = self.session_jobs(i).find_map(Sign::of);
                            if let Some(sign) = sign.filter(|_| status_ink == colors().good) {
                                let at = badge.left_center() - vec2(5. + dots::SMALL * 0.5, 0.);
                                dots::paint(p, at, dots::SMALL, sign);
                                top.max.x -= dots::SMALL + 5.;
                            }
                            let font = if selected {
                                FontId::new(13.5, bold())
                            } else {
                                FontId::proportional(13.5)
                            };
                            chrome::line(p, top, s.name(), font, colors().fg);
                            let ink = if selected {
                                colors().accent
                            } else {
                                colors().muted
                            };
                            Icon::Folder.draw(p, bottom.left_center() + vec2(6., 0.), 13., ink);
                            bottom.min.x += 17.;
                            if s.folders.len() > 1 {
                                let count = format!("{} folders", s.folders.len());
                                let badge = p.text(
                                    bottom.right_center(),
                                    Align2::RIGHT_CENTER,
                                    count,
                                    small,
                                    colors().muted,
                                );
                                bottom.max.x = badge.left() - 8.;
                            }
                            chrome::line(p, bottom, &names, FontId::proportional(12.), ink);
                        }
                        if response.clicked() {
                            switch = Some(i);
                        }
                        if !s.folders.is_empty() {
                            egui::Popup::context_menu(&response)
                                .frame(chrome::menu_frame(ctx))
                                .show(|ui| {
                                    ui.set_width(247.);
                                    ui.spacing_mut().item_spacing.y = 0.;
                                    if chrome::menu_row(
                                        ui,
                                        Icon::Folder,
                                        "New session with same folders",
                                        None,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        switch = Some(i);
                                        ui.data_mut(|d| d.insert_temp(egui::Id::new("same"), true));
                                        ui.close();
                                    }
                                });
                        }
                    }
                }
                Tab::Files | Tab::Changes => {
                    let state = &self.explorer[&index];
                    let ws = &state.workspace;
                    let Some(dir) = root.as_ref() else { return };
                    let selected = state
                        .active
                        .and_then(|i| state.docs.get(i))
                        .map(|d| d.path.as_path());
                    let mut tree = Tree {
                        ws,
                        selected,
                        new_in: (self.tab == Tab::Files).then_some(&mut new_in),
                        open: &mut open,
                        impact: &mut impact,
                        review: &mut review,
                        list: &mut list,
                        relist: &state.relist,
                        unread: &state.unread,
                        flash: &state.flash,
                    };
                    if self.tab == Tab::Files {
                        tree.folder(ui, dir, 0);
                    } else if let Some(repo) = ws.repos.iter().find(|r| r.root == *dir) {
                        if let Some(msg) = &repo.error {
                            ui.colored_label(colors().warn, msg);
                            return;
                        }
                        let mut push_row = |ui: &mut Ui| {
                            let row = workspace::push::offered()
                                && chrome::menu_row(ui, Icon::Send, "Push…", None, false).clicked();
                            if row {
                                push = Some(dir.clone());
                            }
                        };
                        if repo.changes.count == 0 {
                            push_row(ui);
                            ui.label(label("Working tree clean"));
                        } else {
                            let text = "Review and commit…";
                            if chrome::menu_row(ui, Icon::Check, text, None, false).clicked()
                                && let Some((_, first)) = repo.changes.list().first()
                            {
                                *tree.review = Some(dir.join(first));
                            }
                            push_row(ui);
                            ui.push_id(("git", dir), |ui| {
                                tree.changed(ui, &repo.changes, dir, dir, 0)
                            });
                        }
                    }
                }
                Tab::Agents => switch = self.agents(ui, index),
            });
        if new_in.is_some() && self.moving(index) {
            self.notice = "Wait until the files of this chat have moved.".into();
        } else if let Some(folder) = new_in {
            self.dialog = Dialog::NewFile {
                folder,
                name: String::new(),
                error: String::new(),
                focus: true,
            };
        }
        if let Some(i) = switch {
            self.activate(ctx, i);
            if ui.data_mut(|d| d.remove_temp::<bool>(egui::Id::new("same"))) == Some(true) {
                self.new_chat(ctx, true);
            }
        }
        if let Some(path) = impact {
            self.explore_file(ctx, path);
        }
        if let Some(path) = review {
            self.review_file(&path);
        }
        if let Some(root) = push {
            self.open_push(ctx, root);
        }
        if let Some(p) = open {
            self.open_file(ctx, p);
        }
        for dir in list {
            let generation = self.explorer[&index].generation;
            if self
                .explorer
                .get_mut(&index)
                .unwrap()
                .pending
                .insert(dir.clone())
            {
                self.background(ctx, move || {
                    Message::Listed(
                        index,
                        generation,
                        dir.clone(),
                        workspace::list(&dir).map_err(|e| e.to_string()),
                    )
                });
            }
        }
    }

    pub(super) fn open_file(&mut self, ctx: &Context, path: PathBuf) {
        self.open_at(ctx, path, None);
    }
    pub(super) fn session_file(&self, mut path: PathBuf) -> Result<PathBuf> {
        let i = self.desk.active;
        path = self.desk.session().current(&path);
        let roots = &self.desk.session().folders;
        // Prefer the working folder. For plain names and paths relative to
        // another project, allow only a unique indexed match. Preserve ./ and ../.
        let relative = (!path.as_os_str().is_empty()
            && path
                .components()
                .all(|part| matches!(part, std::path::Component::Normal(_))))
        .then(|| path.clone());
        if path.is_relative()
            && let Some(base) = roots.first()
        {
            path = base.join(path);
        }
        ensure!(
            path.starts_with(&self.store.media) || roots.iter().any(|d| path.starts_with(d)),
            "Outside the session folders."
        );
        if let Some(relative) = relative
            && let Some(ex) = self.explorer.get(&i)
            && !ex.workspace.truncated
            && &ex.workspace.roots == roots
            && !path.try_exists()?
        {
            let mut candidates = ex.workspace.files.iter().filter(|f| {
                if relative.parent() == Some(Path::new("")) {
                    return f.file_name() == relative.file_name();
                }
                roots.iter().any(|root| {
                    f.strip_prefix(root).is_ok_and(|value| {
                        value == relative
                            || root
                                .file_name()
                                .is_some_and(|name| relative.strip_prefix(name) == Ok(value))
                    })
                })
            });
            if let Some(first) = candidates.next() {
                ensure!(
                    candidates.next().is_none(),
                    "Several files named {}. Use a project-relative path.",
                    file_name(&path)
                );
                return Ok(first.clone());
            }
        }
        Ok(path)
    }

    #[cfg(windows)]
    pub(super) fn open_with(&self, path: PathBuf) -> Result<()> {
        use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
        use windows::Win32::UI::Shell::{OAIF_EXEC, OPENASINFO, SHOpenWithDialog};
        use windows::core::{HRESULT, HSTRING, PCWSTR};

        let file = model::normalise(&self.session_file(path)?)?;
        ensure!(
            self.desk
                .session()
                .folders
                .iter()
                .any(|root| file.starts_with(root)),
            "Outside the session folders."
        );
        ensure!(file.is_file(), "Choose a file to open.");
        let name = HSTRING::from(file.as_os_str());
        let info = OPENASINFO {
            pcszFile: PCWSTR(name.as_ptr()),
            oaifInFlags: OAIF_EXEC,
            ..Default::default()
        };
        let owner = HWND(self.dock.native_parent as *mut _);
        // The UTF-16 filename stays alive for the synchronous Windows picker.
        if let Err(e) = unsafe { SHOpenWithDialog(Some(owner), &info) }
            && e.code() != HRESULT::from_win32(ERROR_CANCELLED.0)
        {
            return Err(e.into());
        }
        Ok(())
    }

    pub(super) fn open_at(
        &mut self,
        ctx: &Context,
        path: PathBuf,
        jump: Option<crate::locations::Location>,
    ) {
        let i = self.desk.active;
        let roots = self.desk.session().folders.clone();
        let path = match self.session_file(path) {
            Ok(path) => path,
            Err(error) => {
                self.notice = error.to_string();
                return;
            }
        };
        if paint::is_image(&path) {
            if let Ok(p) = model::normalise(&path)
                && (p.starts_with(&self.store.media) || roots.iter().any(|r| p.starts_with(r)))
            {
                self.preview(ctx, p, None);
            } else {
                self.notice = "Image is outside the session folders.".into();
            }
            return;
        }
        self.background(ctx, move || {
            let mut jump = jump;
            let doc = Document::open(path.clone(), &roots).map_err(|error| {
                if error.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
                    anyhow::anyhow!("Could not find {} in the session folders. The file may have moved or the reference may be incomplete.", path.display())
                } else {
                    error.context(format!("Could not open {}", path.display()))
                }
            });
            if let (Ok(doc), Some(loc)) = (&doc, &mut jump) {
                loc.path.clone_from(&doc.path);
            }
            Message::Loaded(i, doc.map_err(|e| format!("{e:#}")), jump)
        });
    }
}
const ROOT_ROW: f32 = 30.;
const DIVIDER: f32 = 12.;

fn folder_divider(ui: &mut Ui, id: egui::Id, top: f32, limit: usize) {
    use egui::{CursorIcon, Rect, Sense, vec2};
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), DIVIDER), Sense::hover());
    let drag = ui
        .interact(r, id, Sense::click_and_drag())
        .on_hover_and_drag_cursor(CursorIcon::ResizeVertical)
        .on_hover_text("Drag to resize the folder list. Double-click to fit all folders.");
    let hot = drag.hovered() || drag.dragged() || drag.has_focus();
    let ink = if hot {
        colors().accent
    } else {
        colors().border
    };
    ui.painter()
        .hline(r.x_range(), r.center().y, Stroke::new(1_f32, ink));
    ui.painter().rect_filled(
        Rect::from_center_size(r.center(), vec2(34., 3.)),
        2.,
        if hot { ink } else { colors().faint },
    );
    drag.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Resize folder list")
    });
    if drag.double_clicked() {
        ui.data_mut(|d| d.remove::<usize>(id));
        ui.ctx().request_repaint();
    } else if drag.dragged()
        && let Some(pointer) = drag.interact_pointer_pos()
    {
        let rows = ((pointer.y - top - DIVIDER * 0.5) / ROOT_ROW).round() as usize;
        ui.data_mut(|d| d.insert_temp(id, rows.clamp(1, limit)));
        ui.ctx().request_repaint();
    }
}

fn workspace_root(
    ui: &mut Ui,
    state: &mut Explorer,
    index: usize,
    tab: Tab,
    locked: bool,
    remove: &mut Option<PathBuf>,
) -> Option<PathBuf> {
    use egui::{Align2, FontId, Rect, Sense, vec2};
    let ws = &state.workspace;
    // Later the button above says it, and the files stay where they are.
    if state.loading && ws.children.is_empty() {
        dots::line(ui, Sign::Load, label("Reading folders…"));
    }
    if ws.truncated {
        ui.colored_label(
            colors().warn,
            "Partial scan. Open a smaller folder to see more.",
        );
    }
    let roots = ws.tabs();
    if roots.is_empty() {
        if !state.loading {
            ui.label(label("Choose a folder or clone a repository."));
        }
        return None;
    }
    let visible: Vec<_> = roots
        .iter()
        .enumerate()
        .filter_map(|(i, dir)| {
            let repo = ws.repos.iter().find(|r| r.root == *dir);
            (tab == Tab::Files || repo.is_some()).then_some((i, dir, repo))
        })
        .collect();
    let Some((first, _, _)) = visible.first() else {
        ui.label(label("No Git repositories found."));
        return None;
    };
    if !visible.iter().any(|(i, _, _)| *i == state.repo) {
        state.repo = *first;
    }
    if tab == Tab::Files || roots.len() > 1 {
        // Fit whole folder rows, reserving room for files and the commit panel.
        // Each session and view keeps its own manual limit across refreshes.
        let reserve = if tab == Tab::Changes { 208. } else { 142. };
        let available = ui.available_rect_before_wrap();
        let limit = (((available.height() - reserve - DIVIDER) / ROOT_ROW).floor() as usize)
            .clamp(1, visible.len());
        let id = ui.id().with(("workspace roots", index, tab as u8));
        let divider = id.with("divider");
        let rows = ui
            .data(|d| d.get_temp::<usize>(divider))
            .unwrap_or(limit)
            .min(limit);
        let height = rows as f32 * ROOT_ROW;
        let view = (state.repo, rows, visible.len());
        let mut scroll = ScrollArea::vertical()
            .id_salt(id)
            .min_scrolled_height(ROOT_ROW)
            .max_height(height)
            .auto_shrink([false, false]);
        // Reveal the selection on resize, without fighting deliberate scrolling.
        if ui.data(|d| d.get_temp(id)) != Some(view) {
            let selected = visible
                .iter()
                .position(|(i, _, _)| *i == state.repo)
                .unwrap_or_default();
            let start = selected.saturating_add(1).saturating_sub(rows);
            let end = selected.min(visible.len() - rows);
            let current = ui
                .data(|d| d.get_temp::<f32>(id.with("offset")))
                .unwrap_or_default();
            scroll = scroll.vertical_scroll_offset(
                current.clamp(start as f32 * ROOT_ROW, end as f32 * ROOT_ROW),
            );
            ui.data_mut(|d| d.insert_temp(id, view));
        }
        let list = scroll.show_rows(ui, ROOT_ROW, visible.len(), |ui, rows| {
            for &(i, dir, repo) in &visible[rows] {
                let mut name = file_name(dir);
                if roots
                    .iter()
                    .any(|d| d != dir && d.file_name() == dir.file_name())
                    && let Some(parent) = dir.parent()
                {
                    name = format!("{}/{}", file_name(parent), name);
                }
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), ROOT_ROW), Sense::hover());
                let mut target = r;
                let removable = tab == Tab::Files && !locked && ws.roots.contains(dir);
                if removable {
                    target.max.x -= 24.;
                }
                let resp = ui.interact(target, ui.id().with(("root", dir)), Sense::click());
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name)
                });
                let resp = resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(dir.display().to_string());
                if resp.clicked() {
                    state.repo = i;
                }
                let active = state.repo == i;
                let color = if active { colors().fg } else { colors().muted };
                let p = ui.painter();
                let row = r.shrink2(vec2(0., 1.));
                choice_background(ui, row, &resp, active, Color32::TRANSPARENT);
                Icon::Folder.draw(
                    p,
                    r.left_center() + vec2(16., 0.),
                    15.,
                    if active { colors().accent } else { color },
                );
                if removable {
                    let close =
                        Rect::from_center_size(r.right_center() - vec2(12., 0.), vec2(20., 20.));
                    let dismiss = ui.interact(close, resp.id.with("remove"), Sense::click());
                    chrome::close_mark(p, &dismiss, colors().muted);
                    if art::named(dismiss, "Remove folder from this session").clicked() {
                        *remove = Some(dir.clone());
                    }
                    egui::Popup::context_menu(&resp)
                        .frame(chrome::menu_frame(ui.ctx()))
                        .show(|ui| {
                            ui.set_width(212.);
                            ui.spacing_mut().item_spacing.y = 0.;
                            if chrome::menu_row(ui, Icon::Close, "Remove from session", None, false)
                                .clicked()
                            {
                                *remove = Some(dir.clone());
                                ui.close();
                            }
                        });
                }
                let mut text = target.shrink2(vec2(8., 0.));
                text.min.x = r.left() + 31.;
                if let Some(repo) = repo
                    && repo.changes.count > 0
                {
                    let count = p.text(
                        text.right_center(),
                        Align2::RIGHT_CENTER,
                        repo.changes.count.to_string(),
                        FontId::monospace(11.5),
                        color,
                    );
                    text.max.x = count.left() - 8.;
                }
                let font = if active {
                    FontId::new(13., bold())
                } else {
                    FontId::proportional(13.)
                };
                chrome::line(p, text, &name, font, color);
            }
        });
        ui.data_mut(|d| d.insert_temp(id.with("offset"), list.state.offset.y));
        if visible.len() > 1 {
            folder_divider(ui, divider, available.top(), limit);
        } else {
            ui.separator();
        }
    }
    roots.into_iter().nth(state.repo)
}

fn more_rows(ui: &mut Ui, key: egui::Id, shown: usize, total: usize) {
    if shown < total
        && ui
            .button(format!("Show more · {} left", total - shown))
            .clicked()
    {
        ui.data_mut(|d| d.insert_temp(key, shown + 250));
    }
}
// Both repository views share the same row geometry, keyboard focus,
// disclosure controls and status colours.

struct Tree<'a> {
    ws: &'a Workspace,
    selected: Option<&'a Path>,
    open: &'a mut Option<PathBuf>,
    impact: &'a mut Option<PathBuf>,
    review: &'a mut Option<PathBuf>,
    new_in: Option<&'a mut Option<PathBuf>>,
    list: &'a mut Vec<PathBuf>,
    relist: &'a HashSet<PathBuf>,
    unread: &'a HashSet<PathBuf>,
    flash: &'a motion::Flash,
}
impl Tree<'_> {
    fn folder(&mut self, ui: &mut Ui, dir: &Path, depth: usize) {
        let Some(nodes) = self.ws.children.get(dir) else {
            if self.unread.contains(dir) {
                ui.label(label("Cannot read this folder"));
                return;
            }
            self.list.push(dir.to_owned());
            dots::line(ui, Sign::Load, label("Loading…"));
            return;
        };
        // The list of the folder above may no longer have it at all.
        let above = dir.parent().is_some_and(|dir| self.relist.contains(dir));
        if self.relist.contains(dir) && !above {
            self.list.push(dir.to_owned());
        }
        if nodes.is_empty() {
            ui.label(label("Empty folder"));
        }
        let key = ui.make_persistent_id(("files", dir));
        let shown = ui.data(|d| d.get_temp::<usize>(key)).unwrap_or(250);
        for node in nodes.iter().take(shown) {
            let path = &node.path;
            let repo = self.ws.repo_for(path);
            let state = repo.and_then(|r| r.status(path));
            if let Some(guide) = self.item(ui, path, depth, node.folder, false, state) {
                let top = ui.cursor().min.y;
                self.folder(ui, path, depth + 1);
                ui.painter().vline(
                    guide,
                    top..=ui.cursor().min.y,
                    Stroke::new(1_f32, colors().border),
                );
            }
        }
        more_rows(ui, key, shown, nodes.len());
    }

    fn changed(
        &mut self,
        ui: &mut Ui,
        changes: &workspace::ChangeTree,
        root: &Path,
        dir: &Path,
        depth: usize,
    ) {
        let key = ui.make_persistent_id(("git entries", dir));
        let shown = ui.data(|d| d.get_temp::<usize>(key)).unwrap_or(250);
        for (name, child) in changes.dirs.iter().take(shown) {
            let path = dir.join(name);
            if let Some(guide) = self.item(
                ui,
                &path,
                depth,
                true,
                changes.count <= 100,
                Some(&child.count.to_string()),
            ) {
                let top = ui.cursor().min.y;
                self.changed(ui, child, root, &path, depth + 1);
                ui.painter().vline(
                    guide,
                    top..=ui.cursor().min.y,
                    Stroke::new(1_f32, colors().border),
                );
            }
        }
        for (name, status) in changes
            .files
            .iter()
            .take(shown.saturating_sub(changes.dirs.len()))
        {
            self.item(ui, &root.join(name), depth, false, false, Some(status));
        }
        more_rows(ui, key, shown, changes.files.len() + changes.dirs.len());
    }

    /// The x coordinate of the indent guide is returned for open folders.
    fn item(
        &mut self,
        ui: &mut Ui,
        path: &Path,
        depth: usize,
        folder: bool,
        default_open: bool,
        state: Option<&str>,
    ) -> Option<f32> {
        use egui::{Align2, FontId, vec2};
        let x = ((depth.min(12) * 12) as f32).min((ui.available_width() - 132.).max(0.));
        let name = file_name(path);
        let id = ui.make_persistent_id(("open", path));
        let mut expanded = folder
            && ui.data(|d| d.get_temp::<bool>(id)).unwrap_or_else(|| {
                default_open || self.selected.is_some_and(|p| p.starts_with(path))
            });
        let active = self.selected == Some(path);
        let deleted = state.is_some_and(history::deleted);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 25.), egui::Sense::hover());
        let mut target = r;
        let mut show_add = false;
        if folder && let Some(new_in) = self.new_in.as_deref_mut() {
            target.max.x -= 24.;
            let button = egui::Rect::from_min_max(target.right_top(), r.max);
            let add = ui.interact(button, id.with("add file"), egui::Sense::click());
            show_add = ui.rect_contains_pointer(r) || add.has_focus();
            if show_add {
                choice_background(ui, button.shrink(1.), &add, false, Color32::TRANSPARENT);
                Icon::NewFile.draw(ui.painter(), button.center(), 15., colors().fg);
            }
            if art::named(add, &format!("Add file in {name}")).clicked() {
                *new_in = Some(path.to_owned());
                expanded = true;
                ui.data_mut(|d| d.insert_temp(id, true));
            }
        }
        let resp = ui.interact(target, id.with("row"), egui::Sense::click());
        if ui.is_rect_visible(r) {
            let p = ui.painter();
            choice_background(
                ui,
                if show_add { target } else { r },
                &resp,
                active,
                Color32::TRANSPARENT,
            );
            let base = r.left_center() + vec2(x, 0.);
            let repo = self.ws.repo_for(path);
            let light = self.flash.light(ui.ctx(), path, folder && !expanded);
            if light > 0. {
                // The colors of a diff, also for what Git does not know.
                let ink = match state {
                    Some(state) if !folder => history::status_ink(state),
                    _ => colors().good,
                };
                p.rect_filled(r, 5., ink.gamma_multiply(0.24 * light));
                let edge = egui::Rect::from_min_size(r.min, vec2(2.5, r.height()));
                p.rect_filled(edge, 1., ink.gamma_multiply(light));
            }

            let ink = match state {
                Some(state) if !folder && state != "•" => history::status_ink(state),
                _ => colors().fg,
            };
            if folder {
                (if expanded { Icon::Down } else { Icon::Right }).draw(
                    p,
                    base + vec2(8., 0.),
                    12.,
                    colors().muted,
                );
                Icon::Folder.draw(p, base + vec2(23., 0.), 15., colors().muted);
            } else {
                art::file_icon(p, base + vec2(23., 0.), path);
            }
            let caption =
                if let Some(repo) = repo.filter(|r| r.root == *path && !r.branch.is_empty()) {
                    format!("{name}  ·  {}", repo.branch)
                } else {
                    name.clone()
                };
            // Reserve the add-file target even before hover so long names
            // keep their ellipsis in place as the pointer crosses the tree.
            let mut clip = target;
            clip.max.x = (clip.max.x - 3.).min(r.right() - if state.is_some() { 22. } else { 3. });
            clip.min.x = base.x + 36.;
            chrome::line(p, clip, &caption, FontId::proportional(13.5), ink);
            if let Some(state) = state.filter(|_| !show_add) {
                if state == "•" {
                    p.circle_filled(r.right_center() - vec2(10., 0.), 2.7, colors().warn);
                } else {
                    p.text(
                        r.right_center() - vec2(7., 0.),
                        Align2::RIGHT_CENTER,
                        if state == "??" { "U" } else { state },
                        FontId::monospace(11.),
                        ink,
                    );
                }
            }
        }
        let hint = if deleted {
            format!("Deleted · {}", path.display())
        } else {
            path.display().to_string()
        };
        let impact = !deleted && crate::intelligence::supported(path);
        if !folder && (impact || state.is_some()) {
            egui::Popup::context_menu(&resp)
                .frame(chrome::menu_frame(ui.ctx()))
                .show(|ui| {
                    ui.set_width(220.);
                    ui.spacing_mut().item_spacing.y = 0.;
                    if state.is_some()
                        && chrome::menu_row(ui, Icon::FileText, "Review changes", None, false)
                            .clicked()
                    {
                        *self.review = Some(path.to_owned());
                        ui.close();
                    }
                    let text = if state.is_some() {
                        "Explore change impact"
                    } else {
                        "Explore file impact"
                    };
                    if impact && chrome::menu_row(ui, Icon::Branch, text, None, false).clicked() {
                        *self.impact = Some(path.to_owned());
                        ui.close();
                    }
                });
        }
        if art::named(resp, &hint).clicked() {
            if folder {
                expanded = !expanded;
                ui.data_mut(|d| d.insert_temp(id, expanded));
            } else if deleted {
                *self.review = Some(path.to_path_buf());
            } else {
                *self.open = Some(path.to_path_buf());
            }
        }
        (expanded && depth < 40).then_some(r.left() + x + 8.)
    }
}
