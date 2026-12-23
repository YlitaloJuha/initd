use super::*;
use model::{Repeat, Session};

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

#[derive(Clone)]
pub(super) struct Selection {
    pub hour: u32,
    pub minute: u32,
    pub days: [bool; 7],
    pub folders: Vec<PathBuf>,
    pub worktrees: Vec<PathBuf>,
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            hour: 9,
            minute: 0,
            days: [true; 7],
            folders: vec![],
            worktrees: vec![],
        }
    }
}

impl Selection {
    pub(super) fn caption(&self) -> String {
        let days = match Repeat::from_days(self.days) {
            Repeat::WeekdaysOnly(false) => "Daily".into(),
            Repeat::WeekdaysOnly(true) => "Weekdays".into(),
            Repeat::Days(_) => DAYS
                .into_iter()
                .zip(self.days)
                .filter_map(|(name, on)| on.then_some(name))
                .collect::<Vec<_>>()
                .join(", "),
        };
        format!("{:02}:{:02} · {days}", self.hour, self.minute)
    }

    // Only commit the temporary edits on Done. Outside clicks and Escape discard them.
    pub(super) fn button(&mut self, ui: &mut Ui, current: &[PathBuf], locked: bool) -> bool {
        let button = ui
            .button(self.caption())
            .on_hover_text("Edit local time, days and folders");
        let id = button.id.with("automation selection");
        let mut applied = false;
        egui::Popup::from_toggle_button_response(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .frame(chrome::compact_frame(ui.ctx()).inner_margin(12))
            .show(|ui| {
                ui.set_width(344.);
                let mut draft = if button.clicked() {
                    self.clone()
                } else {
                    ui.data(|d| d.get_temp::<Self>(id))
                        .unwrap_or_else(|| self.clone())
                };
                // Keep both actions in view with long paths, validation and the
                // isolation notice at the smallest supported window and UI zoom.
                let mut valid = false;
                ScrollArea::vertical()
                    .id_salt("automation selection body")
                    .max_height((ui.ctx().content_rect().height() - 112.).max(96.))
                    .show(ui, |ui| {
                        draft.time_and_days(ui);
                        draft.folder_picker(ui, current, locked);
                        if self.worktrees.iter().any(|p| draft.folders.contains(p) && !draft.worktrees.contains(p)) {
                            ui.colored_label(
                                colors().warn,
                                "Turning off isolation sends future edits to the original folder. Existing checkouts are kept.",
                            );
                        }
                        valid = draft.days.contains(&true) && !draft.folders.is_empty();
                        if !valid {
                            ui.colored_label(colors().warn, "Choose at least one day and folder.");
                        }
                    });
                ui.separator();
                let error_id = id.with("error");
                let mut error = ui
                    .data(|d| d.get_temp::<String>(error_id))
                    .unwrap_or_default();
                if button.clicked() {
                    error.clear();
                }
                ui.horizontal(|ui| {
                    if ui.add_enabled(valid, primary("Done")).clicked() {
                        // Editing the time alone never changes or resolves the target paths.
                        if draft.folders == self.folders {
                            error.clear();
                        } else {
                            match model::folders(&draft.folders) {
                                Ok(paths) => {
                                    draft.folders = paths;
                                    error.clear();
                                }
                                Err(e) => error = e.to_string(),
                            }
                        }
                        if error.is_empty() {
                            draft.worktrees.retain(|p| draft.folders.contains(p));
                            *self = draft.clone();
                            applied = true;
                            ui.close();
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        ui.close();
                    }
                });
                if !error.is_empty() {
                    ui.add(egui::Label::new(RichText::new(&error).color(colors().warn)).truncate())
                        .on_hover_text(&error);
                }
                ui.data_mut(|d| {
                    d.insert_temp(id, draft);
                    d.insert_temp(error_id, error);
                });
            });
        applied
    }

    fn time_and_days(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(title("Local time"));
            ui.add_space(10.);
            for (n, max, name) in [
                (&mut self.hour, 23, "Hour"),
                (&mut self.minute, 59, "Minute"),
            ] {
                if max == 59 {
                    ui.label(":");
                }
                art::named(
                    ui.add_sized(
                        [48., 30.],
                        egui::DragValue::new(n)
                            .range(0..=max)
                            .custom_formatter(|n, _| format!("{n:02.0}")),
                    ),
                    name,
                )
                .on_hover_text(name);
            }
            ui.label(label("24 h"));
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(title("Repeat"));
            chrome::segments(
                ui,
                &mut self.days,
                &[([true; 7], "Daily"), (Repeat::WEEKDAYS, "Weekdays")],
            );
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            for (name, on) in DAYS.into_iter().zip(&mut self.days) {
                if ui
                    .add_sized([45., 28.], theme::choice_button(*on, name))
                    .clicked()
                {
                    *on = !*on;
                }
            }
        });
        ui.separator();
    }

