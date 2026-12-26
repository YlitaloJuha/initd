//! Quote text selected in the conversation into the composer.
use super::*;
use egui::text_selection::LabelSelectionState;
use egui::{Rect, vec2};
use std::sync::Arc;
mod comment;
use comment::{Comment, Quoted, Spot};

/// egui keeps a label selection private and only hands it out as a copy. The
/// transcript asks for a copy while a selection exists, and this plugin takes
/// that copy back before it reaches the clipboard.
#[derive(Default)]
struct Probe {
    armed: bool,
    highlighted: bool,
    before: usize,
    text: Option<String>,
    /// The selected parts of the texts, and the scroll position they were painted at.
    spots: (Vec<Spot>, f32),
}

impl egui::Plugin for Probe {
    fn debug_name(&self) -> &'static str {
        "Transcript quote"
    }

    fn setup(&mut self, ctx: &Context) {
        // Callbacks run before egui's selection copies its text, so anything
        // added after this count came from the selection.
        ctx.on_end_pass(
            "Transcript quote count",
            Arc::new(|ctx| {
                let count = ctx.output(|o| o.commands.len());
                ctx.with_plugin(|p: &mut Probe| p.before = count);
            }),
        );
    }

    fn on_end_pass(&mut self, ctx: &Context) {
        if !std::mem::take(&mut self.armed) {
            return;
        }
        let before = self.before;
        let text = ctx.output_mut(|o| {
            let ours = o.commands.len() > before
                && matches!(o.commands.last(), Some(egui::OutputCommand::CopyText(_)));
            match ours.then(|| o.commands.pop()).flatten() {
                Some(egui::OutputCommand::CopyText(text)) => Some(text),
                _ => None,
            }
        });
        let text = text.filter(|_| self.highlighted);
        if text != self.text {
            self.text = text;
            ctx.request_repaint();
        }
    }
}

/// Ask the labels drawn until [`end`] for their selected text. Call this just
/// before the conversation is drawn.
pub(super) fn begin(ui: &Ui) -> Option<usize> {
    let ctx = ui.ctx();
    if ctx.plugin_opt::<Probe>().is_none() {
        ctx.add_plugin(Probe::default());
    }
    let selected = ctx.plugin::<LabelSelectionState>().lock().has_selection();
    // A real copy goes to the clipboard as usual.
    let copying = ctx.input(|i| {
        i.events
            .iter()
            .any(|e| matches!(e, egui::Event::Copy | egui::Event::Cut))
    });
    let probe = selected && !copying;
    ctx.with_plugin(|p: &mut Probe| {
        p.armed = probe;
        p.highlighted = probe;
        if !selected {
            p.text = None;
        }
    });
    if probe {
        ctx.input_mut(|i| i.events.push(egui::Event::Copy));
    }
    probe.then(|| {
        ctx.graphics(|g| {
            g.get(ui.layer_id())
                .map_or(0, |list| list.all_entries().len())
        })
    })
}

/// Keep the request away from the editor, terminal and composer.
pub(super) fn end(ui: &Ui, probed: Option<usize>, offset: f32) {
    let Some(start) = probed else { return };
    let ctx = ui.ctx();
    ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Copy)));
    // egui 0.33 copies an entire label for a zero-length caret too. Only
    // accept a copy if the transcript actually painted a selection rectangle.
    // Label selection appends its four background vertices after the glyphs.
    let fill = ui.visuals().selection.bg_fill;
    let mut spots = Vec::new();
    ctx.graphics(|g| {
        let Some(list) = g.get(ui.layer_id()) else {
            return;
        };
        for entry in list.all_entries().skip(start) {
            let egui::Shape::Text(text) = &entry.shape else {
                continue;
            };
            let mut rows = Vec::new();
            for row in &text.galley.rows {
                let mesh = &row.visuals.mesh;
                let end = mesh.vertices.len();
                if end >= row.visuals.glyph_vertex_range.end + 4
                    && mesh.vertices[end - 4..].iter().all(|v| v.color == fill)
                {
                    let corners = mesh.vertices[end - 4..].iter().map(|v| v.pos);
                    let rect = Rect::from_points(&corners.collect::<Vec<_>>());
                    rows.push(rect.translate(row.pos.to_vec2()));
                }
            }
            spots.extend(Spot::new(text, &rows));
        }
    });
    if spots.is_empty() {
        // Still remove the synthetic clipboard command in on_end_pass. The
        // previous text is needed until control() handles a press on Quote.
        ctx.with_plugin(|p: &mut Probe| p.highlighted = false);
    } else {
        ctx.with_plugin(|p: &mut Probe| p.spots = (spots, offset));
    }
}

