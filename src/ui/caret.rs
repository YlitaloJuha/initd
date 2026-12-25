//! Moves the caret over what a reader sees as one character.
use super::*;
use egui::text::{CCursor, CCursorRange};
use egui::{Event, Galley, ImeEvent};
use std::sync::Arc;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

/// Whether `cluster` can only be taken as a whole, like "👍🏽" or a letter with its accent.
/// People write the signs of a syllable in Hindi, Thai or Arabic one by one, so Backspace
/// takes them back one by one too. The scripts are those of macOS, without Korean.
fn joined(cluster: &str) -> bool {
    !cluster
        .chars()
        .any(|c| matches!(c, '\u{530}'..='\u{10ff}' | '\u{1200}'..='\u{194f}'))
}

/// The nearest places before and after a caret that are not inside a character,
/// and whether the caret itself is inside a joined one. All count code points.
fn around(text: &str, at: usize) -> (usize, usize, bool) {
    let byte = text.char_indices().nth(at).map_or(text.len(), |(i, _)| i);
    let cursor = || GraphemeCursor::new(byte, text.len(), true);
    let inside = cursor().is_boundary(text, 0) == Ok(false);
    let before = cursor().prev_boundary(text, 0).ok().flatten();
    let after = cursor().next_boundary(text, 0).ok().flatten();
    let (before, after) = (before.unwrap_or(byte), after.unwrap_or(byte));
    let count = |range: std::ops::Range<usize>| text[range].chars().count();
    (
        at - count(before..byte),
        at + count(byte..after),
        inside && joined(&text[before..after]),
    )
}

/// What has to be known about a text box from the pass before.
#[derive(Clone, Copy, Default)]
struct Past {
    pass: u64,
    /// An input method is writing. egui keeps what it wrote so far selected.
    composes: bool,
    /// The last selection of an input method. It can stay when the method is closed.
    composed: Option<[usize; 2]>,
}

/// A text box of several lines. egui moves and deletes by code point, but "⚠️" has two and
/// "👩🏽‍💻" four, some of which nobody sees. Here an arrow key, Backspace and Delete go over
/// all of it, and the caret never stays inside. Show the box right after this call.
#[expect(clippy::disallowed_methods)]
pub(super) fn multiline<'t>(
    ui: &Ui,
    id: egui::Id,
    text: &'t mut impl egui::TextBuffer,
) -> TextEdit<'t> {
    whole_characters(ui, id, text.as_str());
    TextEdit::multiline(text).id(id)
}

