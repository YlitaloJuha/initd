//! Moves the caret over what a reader sees as one character.
use super::*;
use egui::text::{CCursor, CCursorRange};
use unicode_segmentation::GraphemeCursor;

/// The nearest places before and after a caret that are not inside a character,
/// and whether the caret itself is inside one. All count code points.
fn around(text: &str, at: usize) -> (usize, usize, bool) {
    let byte = text.char_indices().nth(at).map_or(text.len(), |(i, _)| i);
    let cursor = || GraphemeCursor::new(byte, text.len(), true);
    let inside = cursor().is_boundary(text, 0) == Ok(false);
    let before = cursor().prev_boundary(text, 0).ok().flatten();
    let after = cursor().next_boundary(text, 0).ok().flatten();
    let count = |range: std::ops::Range<usize>| text[range].chars().count();
    (
        at - count(before.unwrap_or(byte)..byte),
        at + count(byte..after.unwrap_or(byte)),
        inside,
    )
}

/// egui moves and deletes by code point, but "⚠️" has two and "👩🏽‍💻" four, some of which
/// nobody sees. Call this right before the text box `id` shows `text`: it takes the caret
/// out of such a character and makes an arrow key, Backspace and Delete go over all of it.
pub(super) fn whole_characters(ui: &Ui, id: egui::Id, text: &str) {
    if text.is_ascii() || !ui.memory(|m| m.has_focus(id)) {
        return;
    }
    let Some(mut state) = TextEdit::load_state(ui.ctx(), id) else {
        return;
    };
    let Some(range) = state.cursor.char_range() else {
        return;
    };
    let [from, to] = [range.secondary.index, range.primary.index];
    let out = |at, back| match around(text, at) {
        (before, _, true) if back => before,
        (_, after, true) => after,
        _ => at,
    };
    // A selection grows to all of a character that it has a part of.
    let (start, caret) = (out(from, from < to), out(to, to < from));
    if (start, caret) != (from, to) {
        let range = CCursorRange::two(CCursor::new(start), CCursor::new(caret));
        state.cursor.set_char_range(Some(range));
        state.store(ui.ctx(), id);
    }
    ui.input_mut(|i| {
        // Only the first key. The caret of later ones in this frame is not known yet.
        use egui::Event::{Ime, Key as Press, Paste, Text};
        let acts = |e: &egui::Event| {
            matches!(e, Press { pressed: true, .. } | Text(_) | Paste(_) | Ime(_))
        };
        let Some(at) = i.events.iter().position(acts) else {
            return;
        };
        let Press { key, modifiers, .. } = i.events[at] else {
            return;
        };
        // Without Shift, one key is enough to delete or leave a selection.
        let selects = modifiers.shift_only() && matches!(key, Key::ArrowLeft | Key::ArrowRight);
        if !selects && !(modifiers.is_none() && start == caret) {
            return;
        }
        let (before, after, _) = around(text, caret);
        let steps = match key {
            Key::ArrowLeft | Key::Backspace => caret - before,
            Key::ArrowRight | Key::Delete => after - caret,
            _ => return,
        };
        let press = i.events[at].clone();
        i.events
            .splice(at..at, std::iter::repeat_n(press, steps.saturating_sub(1)));
    });
}
