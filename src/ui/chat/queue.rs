//! Queued prompts keep their route, settings, images and position. Only the
//! text is editable. Until Save the original is still what goes to disk.
use super::*;
use model::Session;
use motion::reorder::{self, Axis, Reorder};

#[derive(Clone)]
struct Edit {
    index: usize,
    count: usize,
    original: Pending,
    text: String,
    focus: bool,
}

fn id(s: &Session) -> egui::Id {
    egui::Id::new(("edit queued prompt", &s.id))
}

fn editable(p: &Pending) -> bool {
    !p.order.compact
        && !p.order.clear
        && (!p.draft.text.trim_start().starts_with('/')
            || model::command(&p.draft.text, p.order.route) == Command::Prompt)
}

impl Edit {
    fn new(s: &Session, index: usize) -> Option<Self> {
        let p = s.queue.get(index)?;
        if !editable(p) {
            return None;
        }
        Some(Self {
            index,
            count: s.queue.len(),
            original: p.clone(),
            text: p.draft.text.clone(),
            focus: true,
        })
    }

    fn target(&self, s: &Session) -> Result<usize, &'static str> {
        // Dispatch and row actions wait while editing. A rejected foreground
        // prompt can be restored at the front and Ctrl+Enter can append at
        // the back. Never guess which of two identical prompts to replace.
        let conflict = "Queue changed. Cancel and select the prompt again.";
        let extra = s.queue.len().checked_sub(self.count).ok_or(conflict)?;
        let mut matches =
            (self.index..=self.index + extra).filter(|&n| s.queue[n] == self.original);
        let index = matches.next().ok_or(conflict)?;
        if matches.next().is_some() {
            return Err(conflict);
        }
        if self.text.trim().is_empty() && self.original.draft.images.is_empty() {
            return Err("Enter a prompt or remove it from the queue.");
        }
        if crate::coordination::invited(&self.text, self.original.order.primary())
            != crate::coordination::invited(
                &self.original.draft.text,
                self.original.order.primary(),
            )
            || model::addressed(&self.text).map(|(p, _)| p)
                != model::addressed(&self.original.draft.text).map(|(p, _)| p)
            || model::addressed(&self.text).is_some_and(|(_, question)| question.is_empty())
        {
            return Err("Choose a different recipient in the main composer.");
        }
        if model::command(&self.text, self.original.order.route) != Command::Prompt
            || (!self.original.draft.markdown.is_empty() && self.text.trim_start().starts_with('/'))
        {
            return Err("Use the main composer for commands.");
        }
        Ok(index)
    }
}

/// Whether keys and pasted text go to the queued prompt being edited.
pub(crate) fn queue_focused(ctx: &Context, s: &Session) -> bool {
    ctx.memory(|m| m.has_focus(id(s).with("text")))
}

// Called only when dispatch is about to advance. A turn finishing during
// an edit must not release the original behind the editor, even in a hidden
// tab. A regular pause is visible in Sessions and needs an explicit Resume.
pub(crate) fn editing_queue(ctx: &Context, s: &mut Session) -> bool {
    let editing = !s.queue.is_empty() && edited(ctx, s);
    s.paused |= editing;
    editing
}

/// Whether a waiting prompt is being edited, which holds the queue.
pub(crate) fn edited(ctx: &Context, s: &Session) -> bool {
    ctx.data(|d| d.get_temp::<Option<Edit>>(id(s)).is_some())
}

fn attached(draft: &Draft) -> String {
    let mut text = String::new();
    if !draft.images.is_empty() {
        text = model::count(draft.images.len(), "image");
    }
    if !draft.markdown.is_empty() {
        text.push_str(if text.is_empty() { "" } else { " · " });
        text.push_str("MarkItDown");
    }
    text
}

enum Action {
    Edit(usize),
    Remove(usize),
    Steer(usize),
    Send(usize),
    Move(usize, usize),
}

/// The tray behind the top edge of the message box.
fn tray() -> Frame {
    Frame::new()
        .outer_margin(egui::Margin::symmetric(14, 0))
        .inner_margin(egui::Margin::symmetric(6, 5))
        .corner_radius(egui::CornerRadius {
            nw: 12,
            ne: 12,
            ..Default::default()
        })
        .fill(colors().surface)
        .stroke(Stroke::new(1_f32, colors().edge))
}

