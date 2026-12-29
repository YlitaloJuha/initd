//! Editing, focus and recall for the message box and queued drafts.
use super::*;

pub(in crate::ui) fn focus_end(ctx: &Context, idx: usize) {
    focus_at(ctx, idx, usize::MAX);
}

/// Takes Enter without Shift, which adds a line. In a slow frame Shift can be up again, so the
/// key itself has to tell.
pub(in crate::ui) fn enter(i: &mut egui::InputState, held: egui::Modifiers) -> bool {
    let before = i.events.len();
    i.events.retain(|event| {
        !matches!(event, egui::Event::Key { key: Key::Enter, pressed: true, modifiers, .. }
            if !modifiers.shift && modifiers.matches_logically(held))
    });
    i.events.len() < before
}

/// Like [`focus_end`], with the caret at a character index instead.
pub(in crate::ui) fn focus_at(ctx: &Context, idx: usize, at: usize) {
    let id = egui::Id::new(("prompt", idx));
    ctx.data_mut(|d| d.insert_temp(id.with("focus at"), at));
    ctx.request_repaint();
}

/// Where the caret was last left in a session's draft, as a character index.
/// With a selection, its end, so nothing selected is replaced.
pub(in crate::ui) fn caret(ctx: &Context, idx: usize) -> Option<usize> {
    let state = TextEdit::load_state(ctx, egui::Id::new(("prompt", idx)))?;
    let range = state.cursor.char_range()?;
    Some(range.primary.index.max(range.secondary.index))
}

/// Step from the earlier prompt in an otherwise empty message box to an older
/// or newer one. Of equal prompts only the last counts.
fn recall(ctx: &Context, s: &model::Session, at: Option<usize>) -> Option<usize> {
    if at.is_none() && !s.draft.text.is_empty() {
        return None;
    }
    let sent = |&n: &usize| {
        let e = &s.history[n];
        let again = |later: &Entry| later.input && later.body == e.body;
        e.input && !e.body.trim().is_empty() && !s.history[n + 1..].iter().any(again)
    };
    let pressed =
        |key| ctx.input_mut(|i| i.modifiers.is_none() && i.consume_key(egui::Modifiers::NONE, key));
    if pressed(Key::ArrowUp) {
        let end = at.unwrap_or(s.history.len());
        (0..end).rev().find(sent).or(at)
    } else if pressed(Key::ArrowDown) {
        (at? + 1..s.history.len()).find(sent)
    } else {
        at
    }
}

// Keep short drafts compact. Longer drafts wrap with the same line spacing
// as a message. The main and queue editors have independent scroll positions,
// cursors and undo histories.
pub(super) fn draft_field(
    ui: &mut Ui,
    text: &mut String,
    id: egui::Id,
    size: f32,
    hint: &str,
    lines: usize,
) -> Response {
    let line_height = (size * 1.6).round();
    let at = ui.data_mut(|d| d.remove_temp::<usize>(id.with("focus at")));
    if let Some(at) = at {
        let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
        let end = egui::text::CCursor::new(at.min(text.chars().count()));
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(end)));
        state.store(ui.ctx(), id);
        ui.memory_mut(|m| m.request_focus(id));
    }
    let mut layout = |ui: &Ui, buf: &dyn egui::TextBuffer, width: f32| {
        let mut job = egui::text::LayoutJob::simple(
            buf.as_str().to_owned(),
            FontId::proportional(size),
            colors().fg,
            width,
        );
        for section in &mut job.sections {
            section.format.line_height = Some(line_height);
            section.format.valign = egui::Align::Center;
        }
        ui.fonts_mut(|f| f.layout_job(job))
    };
    ScrollArea::vertical()
        .id_salt(id.with("draft scroll"))
        .min_scrolled_height(line_height * 2.)
        .max_height(line_height * lines as f32 + 4.)
        .show(ui, |ui| {
            let response = ui.add(
                caret::multiline(ui, id, text)
                    .desired_width(f32::INFINITY)
                    .desired_rows(2)
                    .font(FontId::proportional(size))
                    .layouter(&mut layout)
                    .frame(false)
                    .hint_text(RichText::new(hint).size(size).color(colors().faint)),
            );
            if at.is_some() {
                ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
            }
            response
        })
        .inner
}

// The running turn turns the Send button into Stop. Enter can still open
// local commands and Ctrl+Enter can queue an ordinary draft.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Intent {
    Send,
    Queue,
    Stop,
}

pub(super) struct Input {
    pub selected: bool,
    pub ghost: Option<String>,
    pub recalled: Option<usize>,
    pub action: Option<Intent>,
    pub paste: bool,
    pub changed: bool,
}