    fn folder_picker(&mut self, ui: &mut Ui, current: &[PathBuf], locked: bool) {
        ui.horizontal(|ui| {
            ui.label(title("Folders"));
            if !locked
                && ui.button("+ Add folders…").clicked()
                && let Some(paths) = rfd::FileDialog::new().pick_folders()
            {
                for path in paths {
                    let path = model::normalise(&path).unwrap_or(path);
                    if !self.folders.contains(&path) {
                        self.folders.push(path);
                    }
                }
            }
        });
        let mut choices = current.to_vec();
        for path in &self.worktrees {
            if !choices.contains(path) {
                choices.push(path.clone());
            }
        }
        for path in &self.folders {
            if !choices.contains(path) {
                choices.push(path.clone());
            }
        }
        let mut selected = vec![];
        ScrollArea::vertical()
            .max_height(142.)
            .id_salt("folder choices")
            .show(ui, |ui| {
                for path in choices {
                    let mut on = self.folders.contains(&path);
                    ui.push_id(&path, |ui| {
                        ui.add_enabled_ui(!locked, |ui| {
                            preferences::setting_switch(ui, &mut on, &path.display().to_string());
                            let mut isolated = self.worktrees.contains(&path);
                            if on && (isolated || path.join(".git").exists()) {
                                ui.indent("isolation", |ui| {
                                    if preferences::setting_switch(
                                        ui,
                                        &mut isolated,
                                        "Use worktree",
                                    )
                                    .changed()
                                    {
                                        self.worktrees.retain(|p| p != &path);
                                        if isolated {
                                            self.worktrees.push(path.clone());
                                        }
                                    }
                                });
                            }
                        })
                    });
                    if on {
                        selected.push(path);
                    }
                }
            });
        self.folders = selected;

        if !self.worktrees.is_empty() {
            ui.label(label("Each run reuses the same checkout. New worktrees start at the last commit. Shared folders still edit the originals."));
        }
        if locked {
            ui.label(label(
                "This prompt includes project rules. Create a new automation to change folders.",
            ));
        } else if self.worktrees.is_empty() && self.folders != current && !self.folders.is_empty() {
            ui.label(label("Different folders start a separate session. Shared folders still edit the same files."));
        }
    }

    pub(super) fn target(
        &self,
        source: &Session,
        previous: &[(PathBuf, PathBuf)],
    ) -> Option<Session> {
        let mut folders = self.folders.clone();
        let mut creating = false;
        for path in &mut folders {
            if self.worktrees.contains(path) {
                if let Some((_, checkout)) = previous.iter().find(|(root, _)| root == path) {
                    *path = checkout.clone();
                } else {
                    creating = true;
                }
            }
        }
        if !creating && folders == source.folders {
            return None;
        }
        let mut target = Session::new(folders, source.order.route);
        target.order = source.order.clone();
        for p in &mut target.order.profiles {
            p.project_rules.clear();
        }
        target.title = format!("Automation · {}", file_name(self.folders.first()?));
        target.custom_title = true;
        Some(target)
    }
}

pub(super) struct Change {
    pub index: Option<usize>,
    pub schedule: Schedule,
    pub target: Session,
    pub isolated: Vec<PathBuf>,
}

impl App {
    pub(super) fn prepare_automation(&mut self, ctx: &Context, mut change: Change) {
        self.schedule.error.clear();
        change
            .schedule
            .worktrees
            .retain(|(source, _)| change.isolated.contains(source));
        change.schedule.session = change.target.id.clone();
        if change.isolated.is_empty() && change.index.is_none() {
            self.install_automation(ctx, change);
            return;
        }
        self.schedule.updating = change.index;
        self.tree_job(ctx, move |profile| {
            let topic = format!(
                "automation-{:02}{:02}",
                change.schedule.hour, change.schedule.minute
            );
            let mut folders = model::folders(&change.target.folders)?;
            ensure!(
                folders == change.target.folders,
                "Folder paths changed. Choose the folders again."
            );
            for root in &change.isolated {
                if change
                    .schedule
                    .worktrees
                    .iter()
                    .any(|(source, _)| source == root)
                {
                    continue;
                }
                let folder = folders
                    .iter_mut()
                    .find(|p| *p == root)
                    .context("Missing worktree source")?;
                let tree = workspace::trees::Tree::create(&profile, root, &topic)?;
                *folder = tree.path.clone();
                change.schedule.worktrees.push((root.clone(), tree.path));
            }
            change.target.folders = model::folders(&folders)?;
            Ok(trees::Outcome::Scheduled(Box::new(change)))
        });
    }

    pub(super) fn install_automation(&mut self, ctx: &Context, mut change: Change) {
        if !self
            .trees
            .automation_ready(&change.schedule, &change.target)
        {
            self.schedule.error =
                "Worktree unavailable. Check Git worktrees before retrying.".into();
            return;
        }
        if let Some(index) = change.index {
            let Some(saved) = self.desk.schedules.get_mut(index) else {
                return;
            };
            change.schedule.last_day = saved.last_day;
            change.schedule.status.clone_from(&saved.status);
            *saved = change.schedule;
        } else {
            self.desk.schedules.push(change.schedule);
        }
        self.desk.sessions.push(change.target);
        self.schedule.source = None;
        self.schedule.saved = true;
        if !self.save_now() {
            self.schedule.error = "Automation changed in memory. Saving failed.".into();
        }
        ctx.request_repaint();
    }
}
