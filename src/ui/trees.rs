use super::*;
use crate::store::SessionTemplate;
use workspace::trees::{self as git, Review, Tree};

#[derive(Default)]
pub(super) struct Manager {
    owned: Vec<Tree>,
    selected: HashSet<PathBuf>,
    label: String,
    review: Option<(PathBuf, Review)>,
    message: String,
    pub busy: bool,
}
pub(super) enum Outcome {
    Created(SessionTemplate),
    Scheduled(Box<automation::Change>),
    Reviewed(PathBuf, Review),
    Done(&'static str),
}
impl Manager {
    pub(super) fn branch_for(&self, path: &Path) -> Option<&str> {
        self.owned
            .iter()
            .find(|t| t.path == path)
            .map(|t| t.branch.as_str())
    }
    pub(super) fn automation_ready(&self, a: &Schedule, s: &model::Session) -> bool {
        a.worktrees.iter().all(|(source, path)| {
            s.folders.contains(path)
                && self.owned.iter().any(|tree| {
                    tree.path == *path && tree.source == *source && tree.automation_ready().is_ok()
                })
        })
    }

    pub fn load(profile: &Path) -> Self {
        let mut state = Self::default();
        match git::list(profile) {
            Ok(list) => state.owned = list,
            Err(e) => state.message = format!("Check the profile’s linked directory · {e:#}"),
        }
        state
    }
}
fn overlap(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}
impl App {
    pub(super) fn open_trees(&mut self) {
        if !self.trees.busy {
            self.trees = Manager::load(&self.store.dir);
        }
        self.dialog = Dialog::Worktrees;
    }
    pub(super) fn concurrent_folders(&self) -> bool {
        let folders = &self.desk.session().folders;
        self.desk
            .open_tabs
            .iter()
            .copied()
            .chain(self.jobs.keys().copied())
            .chain(self.background_jobs.keys().map(|(i, _)| *i))
            .any(|i| {
                i != self.desk.active
                    && self.desk.sessions[i]
                        .folders
                        .iter()
                        .any(|other| folders.iter().any(|p| overlap(p, other)))
            })
    }
    pub(super) fn tree_badge(&mut self, ui: &mut Ui) {
        let folders = &self.desk.session().folders;
        let isolated = folders
            .iter()
            .filter(|p| self.trees.owned.iter().any(|t| &t.path == *p))
            .count();
        let same = self.concurrent_folders();
        let mode = if isolated == 0 {
            "Shared"
        } else if isolated == folders.len() {
            "Isolated"
        } else {
            "Mixed"
        };
        let label = if same {
            format!("⚠ {mode} · concurrent edits")
        } else {
            format!("{mode} · Worktrees…")
        };
        let hint = "Chats using the same folder can overwrite each other’s edits. Choose isolation for a new session.";
        if ui.small_button(label).on_hover_text(hint).clicked() {
            self.open_trees();
        }
    }
    pub(super) fn create_worktrees(
        &mut self,
        ctx: &Context,
        mut settings: SessionTemplate,
        topic: String,
    ) {
        self.tree_job(ctx, move |profile| {
            for path in &mut settings.folders {
                if settings.worktrees.contains(path) {
                    *path = Tree::create(&profile, path, &topic)?.path;
                }
            }
            settings.folders = model::folders(&settings.folders)?;
            Ok(Outcome::Created(settings))
        });
    }

