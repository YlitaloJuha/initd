//! Sending all comments of a chat to an agent.
use super::comments::{self, Notes};
use super::*;
use crate::review::{self, Comment, Found, Place, Subject};

/// What can be done with the comments.
pub(in crate::ui) enum Go {
    Jump(u64),
    Delete(u64),
    /// Those on a folder that is not in the chat any more.
    Clear,
    /// Who gets them from now on.
    To(Provider),
    Send(Provider),
    /// Into the message box instead.
    Draft,
    Chat,
}

/// The files are looked at once more in the background before anything is sent.
struct Look {
    /// The chat it was started in, which can be behind another one by then.
    chat: String,
    /// Nobody when the comments go into the message box.
    to: Option<Provider>,
    ids: Vec<u64>,
}

#[derive(Default)]
pub(in crate::ui) struct Outbox {
    /// Chosen for a chat instead of its own provider.
    to: Option<(String, Provider)>,
    look: Option<Look>,
    /// What came of the last time, by chat.
    said: Option<(String, Reply<String>)>,
}

impl Outbox {
    pub(in crate::ui) fn looking(&self) -> bool {
        self.look.is_some()
    }
    /// A comment was edited, so what came of the last time is old.
    pub(super) fn forget(&mut self) {
        self.said = None;
    }
    /// A view was opened. Why something was not sent is still news.
    pub(super) fn opened(&mut self) {
        self.said.take_if(|(_, said)| said.is_ok());
    }
}

/// Everything around the comments in a diff, worked out before it is drawn.
pub(super) struct Offer {
    folders: Vec<PathBuf>,
    to: Provider,
    /// How many can be sent, and how the button starts.
    count: usize,
    verb: &'static str,
    button: String,
    /// Why they cannot be sent now.
    missing: Option<String>,
    /// The model and permissions they are sent with.
    settings: String,
    warnings: Vec<String>,
    said: Option<Reply<String>>,
    pub(super) looking: bool,
    /// Who waits for an answer in the chat behind the dialog.
    asks: Option<Provider>,
}

impl Offer {
    /// The send button from the keyboard.
    pub(super) fn pressed(&self, notes: &Notes) -> Option<Go> {
        (notes.send && self.count > 0 && self.missing.is_none()).then_some(Go::Send(self.to))
    }

    /// From the bottom of a view up, below its files.
    pub(super) fn show(&self, ui: &mut Ui, notes: &Notes) -> Option<Go> {
        let mut go = None;
        let written = comments::written(notes.list).next().is_some();
        if !written && self.said.is_none() && self.asks.is_none() {
            return None;
        }
        let line = |ui: &mut Ui, text: &str, ink| {
            ui.add(egui::Label::new(label(text).color(ink)).truncate())
                .on_hover_text(text);
        };
        if written {
            let full = notes
                .full()
                .then_some("There is no room for more comments. Send these first.");
            let warnings = self.warnings.iter().map(String::as_str);
            for text in warnings.chain(full) {
                line(ui, text, colors().warn);
            }
            line(ui, &self.settings, colors().muted);
            go = self.row(ui, notes);
        }
        if let Some(Err(text)) = &self.said {
            line(ui, text, colors().warn);
        }
        let asks = self.asks.map(|p| format!("{} needs an answer.", p.name()));
        let sent = self.said.as_ref().and_then(|said| said.as_ref().ok());
        let ink = if asks.is_some() {
            colors().warn
        } else {
            colors().good
        };
        if let Some(text) = asks.as_ref().or(sent) {
            ui.horizontal(|ui| {
                if ui.button("Show chat").clicked() {
                    go = Some(Go::Chat);
                }
                line(ui, text, ink);
            });
        }
        ui.separator();
        go
    }

