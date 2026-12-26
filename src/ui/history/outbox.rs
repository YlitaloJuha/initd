//! Sending all comments of a chat to an agent.
use super::comments::{self, Notes};
use super::*;
use crate::review::{self, Comment, Found, Place, Subject};

/// Who gets the comments.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::ui) struct To {
    first: Provider,
    /// The other one looks at the result in a turn of its own.
    check: bool,
}

impl To {
    fn all() -> [Self; 4] {
        let to = |first, check| Self { first, check };
        let [a, b] = BOTH;
        [to(a, false), to(b, false), to(a, true), to(b, true)]
    }
    fn name(self) -> String {
        let name = self.first.name();
        if self.check {
            format!("{name}, then {} checks", model::other(self.first).name())
        } else {
            name.into()
        }
    }
}

/// What can be done with the comments.
pub(in crate::ui) enum Go {
    Jump(u64),
    Delete(u64),
    /// Those on a folder or repository that is not open in the chat any more.
    Clear,
    /// Who gets them from now on.
    To(To),
    Send(To),
    /// Into the message box instead.
    Draft,
    Chat,
}

/// The files are looked at once more in the background before anything is sent.
struct Look {
    /// The chat it was started in, which can be behind another one by then.
    chat: String,
    /// Nobody when the comments go into the message box.
    to: Option<To>,
    ids: Vec<u64>,
}

#[derive(Default)]
pub(in crate::ui) struct Outbox {
    /// Chosen for a chat, by its ID, instead of its own provider.
    to: HashMap<String, To>,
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
    pub(in crate::ui) fn opened(&mut self) {
        self.said.take_if(|(_, said)| said.is_ok());
    }
}

/// Everything around the comments in a diff, worked out before it is drawn.
pub(super) struct Offer {
    folders: Vec<PathBuf>,
    to: To,
    /// Every choice, with the reason when it is off.
    choices: Vec<(To, Option<String>)>,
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
            let (icon, tint) = Icon::route(Route::Single(self.to.first));
            let font = FontId::proportional(13.);
            let name = &self.to.name();
            let to = chrome::tinted(ui, Some((icon, tint)), name, colors().fg, true, font);
            let to = art::named(to, &format!("Send to {name}"));
            egui::Popup::menu(&to)
                .frame(chrome::menu_frame(ui.ctx()))
                .show(|ui| {
                    ui.set_width(220.);
                    ui.spacing_mut().item_spacing.y = 0.;
                    for (to, missing) in &self.choices {
                        let choice = ui.add_enabled_ui(missing.is_none(), |ui| {
                            chrome::menu_choice(ui, &to.name(), *to == self.to)
                        });
                        let why = missing.as_deref().unwrap_or_default();
                        if choice.inner.on_disabled_hover_text(why).clicked() {
                            go = Some(Go::To(*to));
                            ui.close();
                        }
                    }
                });
            if self.looking {
                dots::named(ui, Sign::Load, "Looking at the files");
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
        let to = self.outbox.to.get(&s.id).copied();
        let to = to.unwrap_or(To {
            first: s.order.route.provider(),
            check: false,
        });
        let mut settings = self.desk.order_on(s, Route::Single(to.first)).describe();
        if to.check {
            let by = Route::Single(model::other(to.first));
            settings += &format!("   then   {}", self.desk.order_on(s, by).describe());
        }
        let count = sendable(s).count();
        let (verb, to_or_for) = if self.comments_wait(ctx, i) {
            ("Queue", "for")
        } else {
            ("Send", "to")
        };
        let mut button = format!("{verb} {}", model::count(count, "comment"));
        let first = to.first;
        // Each comment follows a code block of its own, so none hides a name in the next.
        let peer = sendable(s).find_map(|c| crate::coordination::invited(&c.text, first));
        if let Some(peer) = peer.filter(|_| !to.check) {
            button += &format!(" {to_or_for} {} and {}", first.name(), peer.name());
        }
        let looking = self.outbox.looking();
        let missing = if looking {
            Some("Looking at the files…".into())
        } else if count == 0 {
            Some("Their folder is not in this chat any more.".into())
        } else {
            self.cannot_get(s, to)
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
            choices: To::all()
                .map(|to| (to, to.check.then(|| self.cannot_get(s, to)).flatten()))
                .into(),
            count,
            verb,
            button,
            missing,
            settings,
            warnings,
            said: said.filter(|(chat, _)| *chat == s.id).map(|s| s.1.clone()),
            looking: self.outbox.look.as_ref().is_some_and(|l| l.chat == s.id),
            asks: asking.map(|job| job.route.provider()),
        }
    }

    /// Why comments cannot go there now.
    fn cannot_get(&self, s: &model::Session, to: To) -> Option<String> {
        let who = [to.first, model::other(to.first)];
        let who = &who[..1 + usize::from(to.check)];
        let missing = who.iter().find(|p| {
            let info = &self.setup.info[**p as usize];
            info.exe.as_os_str().is_empty() || !info.signed_in
        });
        if let Some(p) = missing {
            return Some(format!("Set up {} under Providers first.", p.name()));
        }
        let free = |p: &Provider| self.desk.order_on(s, Route::Single(*p)).freehand();
        // The check reads the answer of the other one, which FreeHand keeps apart.
        (to.check && who.iter().any(free)).then(|| "Turn off FreeHand for both providers.".into())
    }