/// The text selected in the conversation at the end of the previous frame.
fn selection(ctx: &Context) -> Option<String> {
    ctx.with_plugin(|p: &mut Probe| p.text.clone())
        .flatten()
        .filter(|text| !text.trim().is_empty())
}

/// A small Quote control near where the selection ended, and its shortcut.
/// Either opens a box for an optional comment. Returns the quote once it is
/// added. `offset` is the scroll position, so both follow the text as the
/// conversation scrolls.
/// `column` is the visible message column the control stays inside.
pub(super) fn control(ui: &mut Ui, offset: f32, column: Rect) -> Option<Quoted> {
    let clip = ui.clip_rect();
    let anchor = ui.id().with("quote anchor");
    let released = ui.input(|i| {
        i.pointer
            .primary_released()
            .then(|| i.pointer.interact_pos())
            .flatten()
    });
    if let Some(pos) = released.filter(|&pos| clip.contains(pos)) {
        ui.data_mut(|d| d.insert_temp(anchor, (pos, offset)));
    }
    // A pressed control waits for the release, which would otherwise take
    // the focus straight back off the composer.
    let pending = ui.id().with("quote pending");
    if !ui.input(|i| i.pointer.primary_down())
        && let Some(text) = ui.data_mut(|d| d.remove_temp::<String>(pending))
    {
        return open(ui, text, anchor, offset, column);
    }
    let selected = selection(ui.ctx());
    let key = ui.id().with("quote open");
    if let Some(mut comment) = ui.data_mut(|d| d.remove_temp::<Comment>(key))
        && (selected.is_none() || !comment.blank())
    {
        let done = comment.show(ui, offset, column);
        if done.is_none() {
            ui.data_mut(|d| d.insert_temp(key, comment));
        }
        return done.flatten();
    }
    let text = selected?;
    // A reply that is still being written does not carry the text away.
    scroll::keep_place(ui);
    let keyed =
        ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::R));
    // Stay out of the way while the selection is still being dragged.
    let dragging = ui.input(|i| i.pointer.primary_down() && !i.pointer.primary_pressed());
    let (mut pressed, mut clicked) = (false, false);
    if !keyed && !dragging && column.height() >= 42. && column.width() >= 40. {
        (pressed, clicked) = pill(ui, column, anchor, offset);
    }
    if !keyed && !clicked && !pressed {
        return None;
    }
    ui.ctx()
        .plugin::<LabelSelectionState>()
        .lock()
        .clear_selection();
    ui.ctx().with_plugin(|p: &mut Probe| p.text = None);
    if pressed && !clicked {
        ui.data_mut(|d| d.insert_temp(pending, text));
        return None;
    }
    open(ui, text, anchor, offset, column)
}

/// Open the comment box on `text`, or quote it as it is where a box has no room.
fn open(ui: &Ui, text: String, anchor: egui::Id, offset: f32, column: Rect) -> Option<Quoted> {
    if !Comment::fits(column) {
        let note = String::new();
        return Some(Quoted { text, note });
    }
    let (mut spots, then) = ui
        .ctx()
        .with_plugin(|p: &mut Probe| std::mem::take(&mut p.spots))
        .unwrap_or_default();
    let shift = vec2(0., then - offset);
    spots.iter_mut().for_each(|spot| spot.shift(shift));
    let at = match ui.data(|d| d.get_temp::<(egui::Pos2, f32)>(anchor)) {
        Some((pos, then)) => pos + vec2(0., then - offset),
        None => column.center(),
    };
    let comment = Comment::new(text, spots, at, offset);
    ui.data_mut(|d| d.insert_temp(ui.id().with("quote open"), comment));
    ui.ctx().request_repaint();
    None
}

/// Draws the control and returns whether it was pressed and whether it was
/// clicked, by pointer, keyboard or assistive technology.
fn pill(ui: &Ui, column: Rect, anchor: egui::Id, offset: f32) -> (bool, bool) {
    let ink = colors().fg;
    let font = egui::FontId::proportional(12.5);
    let caption = ui.painter().layout_no_wrap("Quote".into(), font, ink);
    let size = vec2(caption.size().x + 42., 30.);
    let room = column.shrink2(vec2(6., 4.));
    // Just below the end of the selection, so the selected line stays visible.
    let center = match ui.data(|d| d.get_temp::<(egui::Pos2, f32)>(anchor)) {
        Some((pos, then)) => pos + vec2(0., then - offset + 26.),
        None => room.right_bottom() - size * 0.5,
    };
    let half = size * 0.5;
    let center = egui::pos2(
        center.x.clamp(
            room.left() + half.x,
            (room.right() - half.x).max(room.left() + half.x),
        ),
        center.y.clamp(
            room.top() + half.y,
            (room.bottom() - half.y).max(room.top() + half.y),
        ),
    );
    let rect = Rect::from_center_size(center, size);
    let edge = colors().accent;
    let response = scroll::floating(ui, "quote", rect, Icon::Reply, Some(caption), ink, edge)
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(format!(
            "Quote the selection in your reply · {}",
            shortcut("Shift+R")
        ));
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Quote selection")
    });
    // Take the text on the press: egui clears a label selection as soon as
    // anything else is pressed, so the control is gone by the release.
    let pressed = response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed());
    (pressed, response.clicked())
}