    pub(super) fn tree_job(
        &mut self,
        ctx: &Context,
        job: impl FnOnce(PathBuf) -> Result<Outcome> + Send + 'static,
    ) {
        self.trees.busy = true;
        self.trees.message.clear();
        self.trees.review = None;
        let (profile, tx, ctx) = (self.store.dir.clone(), self.tx.clone(), ctx.clone());
        thread::spawn(move || {
            let result = job(profile).map_err(|e| format!("{e:#}"));
            let _ = tx.send(Message::Trees(result));
            ctx.request_repaint();
        });
    }
    pub(super) fn tree_result(&mut self, ctx: &Context, result: Reply<Outcome>) {
        let mut manager = Manager::load(&self.store.dir);
        manager.label = std::mem::take(&mut self.trees.label);
        manager.selected = std::mem::take(&mut self.trees.selected);
        self.trees = manager;
        self.schedule.updating = None;
        match result {
            Ok(Outcome::Scheduled(change)) => self.install_automation(ctx, *change),
            Err(error) if self.dialog == Dialog::Schedule => {
                self.schedule.error =
                    format!("{error} Check Git worktrees for any completed checkouts.");
            }
            Ok(Outcome::Created(settings)) => {
                self.start_configured_session(ctx, settings);
                self.save_now();
            }
            Ok(Outcome::Reviewed(path, r)) => self.trees.review = Some((path, r)),
            Ok(Outcome::Done(msg)) => {
                self.trees.message = msg.into();
                self.refresh(ctx, self.desk.active);
                self.refresh_documents(ctx, self.desk.active);
            }
            Err(error) if self.dialog == Dialog::SessionTemplates => {
                self.session_editor.error =
                    format!("{error} Check Git worktrees for any completed checkouts.");
            }
            Err(error) => self.trees.message = error,
        }
    }
    fn can_finish_tree(&self, t: &Tree, remove: bool) -> Result<()> {
        for (i, s) in self.desk.sessions.iter().enumerate() {
            let linked = s.folders.iter().any(|p| overlap(p, &t.path));
            if !linked && !s.folders.iter().any(|p| overlap(p, &t.source)) {
                continue;
            }
            ensure!(
                !remove || !linked || !self.desk.open_tabs.contains(&i),
                "Close tabs using the isolated folder first. Saved chats will keep the old path."
            );
            ensure!(
                self.session_jobs(i).next().is_none()
                    && s.queue.is_empty()
                    && !s.interrupted
                    && !self.workflows.get(&i).is_some_and(workflows::Board::active)
                    && !self.desk.schedules.iter().any(|a| a.session == s.id),
                "Finish interrupted work, agents, queues and automations first"
            );
            if let Some(ex) = self.explorer.get(&i) {
                ensure!(
                    ex.saving.is_empty() && !ex.docs.iter().any(|d| d.dirty()),
                    "Save editor changes first"
                );
                #[cfg(any(windows, target_os = "macos"))]
                ensure!(
                    !ex.parked.as_ref().is_some_and(dock::Dock::has_shell),
                    "Close project terminals first"
                );
            }
            #[cfg(any(windows, target_os = "macos"))]
            ensure!(
                i != self.desk.active || !self.dock.has_shell(),
                "Close project terminals first"
            );
        }
        ensure!(
            !self.workflows.values().any(workflows::Board::busy),
            "Wait for workflows to finish"
        );
        ensure!(
            !remove
                || !self
                    .desk
                    .session_templates
                    .iter()
                    .any(|s| s.folders.iter().any(|p| overlap(p, &t.path))),
            "Remove this worktree from saved templates first"
        );
        ensure!(
            !remove
                || !self
                    .trees
                    .owned
                    .iter()
                    .any(|other| overlap(&other.source, &t.path)),
            "Another worktree depends on this checkout"
        );
        Ok(())
    }
    pub(super) fn tree_dialog(&mut self, ui: &mut Ui, ctx: &Context) {
        if self.trees.busy {
            ui.spinner();
            ui.label("Waiting for Git…");
            return;
        }
        if !self.trees.message.is_empty() {
            ui.label(&self.trees.message);
        }
        let paths = self.desk.session().folders.clone();
        if !paths.is_empty() {
            ui.strong("New chat from these folders");
            ui.label("Shared folders allow concurrent edits. Isolate a Git root to start from its last commit. Unsaved and uncommitted changes stay here.");
            for p in &paths {
                let repo = self
                    .explorer
                    .get(&self.desk.active)
                    .and_then(|ex| ex.workspace.repos.iter().find(|r| r.root == *p));
                let branch = repo.map_or("", |r| r.branch.as_str());
                let mode = if self.trees.owned.iter().any(|t| t.path == *p) {
                    "Isolated"
                } else {
                    "Shared"
                };
                ui.label(format!("{}  ·  {mode}  {branch}", p.display()));
                ui.push_id(p, |ui| {
                    ui.horizontal(|ui| {
                        let selected = self.trees.selected.contains(p);
                        if ui.selectable_label(!selected, "Share folder").clicked() {
                            self.trees.selected.remove(p);
                        }
                        if ui
                            .add_enabled(
                                p.join(".git").exists(),
                                Button::selectable(selected, "Isolate in Git"),
                            )
                            .clicked()
                        {
                            self.trees.selected.insert(p.clone());
                        }
                    });
                });
            }
            if !self.trees.selected.is_empty() {
                ui.add(
                    TextEdit::singleline(&mut self.trees.label)
                        .hint_text("Branch topic (optional)"),
                );
            }
            if ui.button("Start new chat").clicked() {
                self.create_worktrees(
                    ctx,
                    SessionTemplate {
                        folders: paths,
                        worktrees: self.trees.selected.iter().cloned().collect(),
                        ..Default::default()
                    },
                    self.trees.label.clone(),
                );
                return;
            }
        }
        ui.separator();
        ui.strong("Worktrees in this profile");
        if self.trees.owned.is_empty() {
            ui.label("No linked checkouts yet.");
        }
        for t in self.trees.owned.clone() {
            ui.separator();
            ui.strong(format!("{} → {}", t.branch, t.target));
            ui.label(format!(
                "{}\nSource · {}",
                t.path.display(),
                t.source.display()
            ));
            let mut action = None;
            ui.horizontal(|ui| {
                if ui.button("Review commits").clicked() {
                    action = Some(false);
                }
                if ui.button("Open in new chat").clicked() {
                    action = Some(true);
                }
            });
            if let Some(open) = action {
                self.tree_job(ctx, move |_| {
                    if open {
                        t.verify()?;
                        Ok(Outcome::Created(SessionTemplate {
                            folders: vec![t.path],
                            ..Default::default()
                        }))
                    } else {
                        let r = t.review()?;
                        Ok(Outcome::Reviewed(t.path, r))
                    }
                });
                return;
            }
            if let Some((_, r)) = self.trees.review.clone().filter(|(p, _)| p == &t.path) {
                egui::ScrollArea::both()
                    .id_salt("review patch")
                    .max_height(240.)
                    .show(ui, |ui| {
                        ui.monospace(&r.summary);
                    });
                if let Some(reason) = r.blocked {
                    ui.label(reason);
                    continue;
                }
                if !r.forward && !r.merged {
                    ui.label("Histories diverged. Merge the source branch in the isolated checkout, resolve and commit there, then review again. Use git merge --abort to cancel.");
                    continue;
                }
                let remove = r.merged;
                let label = if remove {
                    "Remove clean checkout · keep branch"
                } else {
                    "Fast-forward source to reviewed commit"
                };
                ui.label(if remove {
                    "Already integrated. Removal leaves saved chats pointing to a missing folder."
                } else {
                    "Stop external writers before updating the source checkout."
                });
                match self.can_finish_tree(&t, remove) {
                    Err(e) => {
                        ui.label(e.to_string());
                    }
                    Ok(()) => {
                        if ui.button(label).clicked() {
                            // Persist closed tabs before removing the directory they used.
                            if remove && !self.save_now() {
                                self.trees.message.clone_from(&self.notice);
                                return;
                            }
                            self.tree_job(ctx, move |profile| {
                                t.finish(&profile, &r, remove)?;
                                Ok(Outcome::Done(if remove {
                                    "Checkout removed. Branch retained."
                                } else {
                                    "Source updated. Review again before cleanup."
                                }))
                            });
                            return;
                        }
                    }
                }
            }
        }
    }
}
