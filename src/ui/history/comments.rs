//! Comments on the lines of a diff, from the box between the lines to the list of all of them.
use super::*;
use crate::review::{self, Comment, Place, Subject};
use egui::{Key, Modifiers};

/// The comments of a chat while a diff is on the screen.
pub(super) struct Notes<'a> {
    pub(super) list: &'a mut Vec<Comment>,
    pub(super) changed: bool,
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

    pub(super) fn count(&self, subject: &Subject, file: &str) -> usize {
        let here = |c: &&Comment| c.subject.file == file && c.subject.beside(subject);
        written(self.list).filter(here).count()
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
                let text = TextEdit::multiline(&mut c.text)
                    .id(field)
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
                self.changed |= resp.changed();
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

/// What the list of all comments asks for.
pub(super) enum Go {
    Jump(u64),
    Delete(u64),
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

/// How many comments there are, with a list of them. `open` are the repositories of the chat.
pub(super) fn all(ui: &mut Ui, list: &[Comment], open: &[&Path], locked: bool) -> Option<Go> {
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
                    let here = open.contains(root);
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
                    for c in written(list).filter(|c| c.subject.root == *root) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.;
                            let found = chrome::Found {
                                lead: format!("{}, {}", c.subject.file, c.lines.name()),
                                text: c.text.split_whitespace().collect::<Vec<_>>().join(" "),
                                hit: 0..0,
                            };
                            let row = vec2(ui.available_width() - 28., 30.);
                            let row = ui.allocate_ui(row, |ui| {
                                ui.add_enabled_ui(here, |ui| {
                                    chrome::found_row(ui, None, &found, None, false)
                                })
                            });
                            if row.inner.inner.clicked() {
                                go = Some(Go::Jump(c.id));
                                ui.close();
                            }
                            let hint = format!("Delete the comment on {}", found.lead);
                            let delete = ui.add_enabled_ui(!locked, |ui| {
                                Icon::Close.button(ui, 24., false, &hint)
                            });
                            if delete.inner.clicked() {
                                go = Some(Go::Delete(c.id));
                            }
                        });
                    }
                }
            });
        });
    go
}

/// The row below the lines, with what can be done with all comments.
pub(super) fn bar(ui: &mut Ui, notes: &Notes, open: &[&Path]) -> Option<Go> {
    let row = vec2(ui.available_width(), 28.);
    let across = egui::Layout::left_to_right(egui::Align::Center);
    let bar = ui.allocate_ui_with_layout(row, across, |ui| {
        let go = all(ui, notes.list, open, notes.locked);
        if notes.full() {
            let text = "There is no room for more comments. Send these first.";
            ui.add(egui::Label::new(label(text).color(colors().warn)).truncate());
        }
        go
    });
    bar.inner
}

impl App {
    /// Opens the diff that a comment of the open chat is on.
    pub(in crate::ui) fn show_comment(&mut self, id: u64) {
        let mut comments = self.desk.session().comments.iter();
        let Some(c) = comments.find(|c| c.id == id).cloned() else {
            return;
        };
        if self
            .review
            .as_ref()
            .is_none_or(|r| r.root != c.subject.root)
        {
            self.review_file(&c.subject.root.join(&c.subject.file));
        }
        if let Some(review) = &mut self.review {
            review.files.jump(&c);
        }
    }

    /// The line above the message box while comments wait to be sent.
    pub(in crate::ui) fn unsent(&self, ui: &mut Ui) -> Option<Unsent> {
        let i = self.desk.active;
        let list = &self.desk.sessions[i].comments;
        written(list).next()?;
        let text = format!("{} not sent", total(list));
        let repos = self.explorer.get(&i).map(|ex| &ex.workspace.repos);
        let open = |c: &&Comment| {
            let mut repos = repos.into_iter().flatten();
            repos.any(|repo| repo.root == c.subject.root)
        };
        let first = written(list).find(open);
        let line = ui.horizontal(|ui| {
            let button = if first.is_some() {
                ui.button("Show comments")
            } else {
                let hint = "Their folder is not in this chat any more.";
                ui.button("Delete comments").on_hover_text(hint)
            };
            ui.add(egui::Label::new(label(&text)).truncate())
                .on_hover_text(text);
            let ask = first.map_or(Unsent::Delete, |c| Unsent::Show(c.id));
            button.clicked().then_some(ask)
        });
        line.inner
    }

    pub(in crate::ui) fn answer_unsent(&mut self, ctx: &Context, ask: &Unsent) {
        match ask {
            Unsent::Show(id) => self.show_comment(*id),
            Unsent::Delete => {
                self.desk.session_mut().comments.clear();
                self.changed(ctx);
            }
        }
    }
}

/// What the line above the message box asks for.
pub(in crate::ui) enum Unsent {
    Show(u64),
    Delete,
}