impl Input {
    pub(super) fn hint(
        &self,
        s: &model::Session,
        width: f32,
        size: f32,
        must_wait: bool,
    ) -> std::borrow::Cow<'static, str> {
        if let Some(text) = &self.ghost
            && s.suggestion.is_some()
        {
            return format!("{text}   ⇥ Tab").into();
        }
        if must_wait && width < 375. {
            return format!("Follow up · {} to queue", shortcut("Enter")).into();
        }
        match s.order.primary() {
            _ if width < size * 21. => "Ask anything…",
            Provider::Claude => "Ask anything. @ files, / skills and commands",
            Provider::Codex => "Ask anything. @ files, $ skills, / commands",
        }
        .into()
    }
}

impl App {
    pub(super) fn draft_keys(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        session_id: egui::Id,
        keys: bool,
        must_wait: bool,
    ) -> Input {
        let idx = self.desk.active;
        let s = &mut self.desk.sessions[idx];
        let mut changed = false;
        let mut action = None;
        let mut paste = false;
        let selected = ctx.memory(|m| m.has_focus(session_id));
        if !self.desk.appearance.reply_suggestions
            || must_wait
            || s.paused
            || s.staged
            || s.order.freehand()
            || !s.draft.text.is_empty()
            || !s.draft.images.is_empty()
            || s.suggestion
                .as_ref()
                .is_some_and(|(p, _)| *p != s.order.route.provider())
        {
            s.suggestion = None;
        }
        let ghost = s
            .suggestion
            .as_ref()
            .and_then(|(_, slot)| slot.get())
            .cloned();
        // Escape can surrender focus before the composer is drawn.
        if keys
            && ghost.is_some()
            && (selected || ctx.memory(|m| m.had_focus_last_frame(session_id)))
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            s.suggestion = None;
            ctx.memory_mut(|m| m.request_focus(session_id));
        }
        // Editing a recalled prompt makes it an ordinary draft. One for the
        // other provider switches the chat only while it is in the box.
        let key = session_id.with("recalled");
        let held = ctx
            .data(|d| d.get_temp::<Option<(usize, Route)>>(key))
            .flatten()
            .filter(|&(n, _)| s.history.get(n).is_some_and(|e| e.body == s.draft.text));
        let at = held.map(|(n, _)| n);
        let route = held
            .filter(|_| model::addressed(&s.draft.text).is_some())
            .map_or(s.order.route, |(_, route)| route);
        let recalled = if keys && selected {
            recall(ctx, s, at)
        } else {
            at
        };
        if recalled != at {
            s.draft.text = recalled.map_or_else(String::new, |n| s.history[n].body.clone());
            s.order.route = route;
            focus_end(ctx, idx);
            changed = true;
        }
        ctx.data_mut(|d| d.insert_temp(key, recalled.map(|n| (n, route))));
        let escaped = ctx.memory(|m| m.had_focus_last_frame(session_id))
            && ctx.input(|i| i.key_pressed(Key::Escape));
        if keys && (selected || escaped) {
            if let Some(text) = &ghost
                && s.suggestion.is_some()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Tab))
            {
                s.draft.text.clone_from(text);
                s.suggestion = None;
                focus_end(ctx, idx);
                changed = true;
            }
            // The arrows cannot serve the menu and earlier prompts at once.
            if recalled.is_none() {
                changed |= self.suggestions.complete(
                    ui,
                    session_id,
                    s,
                    &self.explorer[&idx],
                    &self.setup.info,
                );
            }
            // Shift+Enter stays with the text box, which adds a line.
            let enqueue = ctx.input_mut(|i| {
                enter(i, egui::Modifiers::CTRL) || enter(i, egui::Modifiers::COMMAND)
            });
            let submit = !enqueue
                && ctx.input_mut(|i| enter(i, egui::Modifiers::NONE))
                // Pressed for a request that had just gone.
                && self.returned.is_none_or(|t| t.elapsed() > Duration::from_millis(700));
            if enqueue {
                action = Some(Intent::Queue);
            } else if submit {
                action = Some(Intent::Send);
            }
            // egui-winit consumes the paste key press to read text. Its release
            // still arrives for image-only clipboards on both desktop platforms.
            if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_)))) {
                self.paint.text_paste = true;
            }
            if ctx.input(|i| i.key_released(Key::V)) {
                paste = ctx.input(|i| i.modifiers.command) && !self.paint.text_paste;
                self.paint.text_paste = false;
            }
        }
        Input {
            selected,
            ghost,
            recalled,
            action,
            paste,
            changed,
        }
    }
}