/// `text` as a Markdown blockquote followed by a blank line, or `None` when
/// nothing but blank lines was selected.
pub(super) fn blockquote(text: &str) -> Option<String> {
    let text = text.trim_matches(['\n', '\r']);
    (!text.trim().is_empty()).then(|| super::quote(text))
}

/// Insert `selection` as a blockquote at the caret, a character index, or at
/// the end of the draft, followed by the comment on it. The draft is kept around it. Returns the character
/// index just after both, where the reply goes on.
pub(super) fn insert(
    draft: &mut String,
    caret: Option<usize>,
    selection: &str,
    note: &str,
) -> Option<usize> {
    let mut block = blockquote(selection)?;
    let note = note.trim();
    if !note.is_empty() {
        block.push_str(note);
        block.push_str("\n\n");
    }
    let chars = draft.chars().count();
    let at = caret.unwrap_or(chars).min(chars);
    let byte = draft.char_indices().nth(at).map_or(draft.len(), |(i, _)| i);
    let before = &draft[..byte];
    let gap = if before.is_empty() || before.ends_with("\n\n") {
        ""
    } else if before.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let added = format!("{gap}{block}");
    draft.insert_str(byte, &added);
    Some(at + added.chars().count())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_is_quoted_and_followed_by_a_blank_line() {
        assert_eq!(
            blockquote("First line\nSecond line\nThird").as_deref(),
            Some("> First line\n> Second line\n> Third\n\n")
        );
        assert_eq!(
            blockquote("Intro\n\n- item\r\n").as_deref(),
            Some("> Intro\n> \n> - item\n\n"),
            "blank lines stay inside the quote, the trailing newline adds none"
        );
        assert_eq!(
            blockquote("\n\nOnly this\n\n").as_deref(),
            Some("> Only this\n\n")
        );
        assert_eq!(
            blockquote("    indented code").as_deref(),
            Some(">     indented code\n\n")
        );
        assert_eq!(blockquote(""), None);
        assert_eq!(blockquote(" \n\t\n"), None);
    }

    #[test]
    fn an_empty_draft_becomes_the_quote_with_the_caret_after_it() {
        let mut draft = String::new();
        let caret = insert(&mut draft, None, "€4.99 flat\nper order", "");
        assert_eq!(draft, "> €4.99 flat\n> per order\n\n");
        assert_eq!(caret, Some(draft.chars().count()));
    }

    #[test]
    fn an_existing_draft_keeps_its_text_around_the_quote() {
        let mut draft = "My pending question".to_owned();
        let caret = insert(&mut draft, None, "Quoted", "");
        assert_eq!(draft, "My pending question\n\n> Quoted\n\n");
        assert_eq!(caret, Some(draft.chars().count()));

        let mut draft = "Café first\nthen the rest".to_owned();
        let caret = insert(&mut draft, Some(11), "Quoted", "").unwrap();
        assert_eq!(draft, "Café first\n\n> Quoted\n\nthen the rest");
        assert_eq!(
            draft.chars().skip(caret).collect::<String>(),
            "then the rest"
        );

        let mut draft = "Ends with a paragraph\n\n".to_owned();
        insert(&mut draft, Some(99), "Quoted", "");
        assert_eq!(draft, "Ends with a paragraph\n\n> Quoted\n\n");

        let mut draft = "Before after".to_owned();
        let caret = insert(&mut draft, Some(6), "Quoted", "").unwrap();
        assert_eq!(draft, "Before\n\n> Quoted\n\n after");
        assert_eq!(
            draft.chars().take(caret).collect::<String>(),
            "Before\n\n> Quoted\n\n"
        );
    }

    #[test]
    fn a_comment_follows_its_quote() {
        let mut draft = "Before after".to_owned();
        let caret = insert(&mut draft, Some(6), "Quoted", " Why?\nReally? \n").unwrap();
        assert_eq!(draft, "Before\n\n> Quoted\n\nWhy?\nReally?\n\n after");
        assert_eq!(draft.chars().skip(caret).collect::<String>(), " after");
    }

    #[test]
    fn a_blank_selection_leaves_the_draft_alone() {
        let mut draft = "Keep me".to_owned();
        assert_eq!(insert(&mut draft, Some(2), "\n \n", ""), None);
        assert_eq!(draft, "Keep me");
    }
}
