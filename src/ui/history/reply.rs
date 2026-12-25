//! What one reply changed on disk, however the folder looks by now.
use super::comments::Notes;
use super::diff::Page;
use super::files::{Files, Listing, Reading};
use super::outbox::{Go, Offer};
use super::*;
use crate::review::{Comment, Source, Subject};
use crate::workspace::turns::{self, Outcome, Repo};
use std::{collections::BTreeSet, sync::Arc};

type Row = (String, String);

/// What takes the place of the files for a moment.
enum Panel {
    /// What an undo would do, before it is confirmed.
    Ask(Reading<Outcome>),
    /// What was left alone after all.
    Left(Reply<Vec<(usize, String)>>),
}

const KEYS: &str = "A file for keys or passwords, such as .env, was deleted or lost some of its content during this reply. It can also be one that Git ignores, and initd cannot bring it back. What it held may now be only in a file listed here, so look there before you undo.";

enum Ask {
    Open(PathBuf),
    Plan,
    /// Undo these files, or take that back.
    Restore(bool, BTreeSet<usize>),
    Comments(Go),
}

pub(in crate::ui) struct Past {
    store: PathBuf,
    changes: model::Changes,
    /// Who replied, when, and to what.
    heading: String,
    /// What a comment is about.
    source: Source,
    /// To this comment once the files are known.
    goto: Option<Comment>,
    record: Reading<(Arc<Vec<Repo>>, Vec<Row>)>,
    files: Files,
    panel: Option<Panel>,
}

impl Past {
    fn new(ctx: &Context, store: PathBuf, s: &model::Session, n: usize) -> Option<Self> {
        let entry = &s.history[n];
        let changes = entry.changes.clone()?;
        let mut heading = vec![entry.author.clone()];
        heading.extend(entry.sent.map(date));
        let who = entry.author.split(' ').next().unwrap_or_default();
        let when = entry.sent.map(|at| format!(" of {}", date(at)));
        let source = Source::Reply {
            id: changes.id.clone(),
            name: format!("{who}’s reply{}", when.unwrap_or_default()),
        };
        // A correction on the way is not what the reply is about.
        let asked = |e: &&Entry| e.input && !e.author.contains("Steered");
        if let Some(prompt) = s.history[..n].iter().rfind(asked) {
            let line = prompt.body.trim().lines().next().unwrap_or_default();
            heading.push(format!("“{}”", model::short(line, 200)));
        }
        Some(Self {
            record: Self::read(ctx, &store, &changes.id),
            store,
            changes,
            heading: heading.join("   ·   "),
            source,
            goto: None,
            files: Files::select(String::new()),
            panel: None,
        })
    }

    fn read(ctx: &Context, store: &Path, id: &str) -> Reading<(Arc<Vec<Repo>>, Vec<Row>)> {
        let (store, id) = (store.to_owned(), id.to_owned());
        Reading::new(ctx, move || {
            let repos = turns::open(&store, &id)?;
            let rows = turns::rows(&repos);
            Ok((Arc::new(repos), rows))
        })
    }

    pub(super) fn is(&self, id: &str) -> bool {
        self.changes.id == id
    }

    pub(super) fn jump(&mut self, c: &Comment) {
        self.goto = Some(c.clone());
        self.panel = None;
    }

