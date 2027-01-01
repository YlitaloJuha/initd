use super::*;
use crate::store::SessionTemplate;
use workspace::trees::{self as git, Review, Tree};

#[derive(Default)]
pub(super) struct Manager {
    pub(super) owned: Vec<Tree>,
    selected: HashSet<PathBuf>,
    switching: bool,
    label: String,
    review: Option<(PathBuf, Review)>,
    message: String,
    record_warnings: Vec<String>,
    pub busy: bool,
}
pub(super) enum Outcome {
    /// The chat to start and the worktrees that were made for it.
    Created(SessionTemplate, Vec<PathBuf>),
    Switched(String, Vec<PathBuf>, Vec<PathBuf>),
    Scheduled(Box<automation::Change>),
    Reviewed(PathBuf, Review),
    Done(&'static str),
}
impl Manager {
    pub(super) fn heading(&self) -> (&'static str, Icon) {
        if self.switching {
            ("Switch this chat to a worktree", Icon::Branch)
        } else if self.review.is_some() {
            ("Review worktree", Icon::Branch)
        } else {
            ("New chat with these folders", Icon::Chat)
        }
    }

    pub(super) fn branch_for(&self, path: &Path) -> Option<&str> {
        self.owned
            .iter()
            .find(|t| t.path == path)
            .map(|t| t.branch.as_str())
    }
    /// The folder a worktree was made from.
    pub(super) fn source(&self, path: &Path) -> Option<&Path> {
        let tree = self.owned.iter().find(|t| t.path == path)?;
        Some(&tree.source)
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
        match git::load_records(profile, &mut state.record_warnings) {
            Ok(list) => state.owned = list,
            Err(e) => state
                .record_warnings
                .push(format!("Check the profile’s linked directory · {e:#}")),
        }
        state
    }
}
fn tree_icon(ui: &mut Ui, icon: Icon, ink: Color32) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(18., 18.), egui::Sense::hover());
    icon.draw(ui.painter(), r.center(), 16., ink);
}
fn tree_value(ui: &mut Ui, icon: Icon, value: &str) {
    ui.horizontal(|ui| {
        tree_icon(ui, icon, colors().detail);
        ui.add(egui::Label::new(RichText::new(value).monospace().size(12.)).truncate())
            .on_hover_text(value);
    });
}