    /// Whether comments would wait in the queue instead of starting a turn.
    fn comments_wait(&self, ctx: &Context, i: usize) -> bool {
        self.must_wait(i) || chat::edited(ctx, &self.desk.sessions[i])
    }

    pub(in crate::ui) fn comments(&mut self, ctx: &Context, go: Go) {
        let s = self.desk.session_mut();
        match go {
            Go::Jump(id) => self.show_comment(ctx, id),
            Go::Delete(id) => {
                s.comments.retain(|c| c.id != id);
                self.changed(ctx);
            }
            Go::Clear => {
                let keep = s.comments.clone();
                let keep = keep.into_iter().filter(|c| self.reachable(c)).collect();
                self.desk.session_mut().comments = keep;
                self.changed(ctx);
            }
            Go::To(p) => {
                self.outbox.to.insert(s.id.clone(), p);
            }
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
        self.past = None;
        self.commit = None;
        self.dialog_return_focus = Some(egui::Id::new(("prompt", self.desk.active)));
        self.hide_chat = false;
    }

    fn look(&mut self, ctx: &Context, to: Option<To>) {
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
            let (found, failed) = review::look(&list);
            Message::Looked(found, failed)
        });
    }

    pub(in crate::ui) fn looked(&mut self, ctx: &Context, found: &[Found], failed: &[String]) {
        let Some(look) = self.outbox.look.take() else {
            return;
        };
        let Some(i) = self.desk.sessions.iter().position(|s| s.id == look.chat) else {
            return;
        };
        let said = self.deliver(ctx, i, &look, found, failed);
        let said = said.map_err(|e| format!("{e:#}"));
        self.outbox.said = Some((look.chat, said));
        // Neither a sent comment nor the prompt may be there twice after a crash.
        self.save_soon(ctx);
    }

    fn deliver(
        &mut self,
        ctx: &Context,
        i: usize,
        look: &Look,
        found: &[Found],
        failed: &[String],
    ) -> Result<String> {
        let views = [Dialog::Review, Dialog::Reply, Dialog::Commit];
        let shown = self.desk.active == i && views.contains(&self.dialog);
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
        if !news.is_empty() {
            // One on a repository that cannot be opened stays in the list of comments.
            let list = &self.desk.sessions[i].comments;
            let mut changed = list.iter().filter(|c| news.contains(&c.id));
            let first = changed.find(|c| self.reachable(c)).map(|c| c.id);
            if let Some(first) = first.filter(|_| shown) {
                self.show_comment(ctx, first);
            }
            let what = model::count(news.len(), "comment");
            let why = if failed.is_empty() {
                format!("The lines of {what} have changed or cannot be found for certain.")
            } else {
                format!(
                    "The lines of {what} have changed or could not be compared. {}.",
                    failed.join(". ")
                )
            };
            bail!("Nothing was sent. {why} Check, then send again.");
        }
        let s = &self.desk.sessions[i];
        let list = sendable(s).filter(|c| look.ids.contains(&c.id));
        let list: Vec<_> = list.collect();
        ensure!(!list.is_empty(), "Nothing was sent. The comments are gone.");
        let ids: Vec<_> = list.iter().map(|c| c.id).collect();
        let folders = &s.folders;
        let name = |subject: &Subject| {
            let path = subject.root.join(&subject.file);
            editor::linked_name(&path, folders).unwrap_or_else(|_| path.display().to_string())
        };
        let mut text = review::message(&list, name);
        let what = model::count(list.len(), "comment");
        let said = if let Some(to) = look.to {
            let To { first, check } = to;
            if first != s.order.route.provider() {
                text = format!("@{} {text}", first.name());
            }
            let pending = |text, to| {
                let order = self.desk.order_on(s, Route::Single(to));
                let draft = model::Draft {
                    text,
                    ..Default::default()
                };
                let draft = s.addressed_draft(draft, &order);
                Pending { order, draft }
            };
            let mut sent = pending(text, first);
            let by = model::other(first);
            let check = check.then(|| {
                let mut check = pending(review::check(&list, name, first, by), by);
                check.draft.check = true;
                // Both get every comment, so a name in one invites nobody.
                check.draft.peer = None;
                sent.draft.peer = None;
                check
            });
            let then = if check.is_some() {
                format!(" {} checks afterwards.", by.name())
            } else {
                String::new()
            };
            let wait = self.comments_wait(ctx, i);
            self.send(i, sent, check, wait)?;
            if wait {
                format!("{what} added to the queue for {}.{then}", first.name())
            } else {
                format!("Sent {what} to {}.{then}", first.name())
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

    /// Whether the open chat can still show the lines of a comment.
    fn reachable(&self, c: &Comment) -> bool {
        let known = |ex: &Explorer| {
            ex.loading || ex.workspace.repos.iter().any(|r| r.root == c.subject.root)
        };
        let ex = self.explorer.get(&self.desk.active);
        comments::within(&self.desk.session().folders, c)
            && (c.subject.past().is_some() || ex.is_none_or(known))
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
        let first = comments::written(&s.comments).find(|c| self.reachable(c));
        let line = ui.horizontal(|ui| {
            let button = if first.is_some() {
                ui.button("Show comments")
            } else {
                let hint = "Their folder or repository is not open in this chat any more.";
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
