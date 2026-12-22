use super::*;

impl App {
    pub(super) fn dialogs(&mut self, ctx: &Context) {
        let dialog = self.dialog.clone();
        let name = match &dialog {
            Dialog::Worktrees => "Git worktrees",
            Dialog::None => return,
            Dialog::EditSession(_) => "Rename and color session",
            Dialog::SessionTemplates if self.session_editor.finding() => "Find Git projects",
            Dialog::SessionTemplates => "New session",
            Dialog::Stack => return self.stack_dialog(ctx),
            Dialog::PromptPreview => "Prompt preview",
            Dialog::Palette => "Search everywhere",
            Dialog::Code => "Code intelligence",
            Dialog::Macro(_, _) => "Model macro",
            Dialog::Setup | Dialog::Appearance | Dialog::Learning | Dialog::About => "Settings",
            Dialog::Connect(Provider::Claude) => "Set up Claude Code",
            Dialog::Connect(Provider::Codex) => "Set up Codex",
            Dialog::Stats => "Usage",
            Dialog::Commit => "Commit details",
            Dialog::Schedule => "Automations",
            Dialog::Updates => "Provider updates",
            Dialog::GitHub => "Clone from GitHub",
            Dialog::NewFile { .. } => "Add file",
            Dialog::Help => "Commands",
            Dialog::Terminal(_) => "Open in your terminal",
            Dialog::Update(_) => "Update CLI?",
            Dialog::Unsafe(_, _) => "Allow unrestricted access?",
            Dialog::Closing => "Close initd?",
            Dialog::Remove(_) => "Remove automation?",
        };
        let mut close = false;
        let id = egui::Id::new(("dialog", name));
        let mut area = egui::Modal::default_area(id);
        if matches!(dialog, Dialog::Schedule | Dialog::Remove(_)) {
            area = area.anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(46., -36.));
        }
        let modal = egui::Modal::new(id).area(area)
            .frame(Frame::popup(ctx.style().as_ref()).inner_margin(16))
            .show(ctx, |ui| {
                let wide = matches!(dialog, Dialog::Stats | Dialog::Commit);
                let usage = dialog == Dialog::Stats;
                let results = dialog == Dialog::Code && self.explorer.get(&self.desk.active)
                    .is_some_and(|ex| ex.code.service.is_some());
                ui.set_width((ctx.content_rect().width() - 80.).min(if dialog == Dialog::Schedule { 474. } else if usage {
                    1080.
                } else if wide || results {
                    875.
                } else {
                    590.
                }));
                let room = ctx.content_rect().height() - 110.;
                if dialog == Dialog::SessionTemplates {
                    // Keep the template strip stationary as folder warnings appear.
                    ui.set_height(room.min(450.));
                } else if wide || results {
                    ui.set_height(room.min(if usage { 780. } else { 580. }));
                } else {
                    ui.set_max_height(room);
                }
                if usage {
                    // Usage draws its own breadcrumb header with a close button.
                    self.dialog_content(ui, ctx, &dialog);
                    return;
                }
                ui.horizontal(|ui| {
                    if let Dialog::Connect(p) = &dialog {
                        let (icon, ink) = Icon::route(Route::Single(*p));
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(22., 22.), egui::Sense::hover());
                        icon.draw(ui.painter(), rect.center(), 20., ink);
                    }
                    ui.label(title(name));
                    if matches!(dialog, Dialog::Appearance | Dialog::Setup | Dialog::Learning | Dialog::About) {
                        ui.add_space(12.);
                        ui.selectable_value(&mut self.dialog, Dialog::Appearance, "Appearance");
                        ui.selectable_value(&mut self.dialog, Dialog::Setup, "Providers");
                        ui.selectable_value(&mut self.dialog, Dialog::Learning, "Learning");
                        ui.selectable_value(&mut self.dialog, Dialog::About, "About");
                    }
                    if dialog == Dialog::Schedule {
                        ui.add_space(12.);
                        ui.selectable_value(&mut self.schedule.saved, false, "New");
                        ui.selectable_value(&mut self.schedule.saved, true, format!("Saved ({})", self.desk.schedules.len()));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let running = matches!(dialog, Dialog::Connect(p) if self.setup.connections[p as usize].running());
                        let finding = dialog == Dialog::SessionTemplates && self.session_editor.finding();
                        let label = if running { "Hide" } else if finding { "Back" } else { "Close" };
                        close = ui.add_enabled(!(finding && self.session_editor.finding_busy()), Button::new(label)).clicked();
                    });
                });
                ui.separator();
                if wide || results || dialog == Dialog::SessionTemplates {
                    self.dialog_content(ui, ctx, &dialog);
                } else {
                    ScrollArea::vertical()
                        .max_height(if dialog == Dialog::PromptPreview { room + 4. } else { room - 80. })
                        .id_salt((name, std::mem::discriminant(&dialog), dialog == Dialog::Schedule && self.schedule.saved))
                        .show(ui, |ui| self.dialog_content(ui, ctx, &dialog));
                }
            });
        // Escape is consumed by should_close, so evaluate it once.
        if (close || modal.should_close())
            && !(matches!(
                dialog,
                Dialog::Worktrees | Dialog::SessionTemplates | Dialog::Schedule
            ) && self.trees.busy)
        {
            if dialog == Dialog::SessionTemplates && self.session_editor.finding() {
                if !self.session_editor.finding_busy() {
                    self.session_editor.dismiss_finder();
                }
            } else {
                self.dialog = Dialog::None;
                self.commit = None;
            }
            ctx.request_repaint();
        } else if self.dialog == Dialog::None {
            // An action (e.g. opening a file) owns its new focus target.
            self.dialog_return_focus = None;
        }
    }

    fn dialog_content(&mut self, ui: &mut Ui, ctx: &Context, dialog: &Dialog) {
        match dialog {
            Dialog::Worktrees => self.tree_dialog(ui, ctx),
            Dialog::None => {}
            Dialog::EditSession(i) => self.edit_session_label(ui, ctx, *i),
            Dialog::SessionTemplates => self.session_templates(ui, ctx),
            Dialog::Stack => unreachable!(),
            Dialog::PromptPreview => self.prompt_preview(ui),
            Dialog::Palette => self.palette(ui, ctx),
            Dialog::Code => self.code_panel(ui, ctx),
            Dialog::Macro(p, id) => self.model_macro(ui, ctx, *p, id),
            Dialog::Setup => self.providers(ui, ctx),
            Dialog::Connect(p) => self.connect_dialog(ui, ctx, *p),
            Dialog::Learning => self.learning_settings(ui, ctx),
            Dialog::Appearance => self.appearance(ui, ctx),
            Dialog::About => about::show(self, ui, ctx),
            Dialog::Stats => self.usage(ui, ctx),
            Dialog::Commit => {
                if let Some(commit) = &mut self.commit {
                    commit.show(ui);
                }
            }
            Dialog::Schedule => self.schedules(ui, ctx),
            Dialog::Updates => self.updates(ui, ctx),
            Dialog::GitHub => self.github(ui, ctx),
            Dialog::NewFile { .. } => self.new_file_dialog(ui, ctx),
            Dialog::Help => {
                ui.label("Type @ for workspace files. Use $ for Codex skills or / for Claude skills. Tab completes a suggestion. Escape dismisses it.");
                for (cmd, action) in [
                    ("/model", "Search models and adjust reasoning"),
                    ("/permissions", "Choose a provider permission mode"),
                    ("/skills", "Browse skills for the selected provider"),
                    ("/new", "Open a blank session"),
                    ("/same", "New session with the same folders"),
                    ("/sessions", "Browse your sessions"),
                    (
                        "/clear, /clean, /reset",
                        "Reset context and mark the break in chat",
                    ),
                    ("/compact", "Compact the selected provider’s context"),
                    ("/context", "Show context use and compaction"),
                    ("/model name", "Choose a model, or default"),
                    ("/effort level", "Choose a reasoning effort, or default"),
                    ("/fast", "Turn Fast on or off"),
                    ("/exit", "Close this tab; the session stays under Sessions"),
                    ("/settings", "Appearance, providers and About"),
                    ("/usage", "Show token and cost statistics"),
                    ("/usage-limits", "Show subscription limits"),
                    ("/plugins", "Show the provider’s terminal instructions"),
                ] {
                    ui.horizontal(|ui| {
                        ui.monospace(cmd);
                        ui.label(action);
                    });
                }
                ui.label(label("Other Claude skill commands pass through unchanged. Unrecognised Codex commands stay in the draft."));
            }
            Dialog::Terminal(command) => {
                ui.label(format!("{command} uses the provider’s interactive interface. Your draft is unchanged and no turn was sent."));
                for &p in self.desk.session().order.route.providers() {
                    ui.add_space(6.);
                    ui.label(title(p.name()));
                    if matches!(command.as_str(), "/plugin" | "/plugins") {
                        let slash = if p == Provider::Claude {
                            "/plugin"
                        } else {
                            "/plugins"
                        };
                        ui.label(format!("Run {} in your terminal and type {slash} to use the menu where supported.",p.cli()));
                        copy(ui, ctx, &format!("{} plugin list", p.cli()));
                    } else {
                        ui.label(format!("Run {} in a terminal and use {command} there if your version supports it.",p.cli()));
                        copy(ui, ctx, p.cli());
                    }
                }
            }
            Dialog::Update(p) => {
                let p = *p;
                let i = p as usize;
                let info = &self.setup.info[i];
                if !self.update_available(p) || info.bundled() {
                    ui.label(
                        "The update is no longer confirmed. Check the installed version again.",
                    );
                    if ui.button("Back to providers").clicked() {
                        self.dialog = Dialog::Setup;
                    }
                    return;
                }
                ui.label(title(format!(
                    "{}   ·   {} → {}",
                    p.name(),
                    info.version,
                    self.desk.news.channels[i].latest
                )));
                ui.label("This runs the installed CLI’s updater. It may download and replace the CLI. The provider controls which release channel it uses.");
                ui.label(label(self.setup.info[i].exe.display().to_string()));
                copy(ui, ctx, &format!("{} update", p.cli()));
                let ready =
                    !self.setup.checking[i] && !self.setup.updating[i] && !self.provider_busy(p);
                if ui.add_enabled(ready, primary("Run updater")).clicked() {
                    let info = self.setup.info[i].clone();
                    self.setup.updating[i] = true;
                    self.background(ctx, move || {
                        Message::Updated(
                            p,
                            provider::update(p, &info).map_err(|e| format!("{e:#}")),
                        )
                    });
                    self.dialog = Dialog::Setup;
                }
            }
            Dialog::Unsafe(p, mode) => {
                ui.colored_label(colors().warn,format!("{} can change files outside your working folders and run commands without asking. Only use this in a trusted, isolated environment.",p.name()));
                ui.label("Scheduled prompts cannot use this permission.");
                if ui.button("Allow in this session").clicked() {
                    self.desk.session_mut().order.profiles[*p as usize].mode = mode.clone();
                    self.changed(ctx);
                    self.dialog = Dialog::None;
                }
            }
            Dialog::Closing => {
                self.learning.stop_button(ui);
                if self.workflows.values().any(workflows::Board::busy)
                    && ui.button("Stop active workflows").clicked()
                {
                    for board in self.workflows.values_mut() {
                        if let Some(c) = &mut board.controller
                            && c.busy()
                        {
                            let _ = c.stop(0);
                        }
                    }
                }
                if !self.jobs.is_empty() {
                    ui.label("Stop running sessions before closing.");
                }
                if !self.background_jobs.is_empty() {
                    ui.label("Background agents need initd to stay open.");
                    if ui.button("Stop background work").clicked() {
                        for ((index, _), job) in &self.background_jobs {
                            job.stop();
                            let s = &mut self.desk.sessions[*index];
                            if !s.queue.is_empty() {
                                s.paused = true;
                            }
                        }
                        ctx.request_repaint();
                    }
                }
                if self.dirty() {
                    ui.label("There are unsaved file edits.");
                }
                if self.explorer.values().any(|ex| !ex.saving.is_empty()) {
                    ui.label("Waiting for files to finish saving.");
                }
                if self.paint.editor.is_some() {
                    ui.label("Image edits are still open.");
                }
                if self.paint.busy() {
                    ui.label("Waiting for your images to finish saving.");
                }
                if self.setup.updating.contains(&true) {
                    ui.label("Wait for the CLI update to finish.");
                }
                for p in BOTH {
                    let connection = &self.setup.connections[p as usize];
                    if connection.running()
                        && ui.button(format!("Cancel {} setup", p.name())).clicked()
                    {
                        connection.cancel();
                    }
                }
                if self.github.busy {
                    ui.label("Wait for the GitHub request to finish.");
                }
                let close_label = if self.dirty() || self.paint.editor.is_some() {
                    "Discard unsaved edits and close"
                } else {
                    "Close initd"
                };
                if self.ready_to_exit() && ui.button(close_label).clicked() && self.save_now() {
                    self.ready_to_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Dialog::Remove(i) => {
                if !self.desk.schedules[*i].worktrees.is_empty() {
                    ui.label("Worktrees, branches and changes will remain on disk.");
                }
                ui.label(&self.desk.schedules[*i].task.draft.text);
                if ui.button("Remove automation").clicked() {
                    self.desk.schedules.remove(*i);
                    self.save_now();
                    self.dialog = Dialog::Schedule;
                }
            }
        }
    }

    fn new_file_dialog(&mut self, ui: &mut Ui, ctx: &Context) {
        let Dialog::NewFile {
            folder,
            name,
            error,
            focus,
        } = &mut self.dialog
        else {
            return;
        };
        ui.label(label(folder.display().to_string()));
        let edit = ui.add(
            TextEdit::singleline(name)
                .hint_text("File name")
                .desired_width(f32::INFINITY),
        );
        art::field_name(&edit, "File name");
        if std::mem::take(focus) {
            edit.request_focus();
        }
        if edit.changed() {
            error.clear();
        }
        if !error.is_empty() {
            ui.colored_label(colors().warn, error.as_str());
        }
        let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if ui
            .add_enabled(!name.trim().is_empty(), primary("Create file"))
            .clicked()
            || enter
        {
            match workspace::create_file(folder, name, &self.desk.session().folders) {
                Ok(path) => {
                    self.dialog = Dialog::None;
                    self.refresh(ctx, self.desk.active);
                    // Jump to the start in edit mode, including for a new Markdown file.
                    let start = crate::locations::Location {
                        path: path.clone(),
                        line: 1,
                        column: 1,
                    };
                    self.open_at(ctx, path, Some(start));
                }
                Err(e) => {
                    *error = format!("{e:#}");
                    edit.request_focus();
                }
            }
        }
    }

    fn appearance(&mut self, ui: &mut Ui, ctx: &Context) {
        let before = self.desk.appearance;
        let changed = self.theme_choices(ui);
        let prefs = &mut self.desk.appearance;
        ui.add_space(4.);
        ui.horizontal(|ui| {
            // Fixed steps: a slider would rescale under the pointer.
            let scale_label = ui.label("Interface scale");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ComboBox::from_id_salt("interface scale")
                    .selected_text(format!("{}%", prefs.scale))
                    .show_ui(ui, |ui| {
                        for scale in SCALES {
                            ui.selectable_value(&mut prefs.scale, scale, format!("{scale}%"));
                        }
                    })
                    .response
                    .labelled_by(scale_label.id)
                    .on_hover_text(format!(
                        "{} larger · {} smaller · {} resets",
                        shortcut("+"),
                        shortcut("−"),
                        shortcut("0")
                    ));
            });
        });
        preferences::setting_slider(
            ui,
            "Chat text",
            egui::Slider::new(&mut prefs.chat_size, 11..=24).suffix(" px"),
        );
        preferences::setting_slider(
            ui,
            "Code and editor",
            egui::Slider::new(&mut prefs.code_size, 10..=22).suffix(" px"),
        );
        preferences::setting_slider(
            ui,
            "Chat width",
            egui::Slider::new(&mut prefs.width, 640..=1160)
                .step_by(20.)
                .suffix(" px"),
        );
        preferences::setting_slider(
            ui,
            "Scroll speed",
            egui::Slider::new(&mut prefs.scroll, super::SCROLL_SPEEDS)
                .step_by(25.)
                .suffix("%"),
        )
        .on_hover_text("Mouse wheel and trackpad, everywhere in initd");
        ui.add_space(5.);
        ui.label(RichText::new("In chat").family(bold()));
        preferences::setting_switch(ui, &mut prefs.thumbnails, "Show thumbnail stack");
        preferences::setting_switch(ui, &mut prefs.agents, "Show agent list");
        preferences::setting_switch(ui, &mut prefs.reply_suggestions, "Suggest next reply · uses provider tokens")
            .on_hover_text("After a reply, ask the provider for a short draft. Both providers may use an extra request. Press Tab to edit it before sending.");
        preferences::setting_switch(ui, &mut prefs.keep_details, "Save tool output and reasoning summaries")
            .on_hover_text("New replies only. Tool output can contain sensitive data. Saved locally without encryption.");
        ui.separator();
        if ui.button("Restore defaults").clicked() {
            *prefs = Default::default();
        }
        if changed || before != *prefs {
            self.changed(ctx);
        }
    }

    fn providers(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.label(label(
            "Installed CLI versions are compared with the latest releases on npm.",
        ));
        for p in BOTH {
            let i = p as usize;
            let check = &self.setup.versions[i];
            if !self.setup.info[i].version.is_empty()
                && !self.setup.updating[i]
                && !self.setup.connections[i].running()
                && matches!(check, VersionCheck::Unchecked | VersionCheck::Checked(_))
                && !check.fresh()
            {
                self.check_versions(p, ctx);
            }
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                let info = &self.setup.info[i];
                let checking = self.setup.checking[i] || self.setup.updating[i];
                let installed = !info.version.is_empty();
                let bundled = info.bundled();
                let running = self.provider_busy(p);
                let versions = &self.setup.versions[i];
                let fetching = matches!(versions, VersionCheck::Checking);
                let available = self.update_available(p);
                let tags = &self.desk.news.channels[i];
                ui.horizontal_wrapped(|ui| {
                    ui.label(title(p.name()));
                    if self.setup.connections[i].running() {
                        ui.label("Setup in progress");
                    } else if self.setup.updating[i] {
                        ui.label("Updating…");
                    } else if checking {
                        ui.label("Checking…");
                    } else if !installed {
                        ui.colored_label(colors().warn, "Not found");
                    } else if info.signed_in {
                        ui.colored_label(colors().good, "Signed in");
                    } else {
                        ui.colored_label(colors().warn, "Check sign-in");
                    }
                });
                if installed {
                    ui.label(format!(
                        "Installed {}    ·    {} models",
                        info.version,
                        info.models.len()
                    ))
                    .on_hover_text(info.exe.display().to_string());
                    if !self.setup.updating[i] {
                        if fetching {
                            ui.label(label("Checking for updates…"));
                        } else if let VersionCheck::Failed(error) = versions {
                            ui.colored_label(
                                colors().warn,
                                "Couldn’t check for updates. Try again.",
                            )
                            .on_hover_text(error);
                        } else if versions.fresh() && !checking {
                            let (color, status) = match tags.compare_installed(&info.version) {
                                Some(std::cmp::Ordering::Less) => {
                                    (colors().blue, "Update available")
                                }
                                Some(std::cmp::Ordering::Equal) => (colors().good, "Up to date"),
                                Some(std::cmp::Ordering::Greater) => {
                                    (colors().good, "Ahead of latest")
                                }
                                None => (colors().warn, "Can’t compare versions"),
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.colored_label(color, status);
                                ui.label(label(format!("·   Latest {}", tags.latest)));
                            });
                        }
                    }
                    if bundled {
                        ui.label(label(
                            "Bundled CLI. Update the desktop app that supplied it.",
                        ));
                    }
                }
                if !info.notice.is_empty() {
                    ui.colored_label(colors().warn, &info.notice);
                }
                ui.horizontal_wrapped(|ui| {
                    if let Some(action) = self.setup.connect_action(p)
                        && ui.add(primary(action)).clicked()
                    {
                        self.dialog = Dialog::Connect(p);
                    }
                    if ui
                        .add_enabled(!checking && !fetching, Button::new("Check again"))
                        .clicked()
                    {
                        self.inspect(p, true, ctx);
                        if installed {
                            self.check_versions(p, ctx);
                        }
                    }
                    if available
                        && !checking
                        && !bundled
                        && ui
                            .add_enabled(
                                !running,
                                primary(&format!(
                                    "Update to {}…",
                                    self.desk.news.channels[i].latest
                                )),
                            )
                            .on_disabled_hover_text("Finish running tasks before updating.")
                            .clicked()
                    {
                        self.dialog = Dialog::Update(p);
                    }
                });
            });
        }
        if ui.button("View provider releases").clicked() {
            self.dialog = Dialog::Updates;
        }
        ui.separator();
        self.provider_defaults(ui, ctx);
    }

    fn schedules(&mut self, ui: &mut Ui, ctx: &Context) {
        if self.trees.busy {
            ui.spinner();
            ui.label("Preparing worktrees…");
            return;
        }
        if !self.schedule.error.is_empty() {
            ui.colored_label(colors().warn, &self.schedule.error);
        }
        ui.label(label("Runs on this computer while initd is open. Busy or paused sessions and missed times are skipped."));
        if self.schedule.saved {
            self.saved_automations(ui, ctx);
            return;
        }

        let s = &self.desk.sessions[self.desk.active];
        if self
            .schedule
            .source
            .as_ref()
            .is_none_or(|(id, folders)| *id != s.id || *folders != s.folders)
        {
            self.schedule.source = Some((s.id.clone(), s.folders.clone()));
            self.schedule.selection.worktrees.clear();
            self.schedule.selection.folders.clone_from(&s.folders);
        }
        let selection = &mut self.schedule.selection;
        let other = selection.target(s, &[]);
        let target = other.as_ref().unwrap_or(s);
        let mut order = self.desk.chat_order(target);
        for profile in &mut order.profiles {
            profile.freehand_meter.clear();
        }
        let mut pending = None;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(title("Chat draft"));
                ui.label(label(s.name()));
            });
            if s.draft.text.trim().is_empty() {
                ui.label(label("Type a prompt in chat first."));
            } else {
                ui.label(&s.draft.text);
            }
            ui.separator();
            ui.label(label(order.describe()));
        });
        ui.add_space(5.);
        let mut edited = false;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(title("Local time"));
                edited = selection.button(ui, &s.folders, false);
            });
            if selection.folders.is_empty() {
                ui.label(label("Choose folders with the local time button."));
            } else {
                for path in &selection.folders {
                    let mode = if selection.worktrees.contains(path) { "Worktree" } else { "Shared" };
                    let full = path.display().to_string();
                    ui.add(egui::Label::new(label(format!("{mode} · {full}"))).truncate())
                        .on_hover_text(full);
                }
                if !selection.worktrees.is_empty() {
                    ui.label(label("Runs reuse the isolated checkouts. Project rules from the source folders stay there."));
                } else if selection.folders != s.folders {
                    ui.label(label("Runs in a separate session with these folders."));
                }
            }
            preferences::setting_switch(ui, &mut self.schedule.start_paused, "Start paused");
        });
        ui.add_space(5.);
        if edited {
            ctx.request_repaint();
            return;
        }
        ui.vertical_centered(|ui| {
            let task = Pending {
                order,
                draft: s.draft.clone(),
            };
            let valid = (|| -> Result<()> {
                ensure!(!target.folders.is_empty(), "");
                ensure!(!s.draft.text.trim().is_empty(), "");
                ensure!(
                    s.draft.images.is_empty()
                        && s.draft.markdown.is_empty()
                        && !self.documents.pending(s),
                    "Schedule a text prompt without attachments."
                );
                ensure!(
                    !s.draft.text.trim_start().starts_with('/'),
                    "Schedule a prompt instead of a command."
                );
                ensure!(
                    !s.order
                        .route
                        .providers()
                        .iter()
                        .any(|p| s.order.profiles[*p as usize].unrestricted()),
                    "Choose a restricted permission mode."
                );
                Prepared::from(&task, target, &self.setup.info)?;
                Ok(())
            })();
            if let Err(e) = &valid
                && !e.to_string().is_empty()
            {
                ui.colored_label(colors().warn, e.to_string());
            }
            if ui
                .add_enabled(
                    valid.is_ok(),
                    primary("Schedule draft").min_size(egui::vec2(ui.available_width(), 30.)),
                )
                .clicked()
            {
                pending = Some(Schedule {
                    worktrees: vec![],
                    session: target.id.clone(),
                    task,
                    hour: selection.hour,
                    minute: selection.minute,
                    repeat: model::Repeat::from_days(selection.days),
                    enabled: !self.schedule.start_paused,
                    last_day: None,
                    status: "Scheduled".into(),
                });
            }
        });
        if let Some(schedule) = pending {
            if let Some(target) = other {
                let isolated = selection.worktrees.clone();
                self.prepare_automation(
                    ctx,
                    automation::Change {
                        index: None,
                        schedule,
                        target,
                        isolated,
                    },
                );
            } else {
                self.desk.schedules.push(schedule);
                self.schedule.source = None;
                self.schedule.error.clear();
                self.schedule.saved = true;
                self.changed(ctx);
            }
        }
    }

    fn saved_automations(&mut self, ui: &mut Ui, ctx: &Context) {
        if self.desk.schedules.is_empty() {
            ui.label("No saved automations. Write a prompt in chat, then choose New.");
        }
        let mut change = false;
        let mut pending = None;
        for (i, a) in self.desk.schedules.iter_mut().enumerate() {
            if i > 0 {
                ui.add_space(8.);
            }
            ui.push_id(i, |ui| {
                let border = if a.enabled {
                    colors().blue.gamma_multiply(0.55)
                } else {
                    colors().edge
                };
                card().stroke(Stroke::new(1_f32, border)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let name = format!("{} automation", a.task.order.route.name());
                    change |= preferences::setting_switch(ui, &mut a.enabled, &name).changed();
                    if let Some(source) = self.desk.sessions.iter().find(|s| s.id == a.session) {
                        let roots = source
                            .folders
                            .iter()
                            .map(|p| {
                                a.worktrees
                                    .iter()
                                    .find(|(_, checkout)| checkout == p)
                                    .map_or_else(|| p.clone(), |(root, _)| root.clone())
                            })
                            .collect::<Vec<_>>();
                        let mut selection = automation::Selection {
                            hour: a.hour,
                            minute: a.minute,
                            days: a.repeat.days(),
                            folders: roots.clone(),
                            worktrees: a.worktrees.iter().map(|(root, _)| root.clone()).collect(),
                        };
                        let locked = !a.task.order.profiles[a.task.order.primary() as usize]
                            .project_rules
                            .is_empty();
                        if selection.button(ui, &roots, locked) {
                            let mut proposed = a.clone();
                            proposed.hour = selection.hour;
                            proposed.minute = selection.minute;
                            proposed.repeat = model::Repeat::from_days(selection.days);
                            if let Some(target) = selection.target(source, &a.worktrees) {
                                pending = Some(automation::Change {
                                    index: Some(i),
                                    schedule: proposed,
                                    target,
                                    isolated: selection.worktrees,
                                });
                            } else {
                                *a = proposed;
                                change = true;
                            }
                        }
                        for (root, checkout) in &a.worktrees {
                            let branch = self
                                .trees
                                .branch_for(checkout)
                                .unwrap_or("Check Git worktrees");
                            ui.label(label(format!("Isolated · {} · {branch}", file_name(root))))
                                .on_hover_text(checkout.display().to_string());
                        }
                    }
                    ui.separator();
                    ui.label(&a.task.draft.text);
                    if let Some(target) = self.desk.sessions.iter().find(|s| s.id == a.session) {
                        ui.label(label(format!(
                            "{} · {}",
                            target.name(),
                            target
                                .folders
                                .iter()
                                .map(|p| file_name(p))
                                .collect::<Vec<_>>()
                                .join(", ")
                        )));
                    }
                    ui.label(label(a.task.order.describe()));
                    if let Some((provider, instructions)) = a.task.macros().first() {
                        ui.collapsing(format!("Saved {} instructions", provider.name()), |ui| {
                            ui.add(egui::Label::new(instructions).wrap().selectable(true));
                        });
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(if a.enabled {
                            label("Active").color(colors().blue).family(bold())
                        } else {
                            label("Paused").family(bold())
                        });
                        if !a.status.is_empty() && a.status != "Scheduled" {
                            ui.add_sized(
                                [(ui.available_width() - 92.).max(40.), 24.],
                                egui::Label::new(label(&a.status)).truncate(),
                            )
                            .on_hover_text(&a.status);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Remove").clicked() {
                                self.dialog = Dialog::Remove(i);
                            }
                        });
                    });
                })
            });
        }
        if let Some(change) = pending {
            self.prepare_automation(ctx, change);
        } else if change {
            self.changed(ctx);
        }
    }

    fn updates(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.label("Check the Claude and Codex release feeds and CLI versions on npm.");
        ui.label(label("Pin ideas and add private notes. Only features reported by your installed CLIs appear in model menus."));
        let busy = self.setup.feed_busy.iter().any(|b| *b)
            || self
                .setup
                .versions
                .iter()
                .any(|v| matches!(v, VersionCheck::Checking));
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!busy, primary(if busy { "Checking…" } else { "Check now" }))
                .clicked()
            {
                self.feeds(ctx);
            }
            if ui
                .checkbox(&mut self.desk.news.watch, "Check daily while open")
                .changed()
            {
                if self.desk.news.watch && !busy {
                    self.feeds(ctx);
                }
                self.changed(ctx);
            }
            ui.checkbox(&mut self.setup.pins_only, "Pinned only");
            ui.checkbox(&mut self.setup.desktop_only, "Desktop mentions");
            if self.desk.news.items.iter().any(|e| e.pinned)
                && ui
                    .button("Copy shortlist")
                    .on_hover_text("Copy all pinned releases, links and notes")
                    .clicked()
            {
                ctx.copy_text(self.desk.news.shortlist());
            }
            if ui.button("Mark all read").clicked() {
                self.desk.news.changes.clear();
                for item in &mut self.desk.news.items {
                    item.unread = false;
                }
                self.changed(ctx);
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.hyperlink_to("Claude changelog", "https://claude.com/changelog");
            ui.hyperlink_to(
                "Codex changelog",
                "https://developers.openai.com/codex/changelog/",
            );
            if let Some(when) = crate::model::local_time(self.desk.news.checked)
                && self.desk.news.checked > 0
            {
                ui.label(label(format!(
                    "Last check · {}",
                    when.strftime("%d %b %H:%M")
                )));
            }
        });
        if !self.setup.pins_only && !self.setup.desktop_only {
            for p in BOTH {
                let i = p as usize;
                let tags = &self.desk.news.channels[i];
                if tags.latest.is_empty() {
                    continue;
                }
                let available = self.update_available(p);
                ui.horizontal_wrapped(|ui| {
                    let cached = if self.setup.versions[i].fresh() {
                        ""
                    } else {
                        "Cached · "
                    };
                    ui.label(format!("{cached}{} CLI · {}", p.name(), tags.label()));
                    if available && ui.small_button("Review update").clicked() {
                        self.dialog = Dialog::Setup;
                    }
                });
            }
        }
        for p in BOTH {
            if let VersionCheck::Failed(e) = &self.setup.versions[p as usize] {
                ui.colored_label(colors().warn, format!("{} versions · {e}", p.name()));
            }
        }
        for s in &self.setup.updates_note {
            if !s.is_empty() {
                ui.colored_label(colors().warn, s);
            }
        }
        if !self.setup.pins_only && !self.setup.desktop_only && !self.desk.news.changes.is_empty() {
            ui.separator();
            ui.label(title("CLI changes"));
            for item in &self.desk.news.changes {
                ui.colored_label(colors().good, item);
            }
        }
        let mut changed = false;
        for item in self
            .desk
            .news
            .items
            .iter_mut()
            .filter(|i| !self.setup.pins_only || i.pinned)
            .filter(|i| !self.setup.desktop_only || i.desktop())
        {
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .small_button(if item.pinned { "Unpin" } else { "Pin" })
                    .clicked()
                {
                    item.pinned = !item.pinned;
                    changed = true;
                }
                ui.label(label(format!(
                    "{}   ·   {}",
                    item.provider.name(),
                    item.date
                )));
                if item.unread {
                    ui.colored_label(colors().good, "New");
                }
            });
            if ui.hyperlink_to(&item.title, &item.url).clicked() {
                item.unread = false;
                changed = true;
            }
            if !item.summary.is_empty() {
                ui.add(egui::Label::new(label(&item.summary)).wrap());
            }
            if item.pinned {
                changed |= ui
                    .add(
                        TextEdit::multiline(&mut item.note)
                            .id_salt(("release note", &item.url, &item.title))
                            .desired_rows(1)
                            .desired_width(f32::INFINITY)
                            .char_limit(2000)
                            .hint_text("What would be useful in initd?"),
                    )
                    .changed();
            }
        }
        if changed {
            self.changed(ctx);
        }
    }

    fn github(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.label("Allow a one-time scan with your signed-in GitHub CLI account. Only names and visibility are requested, 50 repositories per page.");
        ui.label(label("Recent commits uses GitHub’s contribution history. All accessible includes your own, organisation and collaborator repositories."));
        let mut scan = false;
        let mut more = false;
        let mut clone = None;
        let view = &mut self.github;
        ui.add_enabled_ui(!view.busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut changed = ui
                    .selectable_value(&mut view.committed, true, "Recent commits")
                    .changed();
                changed |= ui
                    .selectable_value(&mut view.committed, false, "All accessible")
                    .changed();
                if changed {
                    view.page = Page::default();
                    view.notice.clear();
                }
                scan = ui.add(primary("Allow scan")).clicked();
            });
            if !view.page.items.is_empty() {
                ui.add(
                    TextEdit::singleline(&mut view.query)
                        .hint_text("Filter results")
                        .desired_width(f32::INFINITY),
                );
                for repo in view
                    .page
                    .items
                    .iter()
                    .filter(|r| r.name.to_lowercase().contains(&view.query.to_lowercase()))
                {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Clone…").clicked() {
                            clone = Some(repo.clone());
                        }
                        ui.label(&repo.name);
                        if repo.private {
                            ui.label(label("Private"));
                        }
                    });
                }
                more = view.page.cursor.is_some() && ui.button("Load next 50").clicked();
            }
        });
        if !view.notice.is_empty() {
            ui.colored_label(colors().warn, &view.notice);
        }
        if view.busy {
            Flick::busy(ui);
        }
        if scan || more {
            view.busy = true;
            view.notice.clear();
            if scan {
                view.page = Page::default();
            }
            let committed = view.committed;
            let cursor = view.page.cursor.clone();
            self.background(ctx, move || {
                Message::Github(workspace::github(committed, cursor).map_err(|e| format!("{e:#}")))
            });
        } else if let Some(repo) = clone
            && let Some(dir) = rfd::FileDialog::new()
                .set_title(format!("Choose parent folder for {}", repo.name))
                .pick_folder()
        {
            view.busy = true;
            view.notice.clear();
            let owner = self.desk.active;
            self.background(ctx, move || {
                Message::Cloned(
                    owner,
                    workspace::clone_repo(repo, dir).map_err(|e| format!("{e:#}")),
                )
            });
        }
    }
}
fn copy(ui: &mut Ui, ctx: &Context, text: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.monospace(text);
        if ui.small_button("Copy").clicked() {
            ctx.copy_text(text.to_owned());
        }
    });
}
