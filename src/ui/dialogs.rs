use super::*;

impl App {
    pub(super) fn dialogs(&mut self, ctx: &Context) {
        let dialog = self.dialog.clone();
        if dialog != Dialog::Setup {
            self.setup.confirm_update = None;
        }
        if dialog != Dialog::Palette {
            self.palette.stop();
        }
        if dialog != Dialog::Plugins {
            self.plugins.close();
        }
        let name = match &dialog {
            Dialog::Worktrees => self.trees.heading().0,
            Dialog::None => return,
            Dialog::EditSession(_) => "Rename session",
            Dialog::SessionTemplates if self.session_editor.finding() => "Find Git projects",
            Dialog::SessionTemplates => "New session",
            Dialog::Stack => return self.stack_dialog(ctx),
            Dialog::PromptPreview => "Prompt preview",
            Dialog::Palette => self.palette.window().0,
            Dialog::Code => "Code index",
            Dialog::Macro(_, _) => "Model macro",
            Dialog::Setup
            | Dialog::Plugins
            | Dialog::Appearance
            | Dialog::Learning
            | Dialog::About => "Settings",
            Dialog::Connect(Provider::Claude) => "Set up Claude Code",
            Dialog::Connect(Provider::Codex) => "Set up Codex",
            Dialog::Stats => "Usage",
            Dialog::Commit => "Commit details",
            Dialog::Review => "Review changes",
            Dialog::Push => "Push",
            Dialog::Reply => "Changes in this reply",
            Dialog::Schedule => "Automations",
            Dialog::GitHub => "Clone from GitHub",
            Dialog::NewFile { .. } => "Add file",
            Dialog::Help => "Commands",
            Dialog::Terminal(_) => "Open in your terminal",
            Dialog::Unsafe(_, _) => "Allow unrestricted access?",
            Dialog::Closing => "Close initd?",
            Dialog::Remove(_) => "Remove automation?",
            #[cfg(any(windows, target_os = "macos"))]
            Dialog::DiscardNote(_) => "Discard this note?",
            #[cfg(any(windows, target_os = "macos"))]
            Dialog::ProjectCommands => "Project commands",
            #[cfg(any(windows, target_os = "macos"))]
            Dialog::SetUp(..) => "Set up the new worktree?",
        };
        let mut close = false;
        let id = egui::Id::new(("dialog", name));
        let mut area = egui::Modal::default_area(id);
        if matches!(dialog, Dialog::Schedule | Dialog::Remove(_)) {
            area = area.anchor(egui::Align2::LEFT_BOTTOM, egui::vec2(46., -36.));
        }
        let settings = matches!(
            dialog,
            Dialog::Appearance | Dialog::Setup | Dialog::Plugins | Dialog::Learning | Dialog::About
        );
        // The native macOS window controls sit over the tab strip and don't
        // scale with the app. Keep the whole settings frame below them.
        let mut settings_bounds = ctx.content_rect().shrink(12.);
        if settings {
            let top = if cfg!(target_os = "macos") {
                session_tabs::HEIGHT.max(32. / ctx.zoom_factor())
            } else {
                12.
            };
            settings_bounds.min.y = ctx.content_rect().top() + top;
            // The frame already fits this viewport. Constraining the previous
            // size can push the title under the tab strip while zoom changes.
            area = area
                .anchor(egui::Align2::LEFT_TOP, egui::vec2(12., top))
                .constrain(false);
        }
        let prompt: Option<(Icon, f32)> = match &dialog {
            Dialog::SessionTemplates if !self.session_editor.finding() => {
                Some((Icon::Folder, 510.))
            }
            Dialog::Worktrees => Some((self.trees.heading().1, 620.)),
            Dialog::Push => Some((Icon::Branch, 590.)),
            Dialog::Unsafe(_, _) => Some((Icon::Unlocked, 482.)),
            #[cfg(any(windows, target_os = "macos"))]
            Dialog::DiscardNote(_) => Some((Icon::File, 408.)),
            #[cfg(any(windows, target_os = "macos"))]
            Dialog::SetUp(..) => Some((Icon::Terminal, 482.)),
            _ => None,
        };
        let compact = matches!(dialog, Dialog::EditSession(_) | Dialog::Palette);
        let mut frame = chrome::compact_frame(ctx);
        if settings {
            frame = frame.fill(colors().canvas);
        } else if !compact && prompt.is_none() {
            frame = frame.inner_margin(16);
        }
        let modal = egui::Modal::new(id).area(area)
            .frame(frame)
            .show(ctx, |ui| {
                if settings {
                    close = self.settings_page(ui, ctx, settings_bounds.size() - egui::Vec2::splat(2.));
                    return;
                }
                if compact {
                    let width = if dialog == Dialog::Palette { self.palette.window().1 } else { 434. };
                    ui.set_width(width.min(ctx.content_rect().width() - 42.));
                    ui.spacing_mut().item_spacing.y = 0.;
                    close = chrome::compact_header(ui, name);
                    self.dialog_content(ui, ctx, &dialog);
                    return;
                }
                if let Some((icon, width)) = prompt {
                    ui.set_width(width.min(ctx.content_rect().width() - 42.));
                    if dialog == Dialog::SessionTemplates {
                        // Keep the header and footer anchored when the first folder is added.
                        ui.set_height((ctx.content_rect().height() - 42.).min(488.));
                    }
                    close = prompt_header(ui, icon, name);
                    Frame::new()
                        .inner_margin(egui::Margin::symmetric(20, 15))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            if matches!(dialog, Dialog::Worktrees | Dialog::Push) {
                                ui.set_max_height((ctx.content_rect().height()-136.).max(140.));
                                ScrollArea::vertical().id_salt(name)
                                    .show(ui, |ui| self.dialog_content(ui, ctx, &dialog));
                            } else {
                                self.dialog_content(ui, ctx, &dialog);
                            }
                        });
                    return;
                }
                let wide = matches!(
                    dialog,
                    Dialog::Stats | Dialog::Commit | Dialog::Review | Dialog::Reply
                );
                let usage = dialog == Dialog::Stats;
                let diff = matches!(dialog, Dialog::Commit | Dialog::Review | Dialog::Reply);
                let results = dialog == Dialog::Code && self.explorer.get(&self.desk.active)
                    .is_some_and(|ex| ex.code.service.is_some());
                let multi = results && self.desk.session().folders.len() > 1;
                let width = match dialog {
                    Dialog::Schedule => 474.,
                    _ if usage || diff => 1080.,
                    _ if multi => 1000.,
                    _ if wide || results => 875.,
                    _ => 590.,
                };
                ui.set_width((ctx.content_rect().width() - 80.).min(width));
                let room = ctx.content_rect().height() - 110.;
                if dialog == Dialog::SessionTemplates {
                    // The project finder needs room for its results.
                    ui.set_height(room.min(450.));
                } else if wide || results {
                    ui.set_height(room.min(if usage || diff { 780. } else if multi { 710. } else { 580. }));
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
                    if dialog == Dialog::Schedule {
                        ui.add_space(12.);
                        let saved = format!("Saved ({})", self.desk.schedules.len());
                        chrome::segments(ui, &mut self.schedule.saved, &[(false, "New"), (true, &saved)]);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let running = matches!(dialog, Dialog::Connect(p) if self.setup.connections[p as usize].running());
                        let finding = dialog == Dialog::SessionTemplates && self.session_editor.finding();
                        let busy = (finding && self.session_editor.finding_busy()) || (dialog == Dialog::GitHub && self.github.busy);
                        let label = match &dialog {
                            Dialog::Closing => "Keep open",
                            Dialog::Remove(_) => "Cancel",
                            _ if running => "Hide",
                            _ if finding || dialog == Dialog::GitHub => "← Back to session",
                            _ => "Close",
                        };
                        close = ui.add_enabled(!busy, Button::new(label)).clicked();
                        if busy {
                            // From right to left here.
                            ui.label("Waiting for repositories or Git clone…");
                            // Flick is at work in the GitHub dialog itself.
                            if finding {
                                dots::show(ui, Sign::Work);
                            }
                        }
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
            if dialog == Dialog::GitHub {
                if !self.github.busy {
                    self.dialog = Dialog::SessionTemplates;
                }
            } else if dialog == Dialog::SessionTemplates && self.session_editor.finding() {
                if !self.session_editor.finding_busy() {
                    self.session_editor.dismiss_finder();
                }
            } else if matches!(dialog, Dialog::Remove(_)) {
                self.dialog = Dialog::Schedule;
            } else {
                self.dialog = Dialog::None;
                self.commit = None;
                self.review = None;
                self.past = None;
                let comments = &mut self.desk.session_mut().comments;
                comments.retain(|c| !c.blank());
                self.close_push();
                #[cfg(any(windows, target_os = "macos"))]
                if let Dialog::SetUp(folders, _) = dialog {
                    // A no to this worktree says nothing about the others.
                    self.set_up(ctx, folders[1..].to_vec());
                }
            }
            ctx.request_repaint();
        } else if self.dialog == Dialog::None {
            #[cfg(any(windows, target_os = "macos"))]
            if matches!(dialog, Dialog::DiscardNote(_)) {
                ctx.request_repaint();
                return;
            }
            // An action (e.g. opening a file) owns its new focus target.
            self.dialog_return_focus = None;
        }
    }

    fn settings_page(&mut self, ui: &mut Ui, ctx: &Context, size: egui::Vec2) -> bool {
        use egui::{Align2, FontId, Rect, UiBuilder, vec2};

        // Use the window bounds for every section. Only the body scrolls.
        const HEADER: f32 = 46.;
        let (_, bounds) = ui.allocate_space(size);
        let sidebar = (size.x * 0.21).clamp(144., 232.);
        let rail = Rect::from_min_size(bounds.min, vec2(sidebar, size.y));
        let c = colors();
        ui.painter().rect_filled(
            rail,
            egui::CornerRadius {
                nw: 8,
                sw: 8,
                ..Default::default()
            },
            c.surface,
        );
        ui.painter()
            .vline(rail.right(), rail.y_range(), Stroke::new(1_f32, c.edge));
        ui.painter().text(
            rail.left_top() + vec2(18., HEADER / 2.),
            Align2::LEFT_CENTER,
            "Settings",
            FontId::new(16., bold()),
            c.fg,
        );
        let items = [
            (Dialog::Appearance, Icon::Paintbrush, "Appearance"),
            (Dialog::Setup, Icon::Package, "Providers"),
            (Dialog::Plugins, Icon::Plug, "Plugins"),
            (Dialog::Learning, Icon::Sparkle, "Learning"),
            (Dialog::About, Icon::Info, "About"),
        ];
        let mut section = "";
        let mut nav = ui.new_child(UiBuilder::new().max_rect(rail.shrink(8.)));
        nav.add_space(HEADER - 4.);
        nav.spacing_mut().item_spacing.y = 2.;
        for (page, icon, name) in items {
            let (r, response) =
                nav.allocate_exact_size(vec2(nav.available_width(), 32.), egui::Sense::click());
            if response.clicked() {
                self.dialog = page.clone();
            }
            let active = self.dialog == page;
            if active {
                section = name;
            }
            choice_background(&nav, r, &response, active, Color32::TRANSPARENT);
            let ink = if active || response.hovered() || response.has_focus() {
                c.fg
            } else {
                c.muted
            };
            icon.draw(nav.painter(), r.left_center() + vec2(17., 0.), 16., ink);
            nav.painter().text(
                r.left_center() + vec2(34., 0.),
                Align2::LEFT_CENTER,
                name,
                FontId::proportional(14.),
                ink,
            );
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, name)
            });
            response.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        let mut main = bounds;
        main.min.x = rail.right() + 1.;
        let inset = ((main.width() - 780.) / 2.).max(16.);
        let header = Rect::from_min_size(main.min, vec2(main.width(), HEADER));
        ui.painter().text(
            header.left_center() + vec2(inset, 0.),
            Align2::LEFT_CENTER,
            section,
            FontId::new(16., bold()),
            c.fg,
        );
        ui.painter().hline(
            header.x_range(),
            header.bottom(),
            Stroke::new(1_f32, c.edge),
        );
        let mut controls = ui.new_child(
            UiBuilder::new()
                .max_rect(header.shrink2(vec2(10., 0.)))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        let close = Icon::Close
            .button(&mut controls, 30., false, "Close settings")
            .clicked();
        main.min.y = header.bottom() + 1.;
        let appearance = self.dialog == Dialog::Appearance;
        let bottom = main.bottom();
        if appearance {
            main.max.y -= 46.;
        }
        let mut body = ui.new_child(UiBuilder::new().max_rect(main));
        body.set_clip_rect(main.intersect(ui.clip_rect()));
        let page = self.dialog.clone();
        if page == Dialog::Plugins {
            let area = main.shrink2(vec2(inset, 12.));
            self.plugins_body(&mut body, ctx, area);
            return close;
        }
        ScrollArea::vertical()
            .id_salt(("settings body", std::mem::discriminant(&page)))
            .auto_shrink([false, false])
            .show(&mut body, |ui| {
                let content = ui.available_rect_before_wrap().shrink2(vec2(inset, 0.));
                ui.scope_builder(UiBuilder::new().max_rect(content), |ui| {
                    let pad = 12.;
                    if appearance {
                        ui.spacing_mut().item_spacing.y = if main.height() < 620. {
                            2.
                        } else if main.height() < 660. {
                            3.
                        } else {
                            4.
                        };
                    } else {
                        ui.spacing_mut().item_spacing.x = 10.;
                    }
                    ui.add_space(pad);
                    ui.set_width(content.width());
                    self.dialog_content(ui, ctx, &page);
                    ui.add_space(pad);
                });
            });
        if appearance {
            let footer = Rect::from_min_max(main.left_bottom(), egui::pos2(main.right(), bottom))
                .shrink2(vec2(inset, 0.));
            ui.painter()
                .hline(footer.x_range(), footer.top(), Stroke::new(1_f32, c.edge));
            let mut actions = ui.new_child(
                UiBuilder::new()
                    .max_rect(footer)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            if actions.button("Restore defaults").clicked() {
                self.desk.appearance = Default::default();
                self.changed(ctx);
            }
        }
        close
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
            Dialog::Plugins => unreachable!(),
            Dialog::Connect(p) => self.connect_dialog(ui, ctx, *p),
            Dialog::Learning => self.learning_settings(ui, ctx),
            Dialog::Appearance => self.appearance(ui, ctx),
            Dialog::About => about::show(self, ui, ctx),
            Dialog::Stats => self.usage(ui, ctx),
            Dialog::Commit => self.commit_details(ui, ctx),
            Dialog::Review => self.review_changes(ui, ctx),
            Dialog::Push => self.push_view(ui, ctx),
            Dialog::Reply => self.reply_changes(ui, ctx),
            Dialog::Schedule => self.schedules(ui, ctx),
            Dialog::GitHub => self.github(ui, ctx),
            Dialog::NewFile { .. } => self.new_file_dialog(ui, ctx),
            Dialog::Help => {
                // Keep the tab strip and Close in place when switching to shorter lists.
                let height = (ctx.content_rect().height() - 230.).clamp(100., 395.);
                let id = ui.id().with("command category");
                let mut category = ui.data(|d| d.get_temp::<usize>(id)).unwrap_or_default();
                chrome::segments(
                    ui,
                    &mut category,
                    &[(0, "Chat"), (1, "Sessions"), (2, "Tools")],
                );
                ui.data_mut(|d| d.insert_temp(id, category));
                ScrollArea::vertical()
                    .id_salt(("command rows", category))
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.;
                        ui.label(label("Type @ for workspace files. Use $ for Codex skills or / for Claude skills. Tab completes a suggestion. Escape dismisses it."));
                        for (tab, heading, commands) in [
                            (
                                1,
                                "Sessions",
                                &[
                                    ("/new", "Open a blank session"),
                                    ("/same", "New session with the same folders"),
                                    ("/sessions", "Browse your sessions"),
                                    ("/exit", "Close the tab and keep the session"),
                                ][..],
                            ),
                            (
                                0,
                                "Models and access",
                                &[
                                    ("/model", "Search models and adjust reasoning"),
                                    ("/model name", "Choose a model, or default"),
                                    ("/effort level", "Choose a reasoning effort, or default"),
                                    ("/fast", "Turn Fast on or off"),
                                    ("/permissions", "Choose a provider permission mode"),
                                ],
                            ),
                            (
                                0,
                                "Conversation",
                                &[
                                    ("/context", "Show context use and compaction"),
                                    ("/compact", "Compact the selected provider’s context"),
                                    (
                                        "/clear, /clean, /reset",
                                        "Reset context and keep paused prompts on hold",
                                    ),
                                ],
                            ),
                            (
                                2,
                                "Tools and settings",
                                &[
                                    ("/skills", "Browse skills for the selected provider"),
                                    ("/plugins", "Manage Claude and Codex plugins"),
                                    ("/settings", "Open settings"),
                                    ("/usage", "Show token and cost statistics"),
                                    ("/usage-limits", "Show subscription limits"),
                                ],
                            ),
                        ] {
                            if tab != category {
                                continue;
                            }
                            section(ui, heading);
                            for &(cmd, action) in commands {
                                ui.horizontal(|ui| {
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(182., 20.),
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.set_width(182.);
                                            ui.label(RichText::new(cmd).monospace().size(12.5));
                                        },
                                    );
                                    ui.add(egui::Label::new(RichText::new(action).size(13.5)).wrap());
                                });
                            }
                        }
                        ui.label(label("Other Claude skill commands pass through unchanged. Unrecognised Codex commands stay in the draft."));
                    });
            }
            Dialog::Terminal(command) => {
                ui.label(format!(
                    "{command} opens the provider’s interactive menu in a terminal."
                ));
                inset().show(ui, |ui| {
                    ui.label("Your draft is unchanged. No message was sent.");
                });
                for &p in self.desk.session().order.route.providers() {
                    ui.add_space(6.);
                    ui.horizontal(|ui| {
                        let (icon, ink) = Icon::route(Route::Single(p));
                        let (_, rect) = ui.allocate_space(egui::vec2(20., 20.));
                        icon.draw(ui.painter(), rect.center(), 18., ink);
                        ui.label(title(p.name()));
                    });
                    ui.label(format!(
                        "Run {} in a terminal and use {command} there if your version supports it.",
                        p.cli()
                    ));
                    copy(ui, ctx, p.cli());
                }
            }
            Dialog::Unsafe(p, mode) => {
                let session = session_tabs::tab_name(self.desk.session());
                ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 180.).max(60.))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (icon, ink) = Icon::route(Route::Single(*p));
                            let (r, _) = ui.allocate_exact_size(egui::vec2(18., 18.), egui::Sense::hover());
                            icon.draw(ui.painter(), r.center(), 16., ink);
                            ui.strong(p.name());
                            ui.separator();
                            ui.add(egui::Label::new(label(&session)).truncate()).on_hover_text(&session);
                        });
                        ui.add_space(5.);
                        inset().stroke(Stroke::new(1_f32, colors().warn)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.strong(format!("{} can run commands without asking.", p.name()));
                            ui.label("It can also change files outside your working folders. Only allow this in a trusted, isolated environment.");
                        });
                        ui.add_space(4.);
                        ui.label("This permission applies only to this session. Scheduled prompts cannot use it.");
                    });
                ui.add_space(10.);
                // Bound the action row to its controls, even in a tall viewport.
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(danger("Allow in this session").min_size(egui::vec2(148., 32.)))
                            .clicked()
                        {
                            self.desk.session_mut().order.profiles[*p as usize].mode = mode.clone();
                            self.changed(ctx);
                            self.dialog = Dialog::None;
                        }
                        if ui
                            .add(Button::new("Cancel").min_size(egui::vec2(76., 32.)))
                            .clicked()
                        {
                            self.dialog = Dialog::None;
                        }
                    });
                });
            }
            Dialog::Closing => {
                self.learning.stop_button(ui);
                if !self.jobs.is_empty() {
                    section(ui, "Stop running sessions before closing.");
                    let mut running = self.jobs.keys().copied().collect::<Vec<_>>();
                    running.sort_unstable();
                    for i in running {
                        let job = &self.jobs[&i];
                        ui.horizontal(|ui| {
                            let session = &self.desk.sessions[i];
                            let name = format!("{} · {}", job.route.name(), session.name());
                            ui.allocate_ui(
                                egui::vec2((ui.available_width() - 80.).max(40.), 24.),
                                |ui| {
                                    ui.add(egui::Label::new(&name).truncate())
                                        .on_hover_text(name);
                                },
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add_enabled(!job.stopping(), Button::new("Stop"))
                                        .clicked()
                                    {
                                        job.stop();
                                    }
                                },
                            );
                        });
                    }
                }
                if !self.background_jobs.is_empty() {
                    section(ui, "Background agents need initd to stay open.");
                    for &(i, provider) in self.background_jobs.keys() {
                        ui.label(format!(
                            "{} · {}",
                            self.desk.sessions[i].name(),
                            provider.name()
                        ));
                    }
                    ui.label(label(
                        "Stopping background work pauses waiting queues in those sessions.",
                    ));
                    if ui.add(danger("Stop background work")).clicked() {
                        for ((index, _), job) in &self.background_jobs {
                            job.stop();
                            let s = &mut self.desk.sessions[*index];
                            if !s.queue.is_empty() {
                                s.hold();
                            }
                        }
                        ctx.request_repaint();
                    }
                }
                if self.dirty() {
                    section(ui, "Unsaved file edits");
                    let mut review = None;
                    for (i, session) in self.desk.sessions.iter().enumerate() {
                        let Some(ex) = self.explorer.get(&i) else {
                            continue;
                        };
                        for (n, doc) in ex.docs.iter().enumerate().filter(|(_, d)| d.dirty()) {
                            ui.horizontal(|ui| {
                                let name = format!("{} · {}", file_name(&doc.path), session.name());
                                ui.allocate_ui(
                                    egui::vec2((ui.available_width() - 80.).max(40.), 24.),
                                    |ui| {
                                        ui.add(egui::Label::new(name).truncate())
                                            .on_hover_text(doc.path.display().to_string());
                                    },
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.button("Review").clicked() {
                                            review = Some((i, n));
                                        }
                                    },
                                );
                            });
                        }
                    }
                    if let Some((i, n)) = review {
                        self.dialog = Dialog::None;
                        if self.desk.active != i {
                            self.activate(ctx, i);
                        }
                        // Select the unsaved buffer directly, including files moved on disk.
                        let ex = self.explorer.get_mut(&i).unwrap();
                        ex.leave(ctx, i, n, None);
                        ex.active = Some(n);
                        ex.close_dirty = None;
                        self.show_editor();
                        self.focus_prompt = false;
                        ctx.request_repaint();
                        return;
                    }
                }
                if self.undoing.is_some() {
                    ui.label("Waiting for files to be put back.");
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
                if self.plugins.changing() {
                    ui.label("Wait for the plugin change to finish. It can take a few minutes.");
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
                for draft in self.drafts.values().filter(|d| d.running()) {
                    if ui.button("Stop the commit").clicked() {
                        draft.stop();
                    }
                }
                for push in self.pushes.values().filter(|p| p.running()) {
                    if ui.button("Stop the push").clicked() {
                        push.stop();
                    }
                }
                if self.pushes.values().any(history::Push::asking_host) {
                    ui.label("Wait for the Git host to answer.");
                }
                ui.separator();
                let exit = if self.dirty() || self.paint.editor.is_some() {
                    danger("Discard unsaved edits and close")
                } else {
                    primary("Close initd")
                };
                if ui.add_enabled(self.ready_to_exit(), exit).clicked() && self.save_now() {
                    self.ready_to_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            #[cfg(any(windows, target_os = "macos"))]
            Dialog::ProjectCommands => self.commands_dialog(ui, ctx),
            #[cfg(any(windows, target_os = "macos"))]
            Dialog::SetUp(..) => self.set_up_dialog(ui, ctx),
            #[cfg(any(windows, target_os = "macos"))]
            Dialog::DiscardNote(id) => {
                if let Some(text) = self.dock.note(*id) {
                    inset().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let name = text
                            .lines()
                            .map(str::trim)
                            .find(|line| !line.is_empty())
                            .unwrap_or("Untitled note");
                        ui.add(egui::Label::new(title(chrome::short(name, 60))).truncate());
                        ui.label(label(format!(
                            "{} · {}",
                            model::count(text.lines().count(), "line"),
                            model::count(text.chars().count(), "character")
                        )));
                    });
                }
                ui.label("Closing this tab permanently discards the temporary note.");
                ui.add_space(10.);
                ui.separator();
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(danger("Discard note").min_size(egui::vec2(105., 32.)))
                            .clicked()
                        {
                            self.dock.discard_note(*id);
                            self.dialog_return_focus = None;
                            self.dialog = Dialog::None;
                        }
                        if ui
                            .add(
                                Button::new("Keep editing")
                                    .min_size(egui::vec2(103., 32.))
                                    .corner_radius(5),
                            )
                            .clicked()
                        {
                            self.dialog = Dialog::None;
                        }
                    })
                });
            }
            Dialog::Remove(i) => {
                let a = &self.desk.schedules[*i];
                inset().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(title(format!(
                        "{}   ·   {}",
                        a.task.order.route.name(),
                        automation::Selection {
                            hour: a.hour,
                            minute: a.minute,
                            days: a.repeat.days(),
                            ..Default::default()
                        }
                        .caption()
                    )));
                    ui.label(&a.task.draft.text);
                });
                ui.label("Future runs will stop. Session history and files will stay on disk.");
                if !a.worktrees.is_empty() {
                    section(ui, "Kept on disk");
                    for (_, checkout) in &a.worktrees {
                        ui.add(
                            egui::Label::new(
                                RichText::new(checkout.display().to_string()).monospace(),
                            )
                            .wrap(),
                        );
                    }
                    ui.label("Worktrees, branches and changes will remain on disk.");
                }
                if ui.add(danger("Remove automation")).clicked() {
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
        inset().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(label("Parent folder"));
            ui.add(egui::Label::new(folder.display().to_string()).wrap());
        });
        section(ui, "File name");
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
        // Fixed steps: a slider would rescale under the pointer.
        preferences::setting_list(
            ui,
            "Interface scale",
            &mut prefs.scale,
            &SCALES.map(|scale| (scale, format!("{scale}%"))),
        )
        .on_hover_text(format!(
            "{} larger · {} smaller · {} resets",
            shortcut("+"),
            shortcut("−"),
            shortcut("0")
        ));
        preferences::setting_slider(ui, "Chat text", &mut prefs.chat_size, 11..=24, 1., " px");
        preferences::setting_slider(
            ui,
            "Code and editor",
            &mut prefs.code_size,
            10..=22,
            1.,
            " px",
        );
        preferences::setting_slider(ui, "Chat width", &mut prefs.width, 640..=1160, 20., " px");
        preferences::setting_slider(
            ui,
            "Scroll speed",
            &mut prefs.scroll,
            super::SCROLL_SPEEDS,
            25.,
            "%",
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
        if cfg!(any(windows, target_os = "macos")) {
            preferences::setting_switch(
                ui,
                &mut prefs.keep_awake,
                "Keep the computer awake while agents work",
            )
            .on_hover_text(
                "The screen can still turn off. Closing the lid still puts the computer to sleep.",
            );
        }
        if cfg!(any(windows, target_os = "macos")) {
            notices::settings(ui, prefs, &mut self.notices);
        }
        preferences::setting_switch(
            ui,
            &mut prefs.alerts,
            if cfg!(target_os = "macos") {
                "Dock alert when a chat finishes or needs you"
            } else {
                "Taskbar alert when a chat finishes or needs you"
            },
        )
        .on_hover_text("Only while you work in another app.");
        if changed || before != *prefs {
            self.changed(ctx);
        }
    }

    fn confirm_cli_update(&mut self, ui: &mut Ui, ctx: &Context, p: Provider) {
        let i = p as usize;
        let info = &self.setup.info[i];
        ui.separator();
        if !self.update_available(p) || info.bundled() {
            ui.label("The update is no longer confirmed. Check the installed version again.");
            if ui.button("Cancel").clicked() {
                self.setup.confirm_update = None;
            }
            return;
        }
        ui.strong(format!(
            "Update {} to {}?",
            p.name(),
            self.desk.news.channels[i].latest
        ));
        ui.label("The installed updater may download and replace this CLI. Its release channel determines the installed version.");
        ui.add(egui::Label::new(RichText::new(info.exe.display().to_string()).monospace()).wrap());
        copy(ui, ctx, &format!("{} update", p.cli()));
        if self.plugins.changes(p) {
            ui.label("Wait for the plugin change to finish.");
        }
        let ready = !self.setup.checking[i]
            && !self.setup.updating[i]
            && !self.provider_busy(p)
            && !self.plugins.changes(p);
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(ready, primary("Run updater")).clicked() {
                let info = self.setup.info[i].clone();
                self.setup.updating[i] = true;
                self.setup.confirm_update = None;
                self.background(ctx, move || {
                    Message::Updated(p, provider::update(p, &info).map_err(|e| format!("{e:#}")))
                });
            }
            if ui.button("Cancel").clicked() {
                self.setup.confirm_update = None;
            }
        });
    }

    fn providers(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.label(label(
            "Installed CLI versions are compared with the latest releases on npm.",
        ));
        ui.add_space(4.);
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
                ui.spacing_mut().item_spacing.y = 4.;
                let info = &self.setup.info[i];
                let checking = self.setup.checking[i] || self.setup.updating[i];
                let version_known = !info.version.is_empty();
                let installed = version_known || !info.exe.as_os_str().is_empty();
                let bundled = info.bundled();
                let running = self.provider_busy(p);
                let versions = &self.setup.versions[i];
                let fetching = matches!(versions, VersionCheck::Checking);
                let available = version_known && self.update_available(p);
                let tags = &self.desk.news.channels[i];
                let header = ui.horizontal_wrapped(|ui| {
                    ui.set_height(26.);
                    let (icon, ink) = Icon::route(Route::Single(p));
                    let (_, slot) = ui.allocate_space(egui::vec2(18., 18.));
                    icon.draw(ui.painter(), slot.center(), 17., ink);
                    ui.label(title(p.name()));
                    if self.setup.connections[i].running() {
                        ui.label("Setup in progress");
                    } else if checking && !installed {
                        dots::show(ui, Sign::Load);
                        ui.label("Checking…");
                    } else if !installed {
                        ui.colored_label(colors().warn, "Not found");
                    } else if info.signed_in {
                        ui.colored_label(colors().good, "Signed in");
                    } else {
                        ui.colored_label(colors().warn, "Check sign-in");
                    }
                });
                let result = self.setup.update_result[i].as_ref();
                if installed || result.is_some() {
                    let installed_version = if version_known {
                        format!("Installed {}", provider_status::version(&info.version))
                    } else if installed {
                        "Installed".to_owned()
                    } else {
                        "Not detected".to_owned()
                    };
                    ui.label(format!(
                        "{installed_version}    ·    {}",
                        model::count(info.models.len(), "model")
                    ))
                    .on_hover_text(info.exe.display().to_string());
                    // Reserve the same row for every check state. A label alone
                    // is shorter than a horizontal row containing version tags.
                    ui.horizontal(|ui| {
                        ui.set_height(24.);
                        let (color, status) = if self.setup.updating[i] {
                            (colors().muted, "Installing update…")
                        } else if result.is_some_and(Result::is_err) {
                            (colors().warn, "Update failed")
                        } else if (fetching || checking) && result.is_some() {
                            (colors().muted, "Verifying installation…")
                        } else if fetching || checking {
                            (colors().muted, "Checking for updates…")
                        } else if !version_known {
                            (colors().muted, "Version unavailable")
                        } else if let VersionCheck::Failed(_) = versions {
                            (colors().warn, "Couldn’t check for updates. Try again.")
                        } else if versions.fresh() {
                            match tags.compare_installed(&info.version) {
                                Some(std::cmp::Ordering::Less) => {
                                    (colors().accent, "Update available")
                                }
                                Some(std::cmp::Ordering::Equal) => (colors().good, "Up to date"),
                                Some(std::cmp::Ordering::Greater) => {
                                    (colors().good, "Ahead of latest")
                                }
                                None => (colors().warn, "Can’t compare versions"),
                            }
                        } else {
                            (colors().muted, "Version not checked")
                        };
                        provider_status::indicator(
                            ui,
                            if color == colors().warn {
                                None
                            } else if self.setup.updating[i] {
                                Some(Sign::Work)
                            } else {
                                (checking || fetching).then_some(Sign::Load)
                            },
                            color,
                        );
                        ui.colored_label(color, status);
                        if let Some(Ok(log) | Err(log)) = result {
                            provider_status::details(ui, log);
                        } else if let VersionCheck::Failed(error) = versions {
                            provider_status::details(ui, error);
                        } else if !tags.latest.is_empty() {
                            ui.add(
                                egui::Label::new(label(format!("·   Latest {}", tags.latest)))
                                    .truncate(),
                            );
                        }
                    });
                    if bundled {
                        ui.label(label(
                            "Bundled CLI. Update the desktop app that supplied it.",
                        ));
                    }
                }
                if !info.notice.is_empty() {
                    ui.colored_label(colors().warn, &info.notice);
                }
                let short_version = self.desk.news.channels[i].latest.len() <= 16;
                let mut actions = |ui: &mut Ui| {
                    if ui
                        .add_enabled(!checking && !fetching, Button::new("Check again"))
                        .clicked()
                    {
                        self.setup.update_result[i] = None;
                        self.inspect(p, true, ctx);
                        if version_known {
                            self.check_versions(p, ctx);
                        }
                    }
                    if let Some(action) = self.setup.connect_action(p)
                        && ui.add(primary(action)).clicked()
                    {
                        self.dialog = Dialog::Connect(p);
                    }
                    if available
                        && !checking
                        && !bundled
                        && ui
                            .add_enabled(
                                !running,
                                primary(&if short_version {
                                    format!("Update to {}…", self.desk.news.channels[i].latest)
                                } else {
                                    "Update…".to_owned()
                                }),
                            )
                            .on_disabled_hover_text("Finish running tasks before updating.")
                            .clicked()
                    {
                        self.setup.confirm_update = Some(p);
                        self.setup.update_result[i] = None;
                    }
                };
                // Keep Check again anchored as other actions appear and disappear.
                // The layout depends on window width, never the fetched version.
                let mut row = header.response.rect;
                row.min.x += 220.;
                row.max.x = ui.max_rect().right();
                if row.width() >= 410. {
                    let mut controls = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(row)
                            .layout(egui::Layout::right_to_left(egui::Align::Center)),
                    );
                    actions(&mut controls);
                } else {
                    ui.horizontal_wrapped(actions);
                }
                if self.setup.confirm_update == Some(p) {
                    self.confirm_cli_update(ui, ctx, p);
                }
            });
            ui.add_space(4.);
        }
        ui.separator();
        ui.add_space(4.);
        self.updates(ui, ctx);
    }

    fn schedules(&mut self, ui: &mut Ui, ctx: &Context) {
        if self.trees.busy {
            dots::line(ui, Sign::Work, "Preparing worktrees…");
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
                    let name = file_name(path);
                    let location = match path.parent() {
                        Some(parent) if !parent.as_os_str().is_empty() => format!("{mode} · {name}  ·  {}", parent.display()),
                        _ => format!("{mode} · {name}"),
                    };
                    ui.add(egui::Label::new(label(location)).truncate()).on_hover_text(full);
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
                    model::addressed(&s.draft.text).is_none()
                        && crate::coordination::invited(&s.draft.text, s.order.primary()).is_none(),
                    "Group chat mentions are for live conversations."
                );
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
        // Preserve storage indices for edits and removal, even during a toggle.
        let mut order: Vec<_> = (0..self.desk.schedules.len()).collect();
        order.sort_by_key(|&i| !self.desk.schedules[i].enabled);
        let mut group = None;
        for i in order {
            let a = &mut self.desk.schedules[i];
            if group != Some(a.enabled) {
                section(ui, if a.enabled { "Enabled" } else { "Paused" });
                group = Some(a.enabled);
            }
            ui.push_id(i, |ui| {
                let border = if a.enabled {
                    colors().border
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
                            proposed.keep_last_run(a);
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
                            label("Active").color(colors().accent).family(bold())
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
        let heading = ui.label(title("Provider updates"));
        if std::mem::take(&mut self.setup.jump_to_updates) {
            heading.scroll_to_me(Some(egui::Align::Min));
        }
        ui.label(label(
            "Check Claude and Codex release notes and CLI versions on npm.",
        ));
        ui.add_space(4.);
        let busy = self.setup.feed_busy.iter().any(|b| *b)
            || self
                .setup
                .versions
                .iter()
                .any(|v| matches!(v, VersionCheck::Checking));
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if preferences::setting_switch(ui, &mut self.desk.news.watch, "Check daily while open")
                .changed()
            {
                if self.desk.news.watch && !busy {
                    self.feeds(ctx);
                }
                self.changed(ctx);
            }
            ui.separator();
            preferences::setting_switch(ui, &mut self.setup.pins_only, "Pinned only");
            preferences::setting_switch(ui, &mut self.setup.desktop_only, "Desktop mentions");
        });
        ui.add_space(4.);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !busy,
                    primary(if busy { "Checking…" } else { "Check now" })
                        .min_size(egui::vec2(102., 24.)),
                )
                .clicked()
            {
                self.feeds(ctx);
            }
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
        for s in &self.setup.updates_note {
            if !s.is_empty() {
                ui.colored_label(colors().warn, s);
            }
        }
        if !self.setup.pins_only && !self.setup.desktop_only {
            ui.add_space(4.);
            provider_status::changes(ui, self);
        }
        ui.add_space(4.);
        ui.label(title("Release notes"));
        ui.label(label("Pin releases to add private notes. Only features reported by installed CLIs appear in model menus."));
        let mut changed = false;
        let mut shown = false;
        for item in self
            .desk
            .news
            .items
            .iter_mut()
            .filter(|i| !self.setup.pins_only || i.pinned)
            .filter(|i| !self.setup.desktop_only || i.desktop())
        {
            shown = true;
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .add_sized(
                        [60., 24.],
                        Button::new(if item.pinned { "Unpin" } else { "Pin" }),
                    )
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
        if !shown && !busy {
            ui.label(label(if self.setup.pins_only || self.setup.desktop_only {
                "No releases match these filters."
            } else {
                "Use Check now to load releases."
            }));
        }
        if changed {
            self.changed(ctx);
        }
    }

    fn github(&mut self, ui: &mut Ui, ctx: &Context) {
        ui.label("Allow a one-time scan with your signed-in GitHub CLI account. Only names and visibility are requested, 50 repositories per page.");
        section(ui, "Repository scope");
        let mut scan = false;
        let mut more = false;
        let mut clone = None;
        let view = &mut self.github;
        ui.add_enabled_ui(!view.busy, |ui| {
            ui.horizontal_wrapped(|ui| {
                if chrome::segments(
                    ui,
                    &mut view.committed,
                    &[(true, "Recent commits"), (false, "All accessible")],
                ) {
                    view.page = Page::default();
                    view.notice.clear();
                }
                scan = ui.add(primary("Allow scan")).clicked();
            });
            ui.label(label(if view.committed {
                "Uses your GitHub contribution history."
            } else {
                "Includes your own, organization and collaborator repositories."
            }));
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
                        if ui.button("Clone & add…").clicked() {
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
            self.background(ctx, move || {
                Message::Cloned(workspace::clone_repo(repo, dir).map_err(|e| format!("{e:#}")))
            });
        }
    }
}
pub(super) fn copy(ui: &mut Ui, ctx: &Context, text: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.monospace(text);
        if ui.button("Copy").clicked() {
            ctx.copy_text(text.to_owned());
        }
    });
}

fn prompt_header(ui: &mut Ui, icon: Icon, name: &str) -> bool {
    let c = colors();
    let header = ui.horizontal(|ui| {
        ui.set_height(52.);
        ui.add_space(18.);
        let (r, _) = ui.allocate_exact_size(egui::vec2(20., 20.), egui::Sense::hover());
        icon.draw(ui.painter(), r.center(), 18., c.muted);
        ui.add_space(4.);
        ui.label(title(name));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(11.);
            Icon::Close.button(ui, 30., false, "Close dialog").clicked()
        })
        .inner
    });
    let r = header.response.rect;
    ui.painter()
        .hline(r.x_range(), r.bottom(), Stroke::new(1_f32, c.edge));
    header.inner
}