fn grip(p: &egui::Painter, center: egui::Pos2, ink: Color32) {
    for (x, y) in [-2., 2.]
        .into_iter()
        .flat_map(|x| [-4., 0., 4.].map(|y| (x, y)))
    {
        p.circle_filled(center + vec2(x, y), 1.1, ink);
    }
}

fn rows(ui: &mut Ui, s: &Session, size: f32, job: Option<&Job>) -> Option<Action> {
    let mut action = None;
    let height = (size * 2.2).max(32.).round();
    let count = s.queue.len();
    let held = s.paused || s.staged;
    let fits = if ui.ctx().content_rect().height() < 640. {
        3
    } else {
        5
    };
    // Half a row shows that more prompts follow.
    let peek = if count > fits { 0.5 } else { 0. };
    ScrollArea::vertical()
        .id_salt(("queue", &s.id))
        .max_height((fits as f32 + peek) * height)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            let (list, width) = (egui::Id::new(("queue", &s.id)), ui.available_width());
            let space = vec2(width, count as f32 * height);
            let (all, _) = ui.allocate_exact_size(space, egui::Sense::hover());
            // A grip stays with its prompt while others come and go. Which of two
            // with the same text is which is only sure while nothing changes.
            let grip_id = |i: usize, p: &Pending| {
                let text = &p.draft.text;
                let twin = s.queue.iter().filter(|q| q.draft.text == *text).count() > 1;
                list.with((text, twin.then_some((i, count))))
            };
            let grips: Vec<_> = (s.queue.iter().enumerate())
                .map(|(i, p)| grip_id(i, p))
                .collect();
            let order = Reorder::new(
                ui,
                list,
                reorder::Layout {
                    axis: Axis::Down,
                    start: all.top(),
                    step: height,
                    area: ui.clip_rect(),
                },
                &grips,
                |from, to| s.steps(from, to),
            );
            if let Some((from, to)) = order.dropped() {
                action = Some(Action::Move(from, to));
            }
            for i in order.rows() {
                let p = &s.queue[i];
                let r = egui::Rect::from_min_size(all.min, vec2(width, height))
                    .translate(vec2(0., i as f32 * height) + order.shift(i));
                let key = list.with((i, count, &p.draft.text));
                let editable = editable(p);
                let mut target = r;
                let handle = (count > 1).then(|| {
                    let area = r.with_max_x(r.left() + 20.);
                    target.min.x = area.right();
                    let grip = reorder::grip(ui, area, grips[i]);
                    art::named(grip, "Drag to reorder · or press ↑ and ↓")
                        .on_hover_cursor(order.cursor(i, egui::CursorIcon::Grab))
                });
                let x = chrome::close_rect(r);
                let dismiss = ui.interact(x, key.with("remove"), egui::Sense::click());
                target.max.x = x.left() - 3.;
                // A held prompt can be sent, and one behind a turn can steer it.
                let act = match job.filter(|_| editable) {
                    _ if held && width < 370. => Some(("Send", 50., Ok(()))),
                    _ if held => Some(("Send now", 74., Ok(()))),
                    Some(job) => Some(("Steer", 52., job.steer_input(s, Some(i)).map(drop))),
                    None => None,
                }
                .map(|(caption, width, ready)| {
                    let middle = target.right_center() - vec2(width / 2. + 2., 0.);
                    let button = egui::Rect::from_center_size(middle, vec2(width, 23.));
                    target.max.x = button.left() - 5.;
                    (caption, ready, button)
                });
                let sense = if editable {
                    egui::Sense::click()
                } else {
                    egui::Sense::hover()
                };
                let row = ui.interact(target, key, sense);
                let text = if p.order.compact {
                    "/compact".to_owned()
                } else {
                    p.draft
                        .text
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                let dragged = order.held(i);
                if ui.is_rect_visible(r) {
                    let paint = ui.painter();
                    let hot = editable && (row.hovered() || row.has_focus());
                    order.ground(ui, i, r, colors().surface);
                    if dragged {
                        paint.rect_filled(r, 6., colors().select);
                    } else if editable {
                        choice_background(ui, r, &row, false, Color32::TRANSPARENT);
                    }
                    let mut at = target.left_center() + vec2(12., 0.);
                    if let Some(handle) = &handle {
                        let center = handle.rect.center();
                        let lit = dragged || handle.hovered() || handle.has_focus();
                        grip(paint, center, if lit { colors().fg } else { colors().faint });
                        if handle.has_focus() {
                            let edge = Stroke::new(1.5_f32, colors().accent);
                            let inside = egui::StrokeKind::Inside;
                            paint.rect_stroke(handle.rect.shrink2(vec2(2., 5.)), 4., edge, inside);
                        }
                        at.x -= 3.;
                    }
                    let peer = p.draft.peer.as_ref().map(|(q, _)| *q);
                    for who in [p.order.route.provider()].into_iter().chain(peer) {
                        let (icon, tint) = Icon::route(Route::Single(who));
                        icon.draw(paint, at, 14., tint);
                        at.x += 18.;
                    }
                    let mut space = target.with_min_x(at.x - 5.).shrink2(vec2(2., 0.));
                    if hot {
                        space.max.x -= 20.;
                        let at = target.right_center() - vec2(11., 0.);
                        Icon::Pencil.draw(paint, at, 13., colors().muted);
                    }
                    let files = attached(&p.draft);
                    if !files.is_empty() {
                        let font = FontId::proportional(12.);
                        let files = paint.layout_no_wrap(files, font, colors().muted);
                        space.max.x -= files.size().x + 8.;
                        let at = space.right_center() + vec2(8., -0.5 * files.size().y);
                        paint.galley(at, files, colors().muted);
                    }
                    chrome::line(paint, space, &text, FontId::proportional(size), colors().fg);
                    chrome::close_mark(paint, &dismiss, colors().muted);
                }
                if let Some((caption, ready, button)) = act {
                    let mut controls = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt(key.with((caption, ready.is_ok())))
                            .max_rect(button),
                    );
                    let font = FontId::proportional(12.5);
                    let hint = if held {
                        "Send this now. The other prompts follow in order."
                    } else {
                        "Send this text to the running turn with its current settings and remove it from the queue. No extra macro."
                    };
                    // The next prompt comes up into this place, and may then steer the turn.
                    let late = theme::repeated_on_another(ui, list.with(("act", i)), (key, held), 0.);
                    if controls
                        .add_enabled_ui(ready.is_ok(), |ui| {
                            chrome::tinted(ui, None, caption, colors().fg, false, font)
                        })
                        .inner
                        .on_disabled_hover_text(ready.err().unwrap_or_default())
                        .on_hover_text(hint)
                        .clicked()
                        && !late
                    {
                        action = Some(if held {
                            Action::Send(i)
                        } else {
                            Action::Steer(i)
                        });
                    }
                }
                if let Some(handle) = handle
                    && handle.has_focus()
                {
                        let arrows = egui::EventFilter {
                            vertical_arrows: true,
                            ..Default::default()
                        };
                        ui.memory_mut(|m| m.set_focus_lock_filter(handle.id, arrows));
                        for (key, to) in [
                            (Key::ArrowUp, i.checked_sub(1)),
                            (Key::ArrowDown, Some(i + 1).filter(|&n| n < count)),
                        ] {
                            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key))
                                && let Some(to) = to
                            {
                                action = Some(Action::Move(i, to));
                                order.glide(ui.ctx(), s.steps(i, to).0);
                                let next = grip_id(s.landing(i, to), p);
                                ui.memory_mut(|m| m.request_focus(next));
                            }
                        }
                }
                let details = format!("{}\n\n{}", p.order.describe(), chrome::short(&text, 600));
                if editable {
                    let hint = if i + 1 == count {
                        if cfg!(target_os = "macos") {
                            "Edit queued prompt · Option+↑"
                        } else {
                            "Edit queued prompt · Alt+↑"
                        }
                    } else {
                        "Edit queued prompt"
                    };
                    if art::named(row, &format!("{hint}\n{details}")).clicked() {
                        action = Some(Action::Edit(i));
                    }
                } else {
                    row.on_hover_text(details);
                }
                // The second click of a double-click lands on the row above, which came down.
                if art::named(dismiss, "Remove from queue").clicked() && !theme::repeated(ui) {
                    action = Some(Action::Remove(i));
                }
            }
        });
    action
}

