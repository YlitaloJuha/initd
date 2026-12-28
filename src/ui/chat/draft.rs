//! Editing, focus and recall for the message box and queued drafts.
use super::*;

pub(in crate::ui) fn focus_end(ctx: &Context, idx: usize) {
    focus_at(ctx, idx, usize::MAX);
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
pub(super) fn recall(ctx: &Context, s: &model::Session, at: Option<usize>) -> Option<usize> {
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
                TextEdit::multiline(text)
                    .id(id)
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