    /// `off` says why files cannot be put back now.
    fn show(
        &mut self,
        ui: &mut Ui,
        off: Option<&str>,
        running: bool,
        (notes, offer): (&mut Notes, &Offer),
    ) -> Option<Ask> {
        let mut ask = None;
        let mut go = None;
        if let Some((repos, rows)) = self.record.poll()
            && let Some(c) = self.goto.take()
        {
            let here = |n: &usize| {
                let (root, file) = turns::file(repos, *n);
                *root == *c.subject.root && file == c.subject.file
            };
            if let Some(n) = (0..rows.len()).find(here) {
                self.files.jump(&rows[n].1, c.id);
            }
        }
        let row = vec2(ui.available_width(), 26.);
        let side = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(row, side, |ui| {
            let file = self.record.get().and_then(|(repos, rows)| {
                let n = rows.iter().position(|(_, f)| *f == self.files.selected)?;
                Some(turns::path(repos, n)).filter(|path| path.is_file())
            });
            if self.panel.is_none() {
                let button = ui.add_enabled(file.is_some(), Button::new("Open file"));
                ask = file.filter(|_| button.clicked()).map(Ask::Open);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(label(&self.heading)).truncate())
                    .on_hover_text(&self.heading);
            });
        });
        let note = match self.changes.beside.join(" and ") {
            who if who.is_empty() => {
                "What you or another program changed in these folders meanwhile is here too.".into()
            }
            who => {
                format!("{who} worked in the same folder meanwhile. Those changes are here too.")
            }
        };
        ui.add(egui::Label::new(label(&note)).truncate())
            .on_hover_text(&note);
        ui.separator();
        let up = egui::Layout::bottom_up(egui::Align::Min);
        ui.allocate_ui_with_layout(ui.available_size(), up, |ui| {
            let row = vec2(ui.available_width(), 28.);
            let mut close = false;
            if let Some((repos, _)) = self.record.get() {
                ui.allocate_ui_with_layout(row, side, |ui| {
                    let enabled = off.is_none() && !running;
                    // Another button takes the place of the one that was pressed.
                    let repeated = repeated(ui);
                    let undone = turns::open_ends(repos, true);
                    let mut text = match undone.len() {
                        _ if turns::busy(repos) => {
                            "This was cut short, so only some of the files were put back.".into()
                        }
                        0 => String::new(),
                        1 => "1 file was put back as it was before this reply.".into(),
                        n => format!("{n} files were put back as they were before this reply."),
                    };
                    match &self.panel {
                        Some(Panel::Ask(plan)) => {
                            let done = plan.get().map_or(&[][..], |plan| &plan.done);
                            let name = match done.len() {
                                0 => "Undo".into(),
                                n => format!("Undo {}", model::count(n, "file")),
                            };
                            let button =
                                ui.add_enabled(enabled && !done.is_empty(), primary(&name));
                            if button.clicked() && !repeated {
                                ask = Some(Ask::Restore(false, done.iter().copied().collect()));
                            }
                            close = ui.button("Cancel").clicked();
                            text = "The agent is not told.".into();
                        }
                        Some(Panel::Left(_)) => close = ui.button("Back").clicked(),
                        None => {
                            let open = !turns::open_ends(repos, false).is_empty();
                            let undo = Button::new("Undo these changes…");
                            if open && ui.add_enabled(enabled, undo).clicked() {
                                ask = Some(Ask::Plan);
                            }
                            let back = Button::new("Put them back");
                            if !undone.is_empty()
                                && ui.add_enabled(enabled, back).clicked()
                                && !repeated
                            {
                                ask = Some(Ask::Restore(true, undone));
                            }
                        }
                    }
                    let mut ink = colors().muted;
                    if let Some(off) = off {
                        (text, ink) = (off.into(), colors().warn);
                    } else if running {
                        text = "Putting files back…".into();
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        if running {
                            Flick::busy(ui);
                        }
                        ui.add(egui::Label::new(label(&text).color(ink)).truncate())
                            .on_hover_text(&text);
                    });
                });
                let asks = matches!(self.panel, Some(Panel::Ask(_)));
                if asks && turns::moved(repos) {
                    ui.label(label("Commits and branches stay as this reply left them."));
                }
                if asks && turns::keys_changed(repos) {
                    ui.label(label(KEYS).color(colors().warn));
                }
                ui.separator();
            }
            go = offer.show(ui, notes);
            let rest = egui::UiBuilder::new()
                .max_rect(ui.available_rect_before_wrap())
                .layout(egui::Layout::top_down(egui::Align::Min));
            ui.scope_builder(rest, |ui| {
                let Some((repos, rows)) = self.record.show(ui, "Reading changes…") else {
                    return;
                };
                match &mut self.panel {
                    Some(Panel::Ask(plan)) => {
                        if let Some(plan) = plan.show(ui, "Checking files…") {
                            list(ui, rows, &plan.done, &plan.left);
                        }
                    }
                    Some(Panel::Left(Ok(left))) => list(ui, rows, &[], left),
                    Some(Panel::Left(Err(message))) => {
                        ui.colored_label(colors().warn, message);
                    }
                    None => {
                        let id = &self.changes.id;
                        let files = Listing {
                            files: rows,
                            ticks: None,
                            note: None,
                        };
                        let subject = |name: &str| {
                            let n = rows.iter().position(|(_, row)| row == name);
                            let (root, file) = n.map_or_else(Default::default, |n| {
                                let (root, file) = turns::file(repos, n);
                                (root.to_owned(), file)
                            });
                            let source = self.source.clone();
                            Subject { root, file, source }
                        };
                        let notes = Some((&mut *notes, &subject as _));
                        self.files.show(ui, id, files, notes, |file, _| {
                            let (store, id, repos) =
                                (self.store.clone(), id.clone(), repos.clone());
                            let subject = Some(subject(file));
                            let n = rows.iter().position(|(_, name)| name == file);
                            let n = n.unwrap_or_default();
                            move || {
                                Ok(Page {
                                    rows: turns::lines(&store, &id, &repos, n)?,
                                    subject,
                                    ..Default::default()
                                })
                            }
                        });
                    }
                }
            });
            if close {
                self.panel = None;
            }
        });
        let go = go.or_else(|| offer.pressed(notes));
        go.map(Ask::Comments).or(ask)
    }
}

