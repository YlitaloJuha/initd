//! Choosing changed files and committing them.
use super::{
    comments::Notes,
    files::Files,
    leaks::{self, Mark},
    outbox::Go,
    *,
};
use crate::{
    secrets::{Fine, Id},
    workspace::{
        commit::{self, Done, Order, Stamp},
        leaks::Report,
    },
};
use std::{
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub(super) enum Ask {
    Refresh,
    Commit(Order),
    Comments(Go),
    Fine(Id),
    Push,
}

/// A commit being prepared for one repository. It outlives the dialog.
#[derive(Default)]
pub(in crate::ui) struct Draft {
    pub(super) ticks: BTreeSet<String>,
    message: String,
    /// Each file as it was when its changes were last on the screen.
    pub(super) seen: HashMap<String, Stamp>,
    /// Stops the commit that runs now.
    stop: Option<Arc<AtomicBool>>,
    said: Option<Reply<String>>,
    /// What holds the next commit until the person has looked at it.
    held: Option<Report>,
    /// What was committed all the same, because a hook added it.
    leaked: Option<Report>,
    /// A file to look at again before anything is committed.
    pub(super) again: Option<String>,
    /// Puts the keyboard in the message.
    write: bool,
}

impl Draft {
    #[cfg(test)]
    pub(in crate::ui) fn begun() -> Self {
        Self {
            stop: Some(Default::default()),
            ..Default::default()
        }
    }
    pub(in crate::ui) fn running(&self) -> bool {
        self.stop.is_some()
    }
    pub(in crate::ui) fn stop(&self) {
        if let Some(stop) = &self.stop {
            stop.store(true, Ordering::Release);
        }
    }
    pub(super) fn forget(&mut self, id: Id) {
        for report in [&mut self.held, &mut self.leaked] {
            report.take_if(|report| {
                report.forget(id);
                report.clear()
            });
        }
    }
    /// Forget chosen files that have no changes any more.
    pub(super) fn keep(&mut self, changes: &[(String, String)]) {
        let listed = |file: &String| changes.binary_search_by(|(_, path)| path.cmp(file)).is_ok();
        self.ticks.retain(listed);
    }

    /// The message and the button, from the bottom of the dialog up.
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        repo: &workspace::Repo,
        partly: &[&str],
        unsaved: &[&str],
        off: Option<&str>,
    ) -> Option<Ask> {
        let mut ask = None;
        let row = vec2(ui.available_width(), 28.);
        let side = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(row, side, |ui| {
            let mut ink = colors().muted;
            let name = file_name(&repo.root);
            let text = match self.ticks.len() {
                _ if self.held.is_some() => "Commit anyway".into(),
                0 => "Commit".into(),
                n => format!("Commit {}", model::count(n, "file")),
            };
            let stopping = self.stop.as_ref().map(|stop| stop.load(Ordering::Acquire));
            let missing = if stopping.is_some() {
                Some("A commit is running.")
            } else if self.ticks.is_empty() {
                Some("Choose files first.")
            } else if self.message.trim().is_empty() {
                Some("Write a message first.")
            } else {
                off
            };
            let button = if self.held.is_some() {
                danger(&text)
            } else {
                primary(&text)
            };
            let button = ui
                .add_enabled(missing.is_none(), button)
                .on_disabled_hover_text(missing.unwrap_or_default());
            // The check can answer before the second click of a double-click.
            if button.clicked() && !(self.held.is_some() && repeated(ui)) {
                let files = self.ticks.iter();
                ask = Some(Ask::Commit(Order {
                    root: repo.root.clone(),
                    branch: repo.branch.clone(),
                    files: files
                        .map(|f| (f.clone(), self.seen.get(f).copied()))
                        .collect(),
                    message: self.message.trim().into(),
                    anyway: self.held.clone(),
                    fine: Fine::default(),
                }));
            }
            let text = if let Some(stopping) = stopping {
                // Beside the other button, so that a second click never lands on that.
                let button = ui.add_enabled(!stopping, egui::Button::new("Stop"));
                if button.clicked() {
                    self.stop();
                }
                if stopping {
                    "Stopping…"
                } else {
                    "Committing…"
                }
                .into()
            } else if let Some(off) = off {
                ink = colors().warn;
                off.into()
            } else if repo.branch == "HEAD (no branch)" {
                ink = colors().warn;
                format!("To {name}, where no branch is checked out")
            } else {
                format!("To {} in {name}", repo.branch)
            };
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if self.running() {
                    dots::named(ui, Sign::Work, "Committing");
                }
                ui.add(egui::Label::new(label(&text).color(ink)).truncate())
                    .on_hover_text(repo.root.display().to_string());
            });
        });
        let mut note = |text: String, ink| {
            ui.add(egui::Label::new(label(&text).color(ink)).truncate())
                .on_hover_text(text);
        };
        for (files, text) in [
            (unsaved, "Unsaved edits are not included"),
            (
                partly,
                "The whole file is committed, not just the staged part",
            ),
        ] {
            if !files.is_empty() {
                note(format!("{text}: {}", files.join(", ")), colors().warn);
            }
        }
        if let Some(Ok(text)) = &self.said
            && self.ticks.is_empty()
        {
            ui.horizontal(|ui| {
                ui.with_layout(side, |ui| {
                    let next = workspace::push::offered() && !self.running();
                    if next && ui.button("Push…").clicked() {
                        ask = Some(Ask::Push);
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(label(text).color(colors().good)).truncate())
                            .on_hover_text(text);
                    });
                });
            });
        }
        let lines = self.message.split('\n').count().clamp(2, 5);
        let height = lines as f32 * 17. + 10.;
        let down = egui::Layout::top_down(egui::Align::Min);
        ui.allocate_ui_with_layout(vec2(row.x, height), down, |ui| {
            ScrollArea::vertical()
                .id_salt(("commit message", &repo.root))
                .show(ui, |ui| {
                    let id = ui.id().with("message");
                    let field = caret::multiline(ui, id, &mut self.message)
                        .desired_width(f32::INFINITY)
                        .desired_rows(2)
                        .interactive(self.stop.is_none())
                        .hint_text("Commit message");
                    let field = ui.add(field);
                    art::field_name(&field, "Commit message");
                    if std::mem::take(&mut self.write) {
                        field.request_focus();
                    }
                });
        });
        let mut dismiss = false;
        let held = self.held.is_some();
        if let Some(report) = self.held.as_ref().or(self.leaked.as_ref()) {
            let title = match () {
                () if held && report.leaks.is_empty() => {
                    "Nothing was committed, because it could not be checked"
                }
                () if held => "Nothing was committed. This looks like a key or password",
                () if report.leaks.is_empty() => "The commit was made",
                () => "This is in the commit and looks like a key. Take it out before you push",
            };
            // Leave some of the files in sight.
            let most = (ui.available_height() - 110.).max(60.);
            let height = (leaks::height(report) + 46.).min(most);
            ui.allocate_ui_with_layout(vec2(row.x, height), down, |ui| {
                inset().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.with_layout(side, |ui| {
                            dismiss = Icon::Close.button(ui, 20., false, "Dismiss").clicked();
                            let left = egui::Layout::left_to_right(egui::Align::Center);
                            ui.with_layout(left, |ui| {
                                let title = RichText::new(title).color(colors().warn);
                                ui.add(egui::Label::new(title).truncate());
                            });
                        });
                    });
                    let room = height - 46.;
                    match leaks::show(ui, ("commit held", &repo.root), report, false, room) {
                        Some(Mark::Fine(id)) => ask = Some(Ask::Fine(id)),
                        Some(Mark::Show(file)) => self.again = Some(file),
                        None => {}
                    }
                });
            });
            if dismiss && held {
                self.held = None;
            } else if dismiss {
                self.leaked = None;
            }
            dismiss = false;
        }
        if let Some(Err(text)) = &self.said {
            let ink = colors().fg;
            let text = RichText::new(text).monospace().size(12.).color(ink);
            let galley = egui::WidgetText::from(text.clone()).into_galley(
                ui,
                Some(egui::TextWrapMode::Wrap),
                row.x - 40.,
                egui::TextStyle::Monospace,
            );
            // Leave some of the files in sight.
            let most = (ui.available_height() - 110.).max(60.);
            let height = (galley.size().y + 42.).min(most);
            ui.allocate_ui_with_layout(vec2(row.x, height), down, |ui| {
                inset().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.colored_label(colors().warn, "Nothing was committed");
                        ui.with_layout(side, |ui| {
                            dismiss = Icon::Close.button(ui, 20., false, "Dismiss").clicked();
                        });
                    });
                    ScrollArea::vertical()
                        .id_salt(("commit error", &repo.root))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(caret::selectable(ui, galley)).selectable(true))
                        });
                });
            });
        }
        if dismiss {
            self.said = None;
        }
        ask
    }
}