pub(super) fn overlap(a: &Path, b: &Path) -> bool {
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
        self.shared_roots(self.desk.active).next().is_some()
    }

    pub(super) fn shared_roots(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        self.desk.sessions[index]
            .folders
            .iter()
            .enumerate()
            .filter_map(move |(n, path)| {
                let root = self
                    .explorer
                    .get(&index)
                    .and_then(|ex| ex.workspace.repo_for(path))
                    .map_or(path.as_path(), |r| r.root.as_path());
                self.desk
                    .open_tabs
                    .iter()
                    .copied()
                    .chain(self.running_sessions())
                    .any(|i| {
                        i != index
                            && self.desk.sessions[i]
                                .folders
                                .iter()
                                .any(|other| overlap(root, other))
                    })
                    .then_some(n + 1)
            })
    }

    pub(super) fn switch_to_worktree(&mut self) {
        self.open_trees();
        self.trees.switching = true;
        self.trees.selected = self
            .desk
            .session()
            .folders
            .iter()
            .filter(|p| p.join(".git").exists() && self.trees.branch_for(p).is_none())
            .cloned()
            .collect();
    }

    pub(super) fn can_switch_checkout(&self) -> Result<()> {
        self.can_move(self.desk.active)
    }

    /// Whether nothing in this chat depends on its folders right now.
    pub(super) fn can_move(&self, i: usize) -> Result<()> {
        ensure!(
            !self.moving(i),
            "Wait until the files of this chat have moved."
        );
        let s = &self.desk.sessions[i];
        ensure!(
            self.session_jobs(i).next().is_none()
                && !s.interrupted
                && !s.background.contains(&true)
                && s.queue.is_empty(),
            "Finish active work and resolve queued messages before switching."
        );
        if let Some(work) = self.git_work(&s.folders) {
            bail!("Wait until the {work} in this folder ends.");
        }
        ensure!(
            s.comments
                .iter()
                .all(|c| c.blank() || c.subject.past().is_some()),
            "Send or delete the comments on changes before switching."
        );
        ensure!(
            !self.desk.schedules.iter().any(|a| a.session == s.id),
            "This session is used by an automation. Use a new session instead."
        );
        if let Some(ex) = self.explorer.get(&i) {
            ensure!(
                ex.saving.is_empty() && !ex.has_unsaved(),
                "Save or close unsaved files before switching."
            );
        }
        #[cfg(any(windows, target_os = "macos"))]
        ensure!(
            !if i == self.desk.active {
                self.dock.has_shell()
            } else {
                let parked = self.explorer.get(&i).and_then(|ex| ex.parked.as_ref());
                parked.is_some_and(dock::Dock::has_shell)
            },
            "Close this session’s terminals before switching."
        );
        Ok(())
    }

    fn install_checkout(
        &mut self,
        ctx: &Context,
        id: String,
        old: Vec<PathBuf>,
        new: Vec<PathBuf>,
    ) -> Result<()> {
        ensure!(
            self.desk.session().id == id && self.desk.session().folders == old,
            "The session changed while creating the checkout."
        );
        self.can_switch_checkout()?;
        self.relocate(ctx, self.desk.active, &old, new);
        self.dialog = Dialog::None;
        self.hide_chat = false;
        self.desk.session_mut().note("Switched to a Git worktree. The next message starts a fresh provider conversation in the new checkout.",false);
        self.save_now();
        Ok(())
    }

    /// Gives a chat other folders in the place of its old ones. Returns whether that took back a
    /// mode without limits, which was given for the old ones.
    pub(super) fn relocate(
        &mut self,
        ctx: &Context,
        i: usize,
        old: &[PathBuf],
        new: Vec<PathBuf>,
    ) -> bool {
        let s = &mut self.desk.sessions[i];
        let changed = |path: &Path| {
            old.iter()
                .zip(&new)
                .any(|(a, b)| a != b && path.starts_with(a))
        };
        if let Some(ex) = self.explorer.get_mut(&i) {
            ex.forget_folders(changed);
            ex.jump = None;
            ex.code = Default::default();
        }
        s.draft.remap_references(&new, |path| {
            old.iter().zip(&new).find_map(|(from, to)| {
                let relative = path.strip_prefix(from).ok()?;
                (from != to).then(|| to.join(relative))
            })
        });
        // The chat may have had this folder already.
        let mut seen = HashSet::new();
        s.folders = (new.into_iter())
            .filter(|dir| seen.insert(dir.clone()))
            .collect();
        for thread in s.threads.iter_mut().chain(&mut s.freehand_threads) {
            s.past_threads.extend(std::mem::take(thread).id);
        }
        s.suggestion = None;
        let mut reset = false;
        for p in BOTH {
            let profile = &mut s.order.profiles[p as usize];
            profile.project_rules.clear();
            if profile.unrestricted() {
                profile.mode = p.modes()[0].0.into();
                reset = true;
            }
        }
        if i == self.desk.active {
            #[cfg(any(windows, target_os = "macos"))]
            self.close_inline_html(ctx);
        }
        self.refresh(ctx, i);
        ctx.request_repaint();
        reset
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
        let c = colors();
        let (r, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), if same { 46. } else { 32. }),
            egui::Sense::click(),
        );
        let ink = if same {
            c.warn
        } else if isolated > 0 {
            c.good
        } else {
            c.muted
        };
        choice_background(ui, r, &response, false, c.bubble);
        let y = if same { r.top() + 14. } else { r.center().y };
        let p = ui.painter_at(r);
        Icon::Chat.draw(
            &p,
            egui::pos2(r.left() + 16., y),
            16.,
            if response.hovered() || response.has_focus() {
                c.fg
            } else {
                c.muted
            },
        );
        p.text(
            egui::pos2(r.left() + 31., y),
            egui::Align2::LEFT_CENTER,
            "New chat…",
            egui::FontId::proportional(13.),
            c.fg,
        );
        p.text(
            egui::pos2(r.right() - 26., y),
            egui::Align2::RIGHT_CENTER,
            mode,
            egui::FontId::proportional(12.),
            ink,
        );
        Icon::Right.draw(&p, egui::pos2(r.right() - 13., y), 13., c.muted);
        if same {
            p.text(
                egui::pos2(r.left() + 31., y + 17.),
                egui::Align2::LEFT_CENTER,
                "Concurrent edits",
                egui::FontId::proportional(12.),
                c.warn,
            );
        }
        let status = if same { " · Concurrent edits" } else { "" };
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                response.enabled(),
                format!("New chat with these folders · Current chat · {mode}{status}"),
            )
        });
        if response.on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Start a new chat with these folders or review Git worktrees. The status shows how this chat uses its folders.")
            .clicked() {
            self.open_trees();
        }
    }
    pub(super) fn create_worktrees(
        &mut self,
        ctx: &Context,
        mut settings: SessionTemplate,
        topic: String,
    ) {
        let switch = (self.dialog == Dialog::Worktrees && self.trees.switching)
            .then(|| (self.desk.session().id.clone(), settings.folders.clone()));
        self.tree_job(ctx, move |profile| {
            let mut made = vec![];
            for path in &mut settings.folders {
                if settings.worktrees.contains(path) {
                    *path = Tree::create(&profile, path, &topic)?.path;
                    made.push(path.clone());
                }
            }
            settings.folders = model::folders(&settings.folders)?;
            if let Some((id, old)) = switch {
                return Ok(Outcome::Switched(id, old, settings.folders));
            }
            Ok(Outcome::Created(settings, made))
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
        manager.switching = self.trees.switching;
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
            Ok(Outcome::Switched(id, old, new)) => {
                let made: Vec<_> = new.iter().filter(|p| !old.contains(p)).cloned().collect();
                if let Err(e) = self.install_checkout(ctx, id, old, new) {
                    self.trees.message = format!("{e} Created worktrees remain in this profile.");
                    return;
                }
                // Not before the switch, which has to find every terminal closed.
                #[cfg(any(windows, target_os = "macos"))]
                self.set_up(ctx, made);
            }
            Ok(Outcome::Created(settings, made)) => {
                self.start_configured_session(ctx, settings);
                self.save_now();
                #[cfg(any(windows, target_os = "macos"))]
                self.set_up(ctx, made);
            }
            Ok(Outcome::Reviewed(path, r)) => self.trees.review = Some((path, r)),
            Ok(Outcome::Done(msg)) => {
                self.trees.message = msg.into();
                self.refresh(ctx, self.desk.active);
            }
            Err(error) if self.dialog == Dialog::SessionTemplates => {
                self.session_editor.error =
                    format!("{error} Check Git worktrees for any completed checkouts.");
            }
            Err(error) => self.trees.message = error,
        }
    }
    fn can_finish_tree(&self, t: &Tree, remove: bool) -> Result<()> {
        ensure!(
            !remove || self.trees.record_warnings.is_empty(),
            "Check damaged worktree records before removal. Another checkout could depend on this folder."
        );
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
                !remove
                    || !s
                        .comments
                        .iter()
                        .any(|c| !c.blank() && overlap(&c.subject.root, &t.path)),
                "Send or delete the comments on changes in the isolated folder first. They are in “{}”.",
                s.name()
            );
            ensure!(
                self.session_jobs(i).next().is_none()
                    && s.queue.is_empty()
                    && !s.interrupted
                    && !self.desk.schedules.iter().any(|a| a.session == s.id),
                "Finish interrupted work, agents, queues and automations first"
            );
            if let Some(ex) = self.explorer.get(&i) {
                ensure!(
                    ex.saving.is_empty() && !ex.has_unsaved(),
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
        if let Some(work) = self.git_work(&[t.path.clone(), t.source.clone()]) {
            bail!("Wait until the {work} in this folder ends.");
        }
        Ok(())
    }
    pub(super) fn tree_dialog(&mut self, ui: &mut Ui, ctx: &Context) {
        if self.trees.busy {
            dots::line(ui, Sign::Work, "Waiting for Git…");
            return;
        }
        for warning in &self.trees.record_warnings {
            ui.colored_label(colors().warn, warning);
        }
        if !self.trees.message.is_empty() {
            ui.label(&self.trees.message);
        }
        let paths = self.desk.session().folders.clone();
        let reviewing = self.trees.review.as_ref().map(|(path, _)| path.clone());
        if reviewing.is_some() && ui.button("Back to worktrees").clicked() {
            self.trees.review = None;
            return;
        }
        if reviewing.is_none() && !paths.is_empty() {
            let switch = self.trees.switching;
            if switch {
                ui.label("Keep chat history and draft. Selected repositories start at their last commit. Uncommitted changes stay in the original checkout. Their editor tabs close, indexing turns off and provider context and unrestricted access reset.");
                if let Err(e) = self.can_switch_checkout() {
                    ui.colored_label(colors().warn, e.to_string());
                    return;
                }
            } else {
                ui.label("Your current chat stays open. Choose how the new chat uses each folder.");
            }
            let mut folders = |ui: &mut Ui| {
                for p in &paths {
                    let repo = self
                        .explorer
                        .get(&self.desk.active)
                        .and_then(|ex| ex.workspace.repos.iter().find(|r| r.root == *p));
                    let branch = repo.map_or("", |r| r.branch.as_str());
                    let git_root = p.join(".git").exists();
                    let linked = self.trees.branch_for(p).is_some();
                    let mut isolated = self.trees.selected.contains(p);
                    ui.push_id(p, |ui| {
                        card().inner_margin(12).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let available = (ui.available_width() - 230.).max(95.);
                                ui.allocate_ui(egui::vec2(available, 28.), |ui| {
                                    ui.set_width(available);
                                    tree_icon(ui, Icon::Folder, colors().fg);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(file_name(p)).family(bold()),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(p.display().to_string());
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        // Segments are painted left-to-right even at the trailing edge.
                                        if git_root {
                                            chrome::segments(
                                                ui,
                                                &mut isolated,
                                                &[
                                                    (false, "Share folder"),
                                                    (true, "Isolate in Git"),
                                                ],
                                            );
                                        } else {
                                            ui.add_enabled(
                                                false,
                                                theme::choice_button(isolated, "Isolate in Git"),
                                            );
                                            if ui
                                                .add(theme::choice_button(
                                                    !isolated,
                                                    "Share folder",
                                                ))
                                                .clicked()
                                            {
                                                isolated = false;
                                            }
                                        }
                                    },
                                );
                            });
                            ui.add(egui::Label::new(label(p.display().to_string())).truncate())
                                .on_hover_text(p.display().to_string());
                            ui.separator();
                            let source = if branch.is_empty() {
                                "Current branch"
                            } else {
                                branch
                            };
                            if git_root {
                                let new = isolated
                                    .then(|| git::preview_destination(p, &self.trees.label));
                                let target = new.as_ref().map_or(source, |(_, branch)| branch);
                                ui.horizontal(|ui| {
                                    let col = (ui.available_width() - 36.) / 2.;
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(col, 40.),
                                        egui::Layout::top_down(egui::Align::Min),
                                        |ui| {
                                            ui.set_width(col);
                                            ui.label(label(if linked {
                                                "Current worktree"
                                            } else {
                                                "Source branch"
                                            }));
                                            tree_value(ui, Icon::Branch, source);
                                        },
                                    );
                                    tree_icon(ui, Icon::Right, colors().faint);
                                    ui.vertical(|ui| {
                                        ui.set_width(col);
                                        ui.label(label(if isolated {
                                            "New branch"
                                        } else {
                                            "Shared branch"
                                        }));
                                        tree_value(ui, Icon::Branch, target);
                                    });
                                });
                                let (note, path) = match &new {
                                    Some((folder, _)) => {
                                        (format!("New folder · {folder}"), p.with_file_name(folder))
                                    }
                                    None => (
                                        "Edits in either chat affect the same files.".to_owned(),
                                        p.clone(),
                                    ),
                                };
                                ui.add(egui::Label::new(label(note)).truncate())
                                    .on_hover_text(path.display().to_string());
                            } else {
                                ui.label(label(
                                    "This folder is shared because it isn’t a Git root.",
                                ));
                            }
                        });
                    });
                    if isolated {
                        self.trees.selected.insert(p.clone());
                    } else {
                        self.trees.selected.remove(p);
                    }
                }
            };
            if paths.len() > 1 {
                egui::ScrollArea::vertical()
                    .id_salt("worktree folder choices")
                    .max_height((ctx.content_rect().height() - 330.).clamp(168., 420.))
                    .show(ui, &mut folders);
            } else {
                folders(ui);
                if !switch && paths[0].join(".git").exists() {
                    ui.set_min_height(298.);
                }
            }
            let has_git = paths.iter().any(|p| p.join(".git").exists());
            let selected = !self.trees.selected.is_empty();
            if has_git && !switch {
                ui.label(label(
                    "Worktrees start at the last commit. Unsaved and uncommitted edits stay here.",
                ));
            }
            ui.add_space(2.);
            let mut start = false;
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    start = ui
                        .add_enabled(
                            !switch || selected,
                            primary(if switch {
                                "Switch to worktree"
                            } else {
                                "Start new chat"
                            })
                            .min_size(egui::vec2(128., 30.)),
                        )
                        .clicked();
                    if has_git {
                        ui.add_space(4.);
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add_enabled(
                                selected,
                                TextEdit::singleline(&mut self.trees.label)
                                    .desired_width(f32::INFINITY)
                                    .margin(egui::Margin::symmetric(8, 6))
                                    .hint_text("Branch topic (optional)"),
                            )
                            .on_disabled_hover_text("Select Isolate in Git to create a branch");
                        });
                    }
                });
            });
            if switch {
                ui.label(label(
                    "Select Isolate in Git for each repository you want to move.",
                ));
            }
            if start {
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
        if self.trees.switching {
            return;
        }
        if reviewing.is_none() {
            ui.add_space(6.);
            ui.separator();
            ui.horizontal(|ui| {
                tree_icon(ui, Icon::Branch, colors().muted);
                ui.label(RichText::new("Git worktrees").family(bold()).size(13.));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(label(if self.trees.owned.is_empty() {
                        "No linked checkouts".to_owned()
                    } else {
                        model::count(self.trees.owned.len(), "checkout")
                    }));
                });
            });
        }
        for t in self.trees.owned.clone() {
            if reviewing.as_ref().is_some_and(|p| p != &t.path) {
                continue;
            }
            if reviewing.is_none() {
                ui.separator();
            }
            if let Some((_, r)) = &self.trees.review {
                for (heading, branch, revision, path) in [
                    ("Source", &t.target, &r.base, &t.source),
                    ("Worktree", &t.branch, &r.tip, &t.path),
                ] {
                    ui.horizontal(|ui| {
                        ui.allocate_ui(egui::vec2(65., 20.), |ui| {
                            ui.set_width(65.);
                            ui.label(label(heading));
                        });
                        ui.monospace(&revision[..12]).on_hover_text(revision);
                        ui.add(egui::Label::new(branch.as_str()).truncate())
                            .on_hover_text(format!("{branch}\n{}", path.display()));
                    });
                }
            } else {
                ui.strong(format!("{} → {}", t.branch, t.target));
                ui.label(format!(
                    "{}\nSource · {}",
                    t.path.display(),
                    t.source.display()
                ));
            }
            let mut action = None;
            ui.horizontal(|ui| {
                if ui
                    .button(if reviewing.is_some() {
                        "Refresh review"
                    } else {
                        "Review commits"
                    })
                    .clicked()
                {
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
                        let folders = vec![t.path];
                        let settings = SessionTemplate {
                            folders,
                            ..Default::default()
                        };
                        Ok(Outcome::Created(settings, vec![]))
                    } else {
                        let r = t.review()?;
                        Ok(Outcome::Reviewed(t.path, r))
                    }
                });
                return;
            }
            if let Some((_, r)) = self.trees.review.clone().filter(|(p, _)| p == &t.path) {
                section(ui, "Reviewed commit");
                ui.add(
                    egui::Label::new(RichText::new(&r.tip).monospace())
                        .selectable(true)
                        .wrap(),
                );
                egui::ScrollArea::both()
                    .id_salt("review patch")
                    .max_height(240.)
                    .show(ui, |ui| {
                        ui.monospace(r.summary.as_ref());
                    });
                if let Some(pages) = r.pages.as_ref() {
                    ui.label("The combined patch exceeds 2 MiB. Review each file separately.");
                    if let Some(name) = pages.files.get(pages.index) {
                        ui.strong(format!(
                            "{} of {} · {}",
                            pages.index + 1,
                            pages.files.len(),
                            name.escape_debug()
                        ));
                        if let Some(patch) = &pages.patch {
                            let offsets = &pages.line_offsets;
                            let height = ui.text_style_height(&egui::TextStyle::Monospace);
                            egui::ScrollArea::both()
                                .id_salt(("file patch", &r.tip, pages.index))
                                .max_height(240.)
                                .show_rows(ui, height, offsets.len() - 1, |ui, range| {
                                    for i in range {
                                        let line = patch[offsets[i]..offsets[i + 1]]
                                            .trim_end_matches(['\r', '\n']);
                                        ui.add(
                                            egui::Label::new(RichText::new(line).monospace())
                                                .extend(),
                                        );
                                    }
                                });
                        }
                        let next = if pages.patch.is_none() {
                            "Show first patch"
                        } else if pages.index + 1 == pages.files.len() {
                            "Finish file review"
                        } else {
                            "Next file"
                        };
                        if ui.button(next).clicked() {
                            self.tree_job(ctx, move |_| {
                                let review = t.next_file(r)?;
                                Ok(Outcome::Reviewed(t.path, review))
                            });
                            return;
                        }
                        continue;
                    }
                    if !r.all_visible() {
                        ui.colored_label(
                            colors().warn,
                            "Not all changes could be shown. Review and integrate in Git.",
                        );
                        continue;
                    }
                    ui.label("All file patches shown.");
                }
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
                    "Remove clean checkout · keep branch".to_owned()
                } else {
                    format!("Fast-forward source to {}", &r.tip[..12])
                };
                ui.label(if remove {
                    "Already integrated. Removal leaves saved chats pointing to a missing folder."
                } else {
                    "Updates the source branch locally. Nothing is pushed. Stop external writers first."
                });
                match self.can_finish_tree(&t, remove) {
                    Err(e) => {
                        ui.label(e.to_string());
                    }
                    Ok(()) => {
                        if ui
                            .add(if remove {
                                danger(&label)
                            } else {
                                primary(&label)
                            })
                            .clicked()
                        {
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
