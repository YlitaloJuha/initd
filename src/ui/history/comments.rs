//! Comments on the lines of a diff, from the box between the lines to the list of all of them.
use super::outbox::Go;
use super::*;
use crate::review::{self, Comment, Place, Source, Subject};
use egui::{Key, Modifiers};

/// The comments of a chat while a diff is on the screen.
pub(super) struct Notes<'a> {
    pub(super) list: &'a mut Vec<Comment>,
    pub(super) changed: bool,
    /// By the person, not because the file changed.
    pub(super) edited: bool,
    /// Nothing can be edited while the files are looked at before sending.
    pub(super) locked: bool,
    /// The keys for the send button were pressed.
    pub(super) send: bool,
}

/// How a comment is left.
pub(super) enum Exit {
    Lines,
    /// To the next comment, or the one before.
    Next(bool),
    Delete,
}

pub(super) fn field(id: u64) -> egui::Id {
    egui::Id::new(("comment", id))
}

fn focused(ctx: &Context, id: u64) -> bool {
    let field = field(id);
    // Escape clears the focus at the start of the frame.
    ctx.memory(|m| m.has_focus(field) || m.had_focus_last_frame(field))
}

/// The comments that count. A box without text goes away.
pub(super) fn written(list: &[Comment]) -> impl Iterator<Item = &Comment> {
    list.iter().filter(|c| !c.blank())
}

impl<'a> Notes<'a> {
    pub(super) fn new(list: &'a mut Vec<Comment>) -> Self {
        Self {
            list,
            changed: false,
            edited: false,
            locked: false,
            send: false,
        }
    }

    /// Forgets boxes without text, except the one that is being written.
    pub(super) fn tidy(&mut self, ctx: &Context, goto: Option<u64>) {
        let before = self.list.len();
        self.list
            .retain(|c| !c.blank() || goto == Some(c.id) || focused(ctx, c.id));
        self.changed |= self.list.len() != before;
    }

    pub(super) fn full(&self) -> bool {
        review::full(self.list)
    }

    pub(super) fn count(&self, subject: &Subject) -> usize {
        written(self.list)
            .filter(|c| c.subject.same(subject))
            .count()
    }

    /// One comment. Without a place in the diff it says where its lines are, and quotes them.
    pub(super) fn edit(&mut self, ui: &mut Ui, index: usize, focus: bool) -> Option<Exit> {
        let others = self.list.iter().enumerate();
        let others = others.filter(|(n, _)| *n != index).map(|(_, c)| c);
        let room = review::room(others).saturating_sub(self.list[index].frame());
        let c = &mut self.list[index];
        let field = field(c.id);
        let mut exit = None;
        if focused(ui.ctx(), c.id) {
            ui.input_mut(|i| {
                if i.consume_key(Modifiers::NONE, Key::Escape) {
                    exit = Some(Exit::Lines);
                } else if i.modifiers.shift {
                    // A new line, from the field itself.
                } else if i.consume_key(Modifiers::COMMAND, Key::Enter)
                    || i.consume_key(Modifiers::CTRL, Key::Enter)
                {
                    self.send = true;
                } else if i.consume_key(Modifiers::NONE, Key::Enter) {
                    exit = Some(Exit::Lines);
                } else if i.consume_key(Modifiers::ALT, Key::ArrowUp) {
                    exit = Some(Exit::Next(true));
                } else if i.consume_key(Modifiers::ALT, Key::ArrowDown) {
                    exit = Some(Exit::Next(false));
                }
            });
        }
        let edge = if ui.memory(|m| m.has_focus(field)) {
            colors().accent
        } else {
            colors().edge
        };
        let frame = card().inner_margin(8).stroke(Stroke::new(1_f32, edge));
        ui.add_space(3.);
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 4.;
            let lines = c.lines.name();
            if let Some(note) = c.place.note() {
                let text = format!("{note}   ·   {lines}");
                ui.add(egui::Label::new(label(text).color(colors().warn)).wrap());
                for line in c.quote.lines().take(6) {
                    let text = RichText::new(line).monospace().size(12.);
                    ui.add(egui::Label::new(text.color(colors().muted)).truncate());
                }
                if c.quote.lines().count() > 6 {
                    ui.label(label("…"));
                }
                c.warned |= c.place == Place::Changed;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                let delete = ui.add_enabled_ui(!self.locked, |ui| {
                    Icon::Close.button(ui, 22., false, &format!("Delete the comment on {lines}"))
                });
                if delete.inner.clicked() {
                    exit = Some(Exit::Delete);
                }
                // Text that is pasted here has to be checked for secrets, as in the message box.
                // That check belongs before the field, which takes the text and saves it.
                let text = caret::multiline(ui, field, &mut c.text)
                    .desired_width(ui.available_width())
                    .desired_rows(1)
                    .interactive(!self.locked)
                    .frame(false)
                    .hint_text("Write a comment");
                let resp = ui.add(text);
                art::field_name(&resp, &format!("Comment on {lines}"));
                if focus {
                    resp.request_focus();
                }
                self.edited |= resp.changed();
            });
            let full = c.trim(room);
            if full || c.text.len() + 4 > review::TEXT.min(room) {
                let text = "This comment is full. Send it, or use another one.";
                ui.label(label(text).color(colors().warn));
            }
        });
        exit
    }
}