impl App {
    pub(in crate::ui) fn review_file(&mut self, path: &Path) {
        // One that is open stays if there is no repository.
        if let Some(review) = Review::new(&self.explorer[&self.desk.active], path) {
            let draft = self.drafts.entry(review.root.clone()).or_default();
            draft.keep(&review.changes);
            self.outbox.opened();
            self.dialog = Dialog::Review;
            self.review = Some(review);
        }
    }

    /// The same view, with the keyboard in the commit message.
    pub(in crate::ui) fn commit_file(&mut self, path: &Path) {
        self.review_file(path);
        if let Some(review) = &self.review
            && let Some(draft) = self.drafts.get_mut(&review.root)
        {
            draft.write = true;
        }
    }

    pub(in crate::ui) fn review_changes(&mut self, ui: &mut Ui, ctx: &Context) {
        let i = self.desk.active;
        let Some(mut review) = self.review.take() else {
            return;
        };
        let unsaved = self.unsaved();
        let off = self.held_up(&review.root);
        let offer = self.offer(ctx);
        let draft = self.drafts.entry(review.root.clone()).or_default();
        let ex = &self.explorer[&i];
        let mut notes = Notes::new(&mut self.desk.sessions[i].comments);
        notes.locked = offer.looking;
        let ask = review.show(
            ui,
            ex,
            draft,
            &unsaved,
            off.as_deref(),
            (&mut notes, &offer),
        );
        let (changed, edited) = (notes.changed, notes.edited);
        let mut go = None;
        match ask {
            Some(Ask::Comments(ask)) => go = Some(ask),
            Some(Ask::Refresh) => self.refresh(ctx, i),
            Some(Ask::Commit(mut order)) => {
                order.fine = Fine::load(&self.store.dir);
                let stop = Arc::new(AtomicBool::new(false));
                draft.stop = Some(stop.clone());
                draft.said = None;
                draft.held = None;
                self.background(ctx, move || {
                    let result = commit::commit(&order, &stop).map_err(|e| format!("{e:#}"));
                    Message::Committed(order, result)
                });
            }
            Some(Ask::Fine(id)) => self.not_secret(id),
            Some(Ask::Push) => return self.open_push(ctx, review.root),
            None => {}
        }
        self.review = Some(review);
        self.noted(ctx, changed, edited, go);
    }

