//! Finish background work and edits before publishing the last session snapshot.
use super::*;

pub(super) fn keep_edits(raw_input: &mut egui::RawInput) {
    // Text already entered belongs to the current editor. A click
    // or shortcut must not start work or act on a new close dialog.
    raw_input.events.retain(|e| {
        matches!(
            e,
            egui::Event::Text(_)
                | egui::Event::Paste(_)
                | egui::Event::Cut
                | egui::Event::Ime(_)
                | egui::Event::Key {
                    // Z and Y undo and redo. As letters they come as text.
                    key: Key::Backspace | Key::Delete | Key::Z | Key::Y,
                    pressed: true,
                    ..
                }
        )
    });
}

impl App {
    pub(super) fn ready_to_exit(&self) -> bool {
        !self.learning.running()
            && self.jobs.is_empty()
            && self.background_jobs.is_empty()
            && self.explorer.values().all(|ex| ex.saving.is_empty())
            && !self.paint.busy()
            && !self.setup.updating.contains(&true)
            && !self.plugins.changing()
            && !self
                .setup
                .connections
                .iter()
                .any(onboarding::Connection::running)
            && !self.github.busy
            && !self.drafts.values().any(history::Draft::running)
            && !self.pushes.values().any(history::Push::running)
            && !self.pushes.values().any(history::Push::asking_host)
            && self.keeping.is_none()
            && self.undoing.is_none()
    }
    pub(super) fn dirty(&self) -> bool {
        self.explorer.values().any(Explorer::has_unsaved)
    }

    pub(super) fn keep_busy_dialog_open(&mut self, ctx: &Context) -> bool {
        if self.session_editor.finding_busy() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.dialog = Dialog::SessionTemplates;
            return true;
        }
        if self.trees.busy {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.dialog != Dialog::Schedule {
                self.dialog = Dialog::Worktrees;
            }
            return true;
        }
        false
    }

    fn unsaved_edits(&self) -> bool {
        #[cfg(any(windows, target_os = "macos"))]
        if self.unsaved_notes().next().is_some() {
            return true;
        }
        self.dirty() || self.paint.editor.is_some()
    }

    /// The native close cannot discard unsaved files. Only the explicit
    /// button in the close dialog can do that.
    pub(super) fn request_close(&mut self, ctx: &Context) -> bool {
        if self.ready_to_exit() && !self.unsaved_edits() && self.publish_close() {
            return true;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        self.dialog = Dialog::Closing;
        false
    }

    /// One final save covers a due autosave too. Freeze through Drop so
    /// another publication cannot rotate the recovery copy away.
    fn publish_close(&mut self) -> bool {
        if !self.save_to_close() {
            return false;
        }
        self.ready_to_close = true;
        self.notices.quit();
        true
    }

    pub(super) fn closing_dialog(&mut self, ui: &mut Ui, ctx: &Context) {
        self.show_running_sessions(ui, ctx);
        if self.review_unsaved(ui, ctx) {
            return;
        }
        #[cfg(any(windows, target_os = "macos"))]
        if self.review_notes(ui, ctx) {
            return;
        }
        self.show_blocking_work(ui);
        ui.separator();
        let exit = if self.unsaved_edits() {
            danger("Discard unsaved edits and close")
        } else {
            primary("Close initd")
        };
        if ui.add_enabled(self.ready_to_exit(), exit).clicked() && self.publish_close() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn show_running_sessions(&mut self, ui: &mut Ui, ctx: &Context) {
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
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add_enabled(!job.stopping(), Button::new("Stop"))
                            .clicked()
                        {
                            job.stop();
                        }
                    });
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
    }

    fn review_unsaved(&mut self, ui: &mut Ui, ctx: &Context) -> bool {
        if self.dirty() {
            section(ui, "Unsaved file edits");
            let mut review = None;
            for (i, session) in self.desk.sessions.iter().enumerate() {
                let Some(ex) = self.explorer.get(&i) else {
                    continue;
                };
                for (n, doc) in ex.docs.iter().enumerate().filter(|(_, d)| ex.unsaved(d)) {
                    ui.horizontal(|ui| {
                        let name = format!("{} · {}", file_name(&doc.path), session.name());
                        ui.allocate_ui(
                            egui::vec2((ui.available_width() - 80.).max(40.), 24.),
                            |ui| {
                                ui.add(egui::Label::new(name).truncate())
                                    .on_hover_text(doc.path.display().to_string());
                            },
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Review").clicked() {
                                review = Some((i, n));
                            }
                        });
                    });
                }
            }
            if let Some((i, n)) = review {
                self.dialog = Dialog::None;
                self.dialog_return_focus = None;
                if self.desk.active != i {
                    self.activate(ctx, i);
                }
                // Select the unsaved buffer directly, including files moved on disk.
                let ex = self.explorer.get_mut(&i).unwrap();
                ex.select_tab(ctx, i, n);
                self.show_editor();
                self.focus_prompt = false;
                ctx.request_repaint();
                return true;
            }
        }

        false
    }

    /// Notes are temporary, including the ones in hidden sessions. Keep
    /// their text in the dock and give the user a way back to each one.
    #[cfg(any(windows, target_os = "macos"))]
    fn unsaved_notes(&self) -> impl Iterator<Item = (usize, u64, &str)> {
        (0..self.desk.sessions.len())
            .filter_map(|i| {
                let panel = if i == self.desk.active {
                    &self.dock
                } else {
                    self.explorer.get(&i)?.parked.as_ref()?
                };
                Some((i, panel))
            })
            .flat_map(|(i, panel)| panel.notes().map(move |(id, text)| (i, id, text)))
            .filter(|(_, _, text)| !text.is_empty())
    }

    #[cfg(any(windows, target_os = "macos"))]
    fn review_notes(&mut self, ui: &mut Ui, ctx: &Context) -> bool {
        let mut review = None;
        for (n, (session, id, text)) in self.unsaved_notes().enumerate() {
            if n == 0 {
                section(ui, "Closing initd will discard these temporary notes");
            }
            ui.horizontal(|ui| {
                if ui.button("Review note").clicked() {
                    review = Some((session, id));
                }
                let title = text.lines().next().unwrap_or_default();
                let name = self.desk.sessions[session].name();
                let caption = format!("{name} · {}", model::short(title, 60));
                ui.add(egui::Label::new(caption).truncate());
            });
        }
        let Some((i, id)) = review else { return false };
        self.dialog = Dialog::None;
        if self.desk.active != i {
            self.activate(ctx, i);
        }
        self.focus_prompt = false;
        self.dialog_return_focus = self.dock.show_note(id);
        ctx.request_repaint();
        true
    }

    fn show_blocking_work(&mut self, ui: &mut Ui) {
        if self.undoing.is_some() {
            ui.label("Waiting for files to be put back.");
        }
        if self.keeping.is_some() {
            ui.label("Waiting for the files of a chat to move.");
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
            if connection.running() && ui.button(format!("Cancel {} setup", p.name())).clicked() {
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
    }
}