enum Exit {
    Save(usize),
    Cancel,
}

fn editor(ui: &mut Ui, s: &Session, edit: &mut Edit, size: f32, keys: bool) -> Option<Exit> {
    let field = id(s).with("text");
    let mut save = false;
    let mut cancel = false;
    // Escape clears egui focus at the start of the frame.
    if keys && ui.memory(|m| m.has_focus(field) || m.had_focus_last_frame(field)) {
        ui.input_mut(|i| {
            cancel = i.consume_key(egui::Modifiers::NONE, Key::Escape);
            save = enter(i, egui::Modifiers::CTRL) || enter(i, egui::Modifiers::COMMAND);
        });
    }
    let p = &edit.original;
    let name = p.order.route.name();
    let files = Some(attached(&p.draft)).filter(|s| !s.is_empty());
    let title = [Some(format!("Editing queued prompt · {name}")), files];
    let title = title.into_iter().flatten().collect::<Vec<_>>().join(" · ");
    tray()
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(label(title)).truncate())
                .on_hover_text(edit.original.order.describe());
            if edit.focus {
                // A different queued prompt must not inherit the previous
                // edit's selection, cursor or undo history.
                TextEdit::store_state(ui.ctx(), field, Default::default());
            }
            let response = draft_field(ui, &mut edit.text, field, size, "Queued prompt…", 4);
            art::field_name(&response, "Queued prompt");
            if edit.focus {
                response.request_focus();
                edit.focus = false;
            }
            let target = edit.target(s);
            if let Err(message) = target {
                ui.add(egui::Label::new(label(message).color(colors().warn)).wrap());
            }
            ui.horizontal(|ui| {
                save |= ui
                    .add_enabled(target.is_ok(), primary("Save"))
                    .tip(format!("Save queued prompt · {}", shortcut("Enter")))
                    .clicked();
                cancel |= ui.button("Cancel").tip("Cancel edit · Esc").clicked();
                let hold = if s.paused {
                    "On hold · resume after editing"
                } else if s.staged {
                    "Waiting until you send it"
                } else {
                    "Queue will wait if the turn finishes"
                };
                ui.add(egui::Label::new(label(hold)).truncate())
                    .on_hover_text(hold);
            });
            if cancel {
                Some(Exit::Cancel)
            } else if save {
                target.ok().map(Exit::Save)
            } else {
                None
            }
        })
        .inner
}