    fn row(&self, ui: &mut Ui, notes: &Notes) -> Option<Go> {
        let mut go = None;
        let row = vec2(ui.available_width(), 28.);
        let side = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(row, side, |ui| {
            let missing = self.missing.as_deref();
            let hint = format!(
                "{} with {}. In the message box these keys always add to the queue.",
                self.verb,
                shortcut("Enter")
            );
            let send = ui
                .add_enabled(missing.is_none(), primary(&self.button))
                .on_disabled_hover_text(missing.unwrap_or_default())
                .on_hover_text(hint);
            if send.clicked() {
                go = Some(Go::Send(self.to));
            }
            let hint =
                "Put them after the text in the message box. You choose there who gets them.";
            let draft = ui
                .add_enabled(!self.looking && self.count > 0, Button::new("Add to draft"))
                .on_hover_text(hint);
            if draft.clicked() {
                go = Some(Go::Draft);
            }
            let (icon, tint) = Icon::route(Route::Single(self.to));
            let font = FontId::proportional(13.);
            let name = self.to.name();
            let to = chrome::tinted(ui, Some((icon, tint)), name, colors().fg, true, font);
            let to = art::named(to, &format!("Send to {name}"));
            egui::Popup::menu(&to)
                .frame(chrome::menu_frame(ui.ctx()))
                .show(|ui| {
                    ui.set_width(190.);
                    ui.spacing_mut().item_spacing.y = 0.;
                    for p in BOTH {
                        if chrome::menu_choice(ui, p.name(), p == self.to).clicked() {
                            go = Some(Go::To(p));
                            ui.close();
                        }
                    }
                });
            if self.looking {
                Flick::busy(ui);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                go = comments::all(ui, notes, &self.folders).or(go.take());
            });
        });
        go
    }
}

/// The comments of a chat that can be sent.
fn sendable(s: &model::Session) -> impl Iterator<Item = &Comment> {
    comments::written(&s.comments).filter(|c| comments::within(&s.folders, c))
}

impl App {
    pub(super) fn offer(&self, ctx: &Context) -> Offer {
        let i = self.desk.active;
        let s = &self.desk.sessions[i];
        let own = |(chat, _): &&(String, Provider)| *chat == s.id;
        let to = self.outbox.to.as_ref().filter(own).map(|(_, p)| *p);
        let to = to.unwrap_or(s.order.route.provider());
        let order = self.desk.order_on(s, Route::Single(to));
        let count = sendable(s).count();
        let (verb, to_or_for) = if self.comments_wait(ctx, i) {
            ("Queue", "for")
        } else {
            ("Send", "to")
        };
        let mut button = format!("{verb} {}", model::count(count, "comment"));
        if let Some(peer) = sendable(s).find_map(|c| crate::coordination::invited(&c.text, to)) {
            button += &format!(" {to_or_for} {} and {}", to.name(), peer.name());
        }
        let looking = self.outbox.looking();
        let info = &self.setup.info[to as usize];
        let missing = if looking {
            Some("Looking at the files…".into())
        } else if count == 0 {
            Some("Their folder is not in this chat any more.".into())
        } else if info.exe.as_os_str().is_empty() || !info.signed_in {
            Some(format!("Set up {} under Providers first.", to.name()))
        } else {
            None
        };
        let mut warnings = vec![];
        if s.paused || (s.staged && self.comments_wait(ctx, i)) {
            let text = "The queue is on hold. The comments wait there until you continue it.";
            warnings.extend((!s.queue.is_empty()).then(|| text.to_owned()));
        }
        if self.shared_roots(i).next().is_some() {
            let text =
                "Another open chat has this folder too, so agents are told to only read there.";
            warnings.push(text.into());
        }
        let said = self.outbox.said.as_ref();
        let asking = self.session_jobs(i).find(|job| job.waiting_on_user());
        Offer {
            folders: s.folders.clone(),
            to,
            count,
            verb,
            button,
            missing,
            settings: order.describe(),
            warnings,
            said: said.filter(|(chat, _)| *chat == s.id).map(|s| s.1.clone()),
            looking: self.outbox.look.as_ref().is_some_and(|l| l.chat == s.id),
            asks: asking.map(|job| job.route.provider()),
        }
    }

    /// Whether comments would wait in the queue instead of starting a turn.
    fn comments_wait(&self, ctx: &Context, i: usize) -> bool {
        self.must_wait(i) || chat::edited(ctx, &self.desk.sessions[i])
    }

    pub(in crate::ui) fn comments(&mut self, ctx: &Context, go: Go) {
        let s = self.desk.session_mut();
        match go {
            Go::Jump(id) => self.show_comment(id),
            Go::Delete(id) => {
                s.comments.retain(|c| c.id != id);
                self.changed(ctx);
            }
            Go::Clear => {
                let folders = &s.folders;
                s.comments.retain(|c| comments::within(folders, c));
                self.changed(ctx);
            }
            Go::To(p) => self.outbox.to = Some((s.id.clone(), p)),
            Go::Send(to) => self.look(ctx, Some(to)),
            Go::Draft => self.look(ctx, None),
            Go::Chat => {
                self.leave_view();
            }
        }
    }

