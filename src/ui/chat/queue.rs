//! Queued prompts keep their route, settings, images and position. Only the
//! text is editable. Until Save the original is still what goes to disk.
use super::*;
use model::Session;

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
            != self.original.draft.peer.as_ref().map(|(p, _)| *p)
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
    if !s.queue.is_empty() && ctx.data(|d| d.get_temp::<Option<Edit>>(id(s)).is_some()) {
        s.paused = true;
        return true;
    }
    false
}

fn attached(draft: &Draft) -> String {
    let mut text = String::new();
    if !draft.images.is_empty() {
        text = format!(" · {}", model::count(draft.images.len(), "image"));
    }
    if !draft.markdown.is_empty() {
        text.push_str(" · MarkItDown");
    }
    text
}

enum Action {
    Edit(usize),
    Remove(usize),
    Steer(usize),
}

fn rows(ui: &mut Ui, s: &Session, size: f32, job: Option<&Job>) -> Option<Action> {
    let mut action = None;
    let height = (size * 2.4).max(36.);
    ScrollArea::vertical()
        .id_salt(("queue", &s.id))
        .max_height(3. * height + 10.)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 5.;
            let width = ui.available_width();
            for (i, p) in s.queue.iter().enumerate() {
                let (r, _) = ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
                let x = chrome::close_rect(r);
                let key = ui.id().with((i, s.queue.len(), &p.draft.text));
                let dismiss = ui.interact(x, key.with("remove"), egui::Sense::click());
                let editable = editable(p);
                let mut target = r;
                target.max.x = x.left() - 3.;
                let steer = job.filter(|_| editable).map(|job| {
                    let ready = job.steer_input(s, Some(i));
                    let width = if r.width() < 370. { 53. } else { 82. };
                    let button = egui::Rect::from_center_size(
                        target.right_center() - vec2(width / 2. + 2., 0.), vec2(width, 26.));
                    target.max.x = button.left() - 3.;
                    (button, ready, width)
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
                if ui.is_rect_visible(r) {
                    let paint = ui.painter();
                    let hot = editable && (row.hovered() || row.has_focus());
                    if editable {
                        choice_background(ui, r, &row, false, colors().surface);
                    } else {
                        paint.rect_filled(r, 4., colors().surface);
                    }
                    let mut to = p.order.route.name().to_owned();
                    if let Some((q,_))=&p.draft.peer {to.push_str(&format!(" + {}",q.name()));}
                    to.push_str(&attached(&p.draft));
                    let to = paint.layout_no_wrap(to, FontId::proportional(12.), colors().muted);
                    let mut line = target.shrink2(vec2(12., 0.));
                    line.min.x += to.size().x + 10.;
                    paint.galley(
                        r.left_center() + vec2(12., -0.5 * to.size().y),
                        to,
                        colors().muted,
                    );
                    if editable {
                        line.max.x -= 17.;
                        Icon::Pencil.draw(
                            paint,
                            target.right_center() - vec2(11., 0.),
                            14.,
                            if hot { colors().fg } else { colors().muted },
                        );
                    }
                    chrome::line(paint, line, &text, FontId::proportional(size), colors().fg);
                    chrome::close_mark(paint, &dismiss, colors().muted);
                }
                if let Some((button, ready, width)) = steer {
                    let caption = if width < 60. { "Steer" } else { "Steer now" };
                    let mut controls = ui.new_child(egui::UiBuilder::new()
                        .id_salt(key.with(("steer", ready.ok())))
                        .max_rect(button).layout(egui::Layout::top_down(egui::Align::Center)));
                    let action_button = primary(caption).min_size(button.size());
                    if controls.add_enabled(ready.is_ok(), action_button)
                        .on_disabled_hover_text(ready.err().unwrap_or_default())
                        .on_hover_text("Send this text to the running turn with its current settings and remove it from the queue. No extra macro.")
                        .clicked() {
                        action = Some(Action::Steer(i));
                    }
                }
                let details = format!("{}

{}", p.order.describe(), chrome::short(&text, 600));
                if editable {
                    let hint = if i + 1 == s.queue.len() {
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
                if art::named(dismiss, "Remove from queue").clicked() {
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
            save = !i.modifiers.shift
                && (i.consume_key(egui::Modifiers::CTRL, Key::Enter)
                    || i.consume_key(egui::Modifiers::COMMAND, Key::Enter));
        });
    }
    let p = &edit.original;
    let name = p.order.route.name();
    let title = format!("Editing queued prompt · {name}{}", attached(&p.draft));
    Frame::new()
        .fill(colors().bar)
        .stroke(Stroke::new(1_f32, colors().border))
        .corner_radius(8)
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
                    .on_hover_text(format!("Save queued prompt · {}", shortcut("Enter")))
                    .clicked();
                cancel |= ui
                    .button("Cancel")
                    .on_hover_text("Cancel edit · Esc")
                    .clicked();
                let hold = if s.paused {
                    "On hold · resume after editing"
                } else if s.staged {
                    "Waiting for Start queue"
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
    } else if s.paused || !s.queue.is_empty() {
        let start = if s.paused {
            Some(("Resume queue", "Run the remaining prompts in order"))
        } else if s.staged {
            Some(("Start queue", "Run the waiting prompts in order"))
        } else {
            None
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(
                label(format!("{} waiting", s.queue.len())).color(if s.paused {
                    colors().warn
                } else {
                    colors().accent
                }),
            );
            if let Some((caption, hint)) = start
                && ui.button(caption).on_hover_text(hint).clicked()
            {
                s.paused = false;
                s.staged = false;
                changed = true;
            }
        });
        if s.paused && !s.queue.is_empty() {
            ui.label(label(
                "Queue paused. Resume starts a new turn with the next message.",
            ));
        }
        match rows(ui, s, size, job) {
            Some(Action::Steer(index)) => steer = Some(index),
            Some(Action::Remove(index)) => {
                s.queue.remove(index);
                if s.queue.is_empty() {
                    s.staged = false;
                }
                changed = true;
            }
            Some(Action::Edit(index)) => {
                editing = Edit::new(s, index);
                ui.ctx().request_repaint();
            }
            None => {}
        }
    }
    let active = editing.is_some();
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
                    show(ui, s, prompt, 15., true, None);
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