/// Such as “3 comments in 2 repositories”.
pub(super) fn total(list: &[Comment]) -> String {
    let mut roots: Vec<_> = written(list).map(|c| &c.subject.root).collect();
    let text = model::count(roots.len(), "comment");
    roots.sort();
    roots.dedup();
    match roots.len() {
        0 | 1 => text,
        n => format!("{text} in {n} repositories"),
    }
}

/// Whether a comment is on something in these folders. Others cannot be sent.
pub(super) fn within(folders: &[PathBuf], c: &Comment) -> bool {
    folders.iter().any(|f| trees::overlap(f, &c.subject.root))
}

/// How many comments there are, with a list of them. `folders` are those of the chat.
pub(super) fn all(ui: &mut Ui, notes: &Notes, folders: &[PathBuf]) -> Option<Go> {
    let list = &*notes.list;
    let font = FontId::proportional(13.);
    let button = chrome::control(ui, Some(Icon::Chat), &total(list), colors().fg, true, font);
    let mut go = None;
    egui::Popup::menu(&button)
        .frame(chrome::menu_frame(ui.ctx()))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(430.);
            ui.spacing_mut().item_spacing.y = 0.;
            let mut roots: Vec<&Path> = vec![];
            for c in written(list) {
                if !roots.contains(&&*c.subject.root) {
                    roots.push(&c.subject.root);
                }
            }
            ScrollArea::vertical().max_height(320.).show(ui, |ui| {
                for root in &roots {
                    let own = || written(list).filter(|c| c.subject.root == *root);
                    let here = own().any(|c| within(folders, c));
                    if roots.len() > 1 || !here {
                        let gone = if here {
                            ""
                        } else {
                            "   ·   Not in this chat, so not sent"
                        };
                        ui.add_space(4.);
                        ui.label(label(format!("  {}{gone}", file_name(root))))
                            .on_hover_text(root.display().to_string());
                    }
                    for c in own() {
                        go = row(ui, c, here, notes.locked).or(go.take());
                    }
                }
            });
        });
    go
}

fn row(ui: &mut Ui, c: &Comment, here: bool, locked: bool) -> Option<Go> {
    let mut go = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        let changed = if c.place == Place::Changed {
            " (changed)"
        } else {
            ""
        };
        // The time of a reply would leave no room for the comment.
        let past = match &c.subject.source {
            Source::Working { .. } => String::new(),
            Source::Reply { .. } => " in a reply".into(),
            Source::Commit { .. } => format!(" in {}", c.subject.past().unwrap_or_default()),
        };
        let found = chrome::Found {
            lead: format!("{}, {}{past}{changed}", c.subject.file, c.lines.name()),
            text: c.text.split_whitespace().collect::<Vec<_>>().join(" "),
            hit: 0..0,
        };
        let size = vec2(ui.available_width() - 28., 30.);
        let row = ui.allocate_ui(size, |ui| {
            ui.add_enabled_ui(here, |ui| chrome::found_row(ui, None, &found, None, false))
        });
        if row.inner.inner.clicked() {
            go = Some(Go::Jump(c.id));
            ui.close();
        }
        let hint = format!(
            "Delete the comment on {}, {}",
            c.subject.file,
            c.lines.name()
        );
        let delete = ui.add_enabled_ui(!locked, |ui| Icon::Close.button(ui, 24., false, &hint));
        // The next one is in this place for the second click of a double-click.
        if delete.inner.clicked() && !repeated(ui) {
            go = Some(Go::Delete(c.id));
        }
    });
    go
}

impl App {
    /// Opens the diff that a comment of the open chat is on.
    pub(in crate::ui) fn show_comment(&mut self, ctx: &Context, id: u64) {
        let mut comments = self.desk.session().comments.iter();
        let Some(c) = comments.find(|c| c.id == id).cloned() else {
            return;
        };
        let root = &c.subject.root;
        match &c.subject.source {
            Source::Working { .. } => {
                let open = self.review.as_ref().is_some_and(|r| r.root == *root);
                if self.dialog != Dialog::Review || !open {
                    self.review_file(&root.join(&c.subject.file));
                }
                let shown = self.dialog == Dialog::Review;
                let review = self.review.as_mut().filter(|r| shown && r.root == *root);
                match review {
                    Some(review) => review.files.jump(&c.subject.file, id),
                    None => self.notice = format!("{} is no longer open.", file_name(root)),
                }
            }
            Source::Reply { id: reply, .. } => {
                if self.dialog != Dialog::Reply || !self.past.as_ref().is_some_and(|p| p.is(reply))
                {
                    self.show_reply(ctx, reply);
                }
                match &mut self.past {
                    Some(past) => past.jump(&c),
                    None => self.notice = "This reply is no longer in the chat.".into(),
                }
            }
            Source::Commit { id: commit } => {
                let open = self.commit.as_ref();
                let open = open.filter(|_| self.dialog == Dialog::Commit);
                if !open.is_some_and(|open| open.is(root, commit)) {
                    self.commit = Some(Inspection::find(ctx, root.clone(), commit));
                    self.outbox.opened();
                    self.dialog = Dialog::Commit;
                }
                if let Some(open) = &mut self.commit {
                    open.jump(&c);
                }
            }
        }
    }

    /// After a view with comments was drawn.
    pub(super) fn noted(&mut self, ctx: &Context, changed: bool, edited: bool, go: Option<Go>) {
        if edited {
            self.outbox.forget();
        }
        if changed || edited {
            self.changed(ctx);
        }
        if let Some(go) = go {
            self.comments(ctx, go);
        }
    }
}