    pub(super) fn unsaved(&self) -> Vec<PathBuf> {
        let docs = self.explorer.values().flat_map(|ex| &ex.docs);
        let unsaved = docs.filter(|d| d.dirty()).map(|d| d.path.clone());
        unsaved.collect()
    }

    /// Says so when the agent of a chat works in one of these folders.
    pub(super) fn worker(&self, roots: &[PathBuf]) -> Option<String> {
        let here = |f: &PathBuf| roots.iter().any(|root| trees::overlap(f, root));
        let mut sessions = self.running_sessions().map(|i| &self.desk.sessions[i]);
        let session = sessions.find(|s| s.folders.iter().any(here))?;
        let who = session.name();
        Some(format!("Off while “{who}” works in this folder."))
    }

    pub(in crate::ui) fn committed(&mut self, ctx: &Context, order: Order, result: Reply<Done>) {
        let draft = self.drafts.entry(order.root.clone()).or_default();
        let said = match result {
            Ok(Done::Committed(report)) => {
                if !report.clear() {
                    draft.leaked = Some(report);
                }
                draft.ticks.clear();
                draft.message.clear();
                if let Some(review) = self.review.as_mut().filter(|r| r.root == order.root) {
                    let done = |file: &str| order.files.iter().any(|(f, _)| f == file);
                    review.changes.retain(|(_, file)| !done(file));
                    if done(&review.files.selected) {
                        review.files = Files::select(String::new());
                    }
                }
                let files = model::count(order.files.len(), "file");
                Some(Ok(format!("Committed {files} to {}.", order.branch)))
            }
            Ok(Done::Changed(file)) => {
                let text =
                    format!("{file} changed after you looked at it. Check it, then commit again.");
                draft.again = Some(file);
                Some(Err(text))
            }
            Ok(Done::Held(report)) => {
                draft.held = Some(report);
                None
            }
            Err(e) => Some(Err(e)),
        };
        let shown = self.review.as_ref().is_some_and(|r| r.root == order.root);
        if !shown || self.dialog != Dialog::Review {
            let name = file_name(&order.root);
            self.notice = match &said {
                Some(Ok(_)) if draft.leaked.is_some() => {
                    format!("Look at the commit in {name}. Open Review changes to see why.")
                }
                Some(Ok(text)) => text.clone(),
                _ => format!("Nothing was committed in {name}. Open Review changes to see why."),
            };
        }
        draft.stop = None;
        draft.said = said;
        self.refresh(ctx, self.desk.active);
    }
}