fn whole_characters(ui: &Ui, id: egui::Id, text: &str) {
    if !ui.memory(|m| m.has_focus(id)) {
        return;
    }
    let Some(mut state) = TextEdit::load_state(ui.ctx(), id) else {
        return;
    };
    let Some(range) = state.cursor.char_range() else {
        return;
    };
    let shown = [range.secondary.index, range.primary.index];
    let key = id.with("whole characters");
    let pass = ui.ctx().cumulative_pass_nr();
    // Like egui, forget an input method when the box was not there or lost the focus.
    let past = ui.data(|d| d.get_temp::<Past>(key));
    let past = past.filter(|p| p.pass + 1 >= pass).unwrap_or_default();
    let mut now = Past { pass, ..past };
    // Only the first key counts. The caret of later ones in this pass is not known yet.
    let mut first = None;
    let mut acted = false;
    ui.input(|i| {
        for event in &i.events {
            match event {
                Event::Ime(ImeEvent::Enabled) => now.composes = true,
                Event::Ime(ImeEvent::Preedit(text)) => now.composes |= !text.is_empty(),
                Event::Ime(_) => now.composes = false,
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    let emacs = cfg!(target_os = "macos") && modifiers.ctrl && !modifiers.shift;
                    let (key, modifiers) = match key {
                        Key::B if emacs => (Key::ArrowLeft, egui::Modifiers::NONE),
                        Key::F if emacs => (Key::ArrowRight, egui::Modifiers::NONE),
                        _ => (*key, *modifiers),
                    };
                    if !acted {
                        first = Some((key, modifiers));
                    }
                }
                Event::Text(_) | Event::Paste(_) => {}
                _ => continue,
            }
            acted = true;
        }
    });
    // An input method finds its own text by the start of the selection.
    let composed = (past.composes || past.composed == Some(shown)).then_some(shown);
    now.composed = composed;
    ui.data_mut(|d| d.insert_temp(key, now));
    // While one is open, egui also leaves the keys to it.
    if past.composes || text.is_ascii() {
        return;
    }
    // At the end of a text, egui goes too far when it goes by words.
    let count = text.chars().count();
    let [from, to] = shown.map(|at| at.min(count));
    let out = |at, left| match around(text, at) {
        (before, _, true) if left => before,
        (_, after, true) => after,
        _ => at,
    };
    let (start, caret) = if composed.is_some() {
        (from, to)
    } else {
        // A selection grows to all of a character that it has a part of.
        (out(from, from < to), out(to, to < from))
    };
    let mut select = |from, to| {
        let range = CCursorRange::two(CCursor::new(from), CCursor::new(to));
        state.cursor.set_char_range(Some(range));
        state.clone().store(ui.ctx(), id);
    };
    if [start, caret] != shown {
        select(start, caret);
    }
    let Some((key, modifiers)) = first else {
        return;
    };
    let (before, after, _) = around(text, caret);
    let shift = modifiers.shift_only();
    let deletes = matches!(key, Key::Backspace | Key::Delete);
    // One key is enough to delete a selection, or to leave it without Shift.
    if !modifiers.is_none() && !shift || start != caret && (deletes || !shift) {
        return;
    }
    // Leave egui a single step to do, or a selection to delete.
    let near = |at| if shift { (start, at) } else { (at, at) };
    let (from, to) = match key {
        Key::ArrowLeft if caret - before > 1 => near(before + 1),
        Key::ArrowRight if after - caret > 1 => near(after - 1),
        Key::Backspace if caret - before > 1 => {
            let cluster = text.chars().skip(before).take(caret - before);
            if !joined(&cluster.collect::<String>()) {
                return;
            }
            (before, caret)
        }
        // On Windows, Shift+Delete cuts.
        Key::Delete if after - caret > 1 && !(shift && cfg!(windows)) => (caret, after),
        _ => return,
    };
    select(from, to);
}

/// Text to select with the mouse, whose joined characters are taken as a whole. Without this
/// a drag to the right half of "👍🏽" ends before the skin tone, which has no width.
pub(super) fn selectable(ui: &Ui, mut galley: Arc<Galley>) -> Arc<Galley> {
    // egui looks for the place of the pointer only then.
    let pointed = ui.input(|i| i.pointer.any_down() || i.pointer.any_released());
    if !pointed || galley.text().is_ascii() {
        return galley;
    }
    for n in 0..galley.rows.len() {
        let glyphs = &galley.rows[n].glyphs;
        if glyphs.iter().all(|g| g.chr.is_ascii()) {
            continue;
        }
        let text = glyphs.iter().map(|g| g.chr).collect::<String>();
        let mut end = 0;
        for cluster in text.graphemes(true) {
            let start = end;
            end += cluster.chars().count();
            if end - start < 2 || !joined(cluster) {
                continue;
            }
            // The picture was drawn before. These only tell where a character is.
            let row = &mut Arc::make_mut(&mut galley).rows[n].row;
            let glyphs = &mut Arc::make_mut(row).glyphs[start..end];
            let (left, right) = (glyphs[0].pos.x, glyphs[end - start - 1].max_x());
            for glyph in &mut *glyphs {
                glyph.pos.x = left;
                glyph.advance_width = 0.;
            }
            glyphs[0].advance_width = right - left;
        }
    }
    galley
}

/// Such text, wrapped at the width there is.
pub(super) fn wrapped(ui: &mut Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    let (wrap, width) = (Some(egui::TextWrapMode::Wrap), ui.available_width());
    let galley = text
        .into()
        .into_galley(ui, wrap, width, egui::TextStyle::Body);
    let galley = selectable(ui, galley);
    ui.add(egui::Label::new(galley).selectable(true))
}