/// The files that an undo touches, by what happens to them, and those that it leaves alone.
fn list(ui: &mut Ui, rows: &[Row], done: &[usize], left: &[(usize, String)]) {
    let named = |status: &str| {
        let rows = done.iter().map(|&n| &rows[n]);
        let rows = rows.filter(|(s, _)| (s == "A") == (status == "A"));
        rows.map(|(_, name)| (name, "")).collect::<Vec<_>>()
    };
    let alone = left.iter().map(|(n, why)| (&rows[*n].1, why.as_str()));
    let groups = [
        ("Put back as they were before this reply", named("")),
        ("Removed, because they are new in this reply", named("A")),
        ("Left alone", alone.collect()),
    ];
    ScrollArea::vertical()
        .id_salt("undo")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (heading, files) in groups.iter().filter(|(_, files)| !files.is_empty()) {
                section(ui, &format!("{heading}   {}", files.len()));
                for (name, why) in files {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(*name);
                        ui.label(label(*why).color(colors().warn));
                    });
                }
            }
        });
}

impl App {
    /// Shows what the reply with these changes did, from the open chat.
    pub(in crate::ui) fn show_reply(&mut self, ctx: &Context, id: &str) {
        let s = self.desk.session();
        let own = |e: &Entry| e.changes.as_ref().is_some_and(|c| c.id == id);
        let n = s.history.iter().position(own);
        self.past = n.and_then(|n| Past::new(ctx, self.changes_dir(), s, n));
        if self.past.is_some() {
            self.outbox.opened();
            self.dialog = Dialog::Reply;
        }
    }

    pub(in crate::ui) fn changes_dir(&self) -> PathBuf {
        self.store.dir.join("changes")
    }

    pub(in crate::ui) fn reply_changes(&mut self, ui: &mut Ui, ctx: &Context) {
        let Some(mut past) = self.past.take() else {
            return;
        };
        let roots = past.record.get().map(|(repos, _)| turns::roots(repos));
        let roots = roots.unwrap_or_default();
        let off = self.worker(&roots).or_else(|| {
            let (commit, tree) = (self.committing(&roots), self.trees.busy);
            let why = match (commit, tree) {
                (true, _) => "Off while a commit runs in this folder.",
                (_, true) => "Off while a worktree is being changed.",
                _ => return None,
            };
            Some(why.into())
        });
        let (store, id) = (past.store.clone(), past.changes.id.clone());
        let offer = self.offer(ctx);
        let mut notes = Notes::new(&mut self.desk.session_mut().comments);
        notes.locked = offer.looking;
        let undoing = self.undoing.is_some();
        let ask = past.show(ui, off.as_deref(), undoing, (&mut notes, &offer));
        let (changed, edited) = (notes.changed, notes.edited);
        let mut go = None;
        match ask {
            Some(Ask::Comments(ask)) => go = Some(ask),
            Some(Ask::Open(file)) => {
                self.dialog = Dialog::None;
                self.open_file(ctx, file);
            }
            Some(Ask::Plan) => {
                let unsaved = self.unsaved();
                past.panel = Some(Panel::Ask(Reading::new(ctx, move || {
                    turns::restore(&store, &id, false, &unsaved, None)
                })));
            }
            Some(Ask::Restore(redo, files)) => {
                let unsaved = self.unsaved();
                self.undoing = Some(roots);
                self.background(ctx, move || {
                    let result = turns::restore(&store, &id, redo, &unsaved, Some(&files));
                    Message::Restored(id, redo, result.map_err(|e| format!("{e:#}")))
                });
            }
            None => {}
        }
        self.past = Some(past);
        self.noted(ctx, changed, edited, go);
    }

    /// Agents wait while files are put back in one of their folders.
    pub(in crate::ui) fn undoing(&self, folders: &[PathBuf]) -> bool {
        let mut roots = self.undoing.iter().flatten();
        roots.any(|root| folders.iter().any(|f| trees::overlap(f, root)))
    }

    pub(in crate::ui) fn restored(
        &mut self,
        ctx: &Context,
        id: &str,
        redo: bool,
        result: Reply<Outcome>,
    ) {
        self.undoing = None;
        self.refresh(ctx, self.desk.active);
        let shown = self.past.as_mut().filter(|past| past.changes.id == id);
        if let Some(past) = shown.filter(|_| self.dialog == Dialog::Reply) {
            past.record = Past::read(ctx, &past.store, id);
            past.panel = match result {
                Ok(outcome) if outcome.left.is_empty() => None,
                Ok(outcome) => Some(Panel::Left(Ok(outcome.left))),
                Err(e) => Some(Panel::Left(Err(e))),
            };
            return;
        }
        self.notice = match result {
            Err(e) => e,
            Ok(outcome) => {
                let files = model::count(outcome.done.len(), "file");
                let how = if redo { "Put back" } else { "Undid" };
                match outcome.left.len() {
                    0 => format!("{how} the changes to {files}."),
                    n => format!("{how} the changes to {files} and left {n} alone."),
                }
            }
        };
    }
}