/// What else keeps a queue or this chat's automations from running.
#[derive(Default)]
pub(super) struct Hold {
    pub background: bool,
    /// A commit or push that runs in the chat's folders.
    pub git: Option<&'static str>,
    pub undo: bool,
    pub automations: bool,
}

#[derive(Default)]
pub(super) struct Outcome {
    pub changed: bool,
    pub editing: bool,
    pub steer: Option<usize>,
}

pub(super) fn show(
    ui: &mut Ui,
    s: &mut Session,
    prompt: egui::Id,
    size: f32,
    keys: bool,
    job: Option<&Job>,
    hold: Hold,
) -> Outcome {
    let mut steer = None;
    let key = id(s);
    let mut editing = ui
        .data_mut(|d| d.remove_temp::<Option<Edit>>(key))
        .flatten();
    let mut changed = false;
    if editing.is_none()
        && !s.queue.is_empty()
        && keys
        && ui.memory(|m| m.has_focus(prompt))
        && ui.input(|i| i.modifiers.alt && i.key_pressed(Key::ArrowUp))
        && (s.draft.text.is_empty()
            || TextEdit::load_state(ui.ctx(), prompt)
                .and_then(|state| state.cursor.char_range())
                .is_some_and(|r| r.is_empty() && r.primary.index == 0))
        && let Some(edit) = (0..s.queue.len()).rev().find_map(|i| Edit::new(s, i))
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, Key::ArrowUp))
    {
        editing = Some(edit);
    }
    if let Some(edit) = &mut editing {
        if let Some(exit) = editor(ui, s, edit, size, keys) {
            if let Exit::Save(index) = exit {
                // Draft::inputs resolves references against the visible text
                // at dispatch. Removing a mention drops it from the inputs,
                // and retyping the exact mention restores its original path.
                let draft = &mut s.queue[index].draft;
                draft.text = std::mem::take(&mut edit.text);
                let paths = draft.documents();
                draft.markdown.retain(|(path, _)| paths.contains(path));
                changed = true;
            }
            editing = None;
            ui.memory_mut(|m| m.request_focus(prompt));
            ui.ctx().request_repaint();
        }
    } else if !s.queue.is_empty() || (s.paused && hold.automations) {
        let empty = s.queue.is_empty();
        let state = match (empty, s.paused) {
            (true, _) => "Automations paused",
            (_, true) => "Queue paused",
            _ if s.staged || !hold.background => "",
            _ if hold.git == Some("commit") => "Waiting for the commit",
            _ if hold.git == Some("move") => "Waiting for the files to move",
            _ if hold.git.is_some() => "Waiting for the push",
            _ if hold.undo => "Waiting for files to be put back",
            _ => "Waiting for background work",
        };
        let now = jiff::Timestamp::now().as_second();
        let reset = s
            .reset
            .filter(|at| !empty && s.paused && (s.armed || *at > now))
            .and_then(model::at_time);
        let action = tray().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 3.;
            if !state.is_empty() {
                ui.horizontal(|ui| {
                    ui.add_space(6.);
                    let ink = if s.paused {
                        colors().warn
                    } else {
                        colors().muted
                    };
                    if let Some(time) = reset {
                        if s.armed {
                            ui.label(label(format!("Queue resumes {time}")))
                                .on_hover_text("Keep initd open. The prompts then run in order.");
                            s.armed = !ui.button("Cancel").clicked();
                        } else {
                            ui.label(label(state).color(ink));
                            s.armed = ui
                                .button(format!("Resume {time}"))
                                .tip("Run the waiting prompts once the limit resets")
                                .clicked();
                        }
                        return;
                    }
                    ui.label(label(state).color(ink));
                    let hint = "Let the automations of this chat run again";
                    if empty && ui.button("Resume").tip(hint).clicked() {
                        s.release();
                        changed = true;
                    }
                });
            }
            if empty { None } else { rows(ui, s, size, job) }
        });
        match action.inner {
            Some(Action::Steer(index)) => steer = Some(index),
            Some(Action::Remove(index)) => {
                s.unqueue(index);
                if s.queue.is_empty() {
                    s.staged = false;
                }
                s.armed = false;
                changed = true;
            }
            Some(Action::Send(index)) => {
                s.reorder(index, 0);
                s.release();
                changed = true;
            }
            Some(Action::Move(from, to)) => {
                s.reorder(from, to);
                changed = true;
            }
            Some(Action::Edit(index)) => {
                editing = Edit::new(s, index);
                ui.ctx().request_repaint();
            }
            None => {}
        }
    } else {
        return Outcome::default();
    }
    // The message box covers the lower edge.
    ui.add_space(-ui.spacing().item_spacing.y - 1.);
    let active = editing.is_some();
    s.armed &= !active;
    if active {
        ui.data_mut(|d| d.insert_temp(key, editing));
    }
    Outcome {
        changed,
        editing: active,
        steer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers};

    fn example() -> Session {
        let mut s = Session::new(vec![], Route::Single(Provider::Claude));
        s.draft.text = "My separate draft".into();
        let mut order = model::Order::new(Route::Single(Provider::Codex));
        order.profiles[1].steering = "Keep the original macro.".into();
        order.profiles[1].effort = "high".into();
        s.queue.push_back(Pending {
            order,
            draft: Draft {
                text: "Check `cart.rs`".into(),
                images: vec!["image.png".into()],
                references: vec![("`cart.rs`".into(), "cart.rs".into())],
                ..Default::default()
            },
        });
        s
    }

    #[test]
    fn preserves_queued_commands_and_rejects_an_ambiguous_retry() {
        let mut s = example();
        let mut edit = Edit::new(&s, 0).unwrap();
        let mut cmd = s.queue[0].clone();
        cmd.order.clear = true;
        cmd.draft = Draft {
            text: "/clear".into(),
            ..Default::default()
        };
        s.queue.push_front(cmd);
        assert!(Edit::new(&s, 0).is_none());
        assert_eq!(edit.target(&s), Ok(1));
        for command in ["/clear", "/new", "/compact", "/permissions"] {
            edit.text = command.into();
            assert_eq!(
                edit.target(&s),
                Err("Use the main composer for commands."),
                "{command}"
            );
        }
        edit.text = "Correction".into();
        s.queue.push_back(edit.original.clone());
        assert_eq!(
            edit.target(&s),
            Err("Queue changed. Cancel and select the prompt again.")
        );
        assert_eq!(s.queue[1], edit.original);
    }

    #[test]
    fn a_text_only_prompt_can_change_but_not_vanish_or_reach_someone_else() {
        let mut s = example();
        s.queue[0].draft.images.clear();
        let mut edit = Edit::new(&s, 0).unwrap();
        edit.text = "Correction".into();
        assert_eq!(edit.target(&s), Ok(0));
        edit.text = " \n".into();
        assert_eq!(
            edit.target(&s),
            Err("Enter a prompt or remove it from the queue.")
        );
        for text in ["@Claude Correction", "Correction with @Claude"] {
            edit.text = text.into();
            assert_eq!(
                edit.target(&s),
                Err("Choose a different recipient in the main composer."),
                "{text}"
            );
        }
    }

    #[test]
    fn edit_shortcut_preserves_settings_attachments_draft_and_queue_hold() {
        let ctx = Context::default();
        configure(&ctx);
        let prompt = egui::Id::new("prompt");
        let key = |key, modifiers| Event::Key {
            key,
            modifiers,
            pressed: true,
            repeat: false,
            physical_key: None,
        };
        let frame = |s: &mut Session, events: Vec<Event>, modifiers| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(312., 460.),
                )),
                events,
                modifiers,
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    show(ui, s, prompt, 15., true, None, Hold::default());
                    draft_field(ui, &mut s.draft.text, prompt, 15., "", 5);
                    assert!(ui.min_rect().right() <= ui.clip_rect().right() + 1.);
                });
            });
        };
        let mut s = example();
        let queued = &mut s.queue[0].draft;
        queued.add_reference("@totals.csv".into(), "totals.csv".into());
        queued
            .markdown
            .push(("totals.csv".into(), "Original totals".into()));
        let mut expected = s.queue[0].clone();
        let draft = s.draft.clone();
        // Alt+Up from a caret position in the main draft.
        let up = |s: &mut Session, at: usize| {
            ctx.memory_mut(|m| m.request_focus(prompt));
            let mut cursor = TextEdit::load_state(&ctx, prompt).unwrap();
            let caret = egui::text::CCursorRange::one(egui::text::CCursor::new(at));
            cursor.cursor.set_char_range(Some(caret));
            TextEdit::store_state(&ctx, prompt, cursor);
            frame(s, vec![key(Key::ArrowUp, Modifiers::ALT)], Modifiers::ALT);
        };
        let open = |s: &mut Session| {
            up(s, 0);
            assert!(ctx.memory(|m| m.has_focus(id(s).with("text"))));
        };
        frame(&mut s, vec![], Modifiers::NONE);
        // Inside the draft the key belongs to the text.
        up(&mut s, 5);
        assert!(!editing_queue(&ctx, &mut s));
        open(&mut s);
        // Escape in the main draft is not meant for the open edit.
        ctx.memory_mut(|m| m.request_focus(prompt));
        frame(&mut s, vec![], Modifiers::NONE);
        let escape = vec![key(Key::Escape, Modifiers::NONE)];
        frame(&mut s, escape, Modifiers::NONE);
        assert!(ctx.data(|d| d.get_temp::<Option<Edit>>(id(&s)).is_some()));
        ctx.memory_mut(|m| m.request_focus(id(&s).with("text")));
        frame(&mut s, vec![Event::Text(" first".into())], Modifiers::NONE);
        frame(
            &mut s,
            vec![key(Key::Escape, Modifiers::NONE)],
            Modifiers::NONE,
        );
        assert!(!editing_queue(&ctx, &mut s));
        assert_eq!(s.queue[0], expected);
        assert_eq!(s.draft, draft);

        open(&mut s);
        frame(&mut s, vec![Event::Text(" again".into())], Modifiers::NONE);
        assert_eq!(s.queue[0], expected);
        // Shift is part of the key, also if it is up again when the frame begins.
        let other = key(Key::Enter, Modifiers::CTRL | Modifiers::SHIFT);
        frame(&mut s, vec![other], Modifiers::CTRL);
        assert!(editing_queue(&ctx, &mut s) && s.take_turn().is_none());
        frame(
            &mut s,
            vec![key(Key::Enter, Modifiers::CTRL)],
            Modifiers::CTRL,
        );
        expected.draft.text.push_str(" again");
        assert_eq!(s.queue.len(), 1);
        assert_eq!(s.queue[0], expected);
        assert_eq!(s.draft, draft);
        assert!(s.paused && !editing_queue(&ctx, &mut s));

        for text in ["Check the totals", "Check `cart.rs`"] {
            open(&mut s);
            frame(
                &mut s,
                vec![key(Key::A, Modifiers::COMMAND), Event::Text(text.into())],
                Modifiers::COMMAND,
            );
            frame(
                &mut s,
                vec![key(Key::Enter, Modifiers::COMMAND)],
                Modifiers::COMMAND,
            );
            let mut files = expected.draft.images.clone();
            if text.contains("`cart.rs`") {
                files.push("cart.rs".into());
            }
            assert_eq!(s.queue[0].draft.text, text);
            assert_eq!(s.queue[0].draft.inputs(), files);
            assert!(s.queue[0].draft.markdown.is_empty());
            assert_eq!(s.draft, draft);
        }
    }
}