    /// Back to the message box, not to what had the focus before.
    fn leave_view(&mut self) {
        self.dialog = Dialog::None;
        self.review = None;
        self.dialog_return_focus = Some(egui::Id::new(("prompt", self.desk.active)));
        self.hide_chat = false;
    }

    fn look(&mut self, ctx: &Context, to: Option<Provider>) {
        let s = self.desk.session();
        let list: Vec<_> = sendable(s).cloned().collect();
        if list.is_empty() || self.outbox.looking() {
            return;
        }
        self.outbox.look = Some(Look {
            chat: s.id.clone(),
            to,
            ids: list.iter().map(|c| c.id).collect(),
        });
        self.outbox.said = None;
        self.background(ctx, move || {
            Message::Looked(review::look(&list).map_err(|e| format!("{e:#}")))
        });
    }

    pub(in crate::ui) fn looked(&mut self, ctx: &Context, result: Reply<Vec<Found>>) {
        let Some(look) = self.outbox.look.take() else {
            return;
        };
        let Some(i) = self.desk.sessions.iter().position(|s| s.id == look.chat) else {
            return;
        };
        let said = match result {
            Ok(found) => self
                .deliver(ctx, i, &look, &found)
                .map_err(|e| format!("{e:#}")),
            Err(e) => Err(format!("Nothing was sent. {e}")),
        };
        self.outbox.said = Some((look.chat, said));
        // Neither a sent comment nor the prompt may be there twice after a crash.
        self.save_soon(ctx);
    }

    fn deliver(&mut self, ctx: &Context, i: usize, look: &Look, found: &[Found]) -> Result<String> {
        let shown = self.desk.active == i && self.dialog == Dialog::Review;
        let mut news = vec![];
        let s = &mut self.desk.sessions[i];
        for c in &mut s.comments {
            let Some(found) = found.iter().find(|f| f.id == c.id) else {
                continue;
            };
            c.moved(found);
            if c.place == Place::Changed && !c.warned {
                news.push(c.id);
                // In the view they are marked now, so another press is enough.
                c.warned = shown;
            }
        }
        if let Some(first) = news.first() {
            if shown {
                self.show_comment(*first);
            }
            let what = model::count(news.len(), "comment");
            bail!("Nothing was sent. The lines of {what} have changed. Check, then send again.");
        }
        let ids = &look.ids;
        let s = &self.desk.sessions[i];
        let list: Vec<_> = s.comments.iter().filter(|c| ids.contains(&c.id)).collect();
        let folders = &s.folders;
        let name = |subject: &Subject| {
            let path = subject.root.join(&subject.file);
            editor::linked_name(&path, folders).unwrap_or_else(|_| path.display().to_string())
        };
        let mut text = review::message(&list, name);
        let what = model::count(list.len(), "comment");
        let said = if let Some(to) = look.to {
            let own = s.order.route.provider();
            if to != own {
                text = format!("@{} {text}", to.name());
            }
            let order = self.desk.order_on(s, Route::Single(to));
            let draft = model::Draft {
                text,
                ..Default::default()
            };
            let pending = Pending {
                draft: s.addressed_draft(draft, &order),
                order,
            };
            let wait = self.comments_wait(ctx, i);
            self.send(i, pending, wait)?;
            if wait {
                format!("{what} added to the queue for {}.", to.name())
            } else {
                format!("Sent {what} to {}.", to.name())
            }
        } else {
            text.push('\n');
            self.add_to_draft_of(ctx, i, &text);
            if shown {
                self.leave_view();
            }
            format!("{what} added to the message box.")
        };
        self.desk.sessions[i]
            .comments
            .retain(|c| !ids.contains(&c.id));
        Ok(said)
    }

    /// The line above the message box while comments wait to be sent.
    pub(in crate::ui) fn unsent(&self, ui: &mut Ui) -> Option<Go> {
        let s = self.desk.session();
        comments::written(&s.comments).next()?;
        let mut text = format!("{} not sent", comments::total(&s.comments));
        if let Some((chat, Err(why))) = &self.outbox.said
            && *chat == s.id
        {
            text = format!("{text}. {why}");
        }
        let first = sendable(s).next();
        let line = ui.horizontal(|ui| {
            let button = if first.is_some() {
                ui.button("Show comments")
            } else {
                let hint = "Their folder is not in this chat any more.";
                ui.button("Delete comments").on_hover_text(hint)
            };
            ui.add(egui::Label::new(label(&text)).truncate())
                .on_hover_text(text);
            let go = first.map_or(Go::Clear, |c| Go::Jump(c.id));
            button.clicked().then_some(go)
        });
        line.inner
    }
}
