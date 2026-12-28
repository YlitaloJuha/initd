//! Page boundaries, view state and navigation for an open document.
use super::*;

/// TextEdit lays out its whole buffer, including off-screen glyphs. Bound
/// the size of that buffer for generated files and long minified lines.
#[derive(Default)]
pub(in crate::ui) struct Pages {
    pub(super) view: View,
    pub(super) outline: Option<bool>,
    pub(super) split: bool,
    pub(super) sync: markdown::ScrollSync,
    pub(super) text_paste: bool,
    pub(super) paste: Option<markdown::Paste>,
    pub(super) table: Option<markdown::Table>,
    pub(super) return_to_text: bool,
    /// What to select in the next frame, in characters on the page.
    pub(super) inline_caret: Option<std::ops::Range<usize>>,
    /// Lines in view.
    pub(super) shown: std::ops::Range<usize>,
    revision: uuid::Uuid,
    edges: Vec<usize>,
    breaks: usize,
    pub(super) index: usize,
    pub(super) line: usize,
    pub(super) column: usize,
}
pub(super) const PAGE_BYTES: usize = 32 * 1024;
impl Pages {
    pub(super) fn edit_id(&self, session: usize, path: &Path) -> egui::Id {
        egui::Id::new(("file editor", session, path, self.revision, self.index))
    }

    pub(super) fn prepare(&mut self, text: &str) {
        if self.edges.last() == Some(&text.len()) {
            return;
        }
        // Old undo snapshots belong to the previous page boundaries.
        self.revision = uuid::Uuid::new_v4();
        self.edges.clear();
        self.edges.push(0);
        self.breaks = text.matches('\n').count();
        let mut start = 0;
        while text.len() - start > PAGE_BYTES * 2 {
            let mut end = start + PAGE_BYTES;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            if let Some(n) = text[start..end].rfind('\n')
                && n >= PAGE_BYTES / 2
            {
                end = start + n + 1;
            }
            self.edges.push(end);
            start = end;
        }
        self.edges.push(text.len());
        self.select(text, self.index.min(self.edges.len() - 2));
    }
    fn select(&mut self, text: &str, index: usize) {
        self.index = index;
        self.sync = Default::default();
        let before = &text[..self.edges[index]];
        self.line = before.matches('\n').count() + 1;
        self.column = before.rsplit('\n').next().unwrap_or("").chars().count();
    }
    pub(super) fn jump(&mut self, text: &str, cursor: usize) -> usize {
        self.view = View::Source;
        self.table = None;
        self.select_byte(text, byte(text, cursor))
    }
    pub(super) fn select_byte(&mut self, text: &str, byte: usize) -> usize {
        let index = self
            .edges
            .partition_point(|&i| i <= byte)
            .saturating_sub(1)
            .min(self.edges.len() - 2);
        self.select(text, index);
        text[self.edges[index]..byte].chars().count()
    }
    pub(super) fn range(&self) -> std::ops::Range<usize> {
        self.edges[self.index]..self.edges[self.index + 1]
    }
    pub(super) fn lines(&self, text: &str) -> usize {
        (self.breaks + usize::from(!text.ends_with('\n'))).max(1)
    }
    pub(super) fn replace(&mut self, text: &mut String, body: &str) {
        let range = self.range();
        let old = range.len();
        self.breaks -= text[range.clone()].matches('\n').count();
        self.breaks += body.matches('\n').count();
        text.replace_range(range, body);
        for offset in &mut self.edges[self.index + 1..] {
            *offset = *offset - old + body.len();
        }
        if body.len() > PAGE_BYTES * 2 {
            self.table = None;
            let start = self.edges[self.index];
            self.edges.clear();
            self.prepare(text);
            self.select_byte(text, start);
        }
    }
    pub(super) fn edit(&mut self, ui: &Ui, session: usize, doc: &mut Document, text: &str) {
        let edit_id = self.edit_id(session, &doc.path);
        let (revision, start) = (self.revision, self.range().start);
        doc.edit(|s| self.replace(s, text));
        if self.revision != revision {
            // New page boundaries come with a new text field. Move the
            // caret there, or the next keystrokes go nowhere.
            let caret = TextEdit::load_state(ui.ctx(), edit_id)
                .and_then(|state| state.cursor.char_range())
                .map_or(0, |r| r.primary.index);
            let caret = self.select_byte(doc.text(), start + byte(text, caret));
            let mut state = egui::text_edit::TextEditState::default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(
                    egui::text::CCursor::new(caret),
                )));
            let id = self.edit_id(session, &doc.path);
            state.store(ui.ctx(), id);
            ui.memory_mut(|m| m.request_focus(id));
            self.return_to_text = true;
        }
    }

    pub(super) fn multiple(&self) -> bool {
        self.edges.len() > 2
    }

    pub(super) fn controls(&mut self, ui: &mut Ui, text: &str) {
        let count = self.edges.len() - 1;
        if count <= 1 {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.add_space(6.);
            let mut page = self.index + 1;
            if ui.add_enabled(page > 1, Button::new("Previous")).clicked() {
                page -= 1;
            }
            ui.label(label("Page"));
            ui.add(egui::DragValue::new(&mut page).range(1..=count));
            ui.label(label(format!("of {count}")));
            if ui.add_enabled(page < count, Button::new("Next")).clicked() {
                page += 1;
            }
            if page != self.index + 1 {
                self.select(text, page - 1);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paging_keeps_utf8_boundaries_line_links_and_edits() {
        let mut s = "🌲\n".repeat(90_000);
        let mut pages = Pages::default();
        pages.prepare(&s);
        assert!(pages.edges.len() > 10);
        assert_eq!(pages.lines(&s), 90_000);
        let offset = pages.jump(&s, 150_001);
        assert_eq!(pages.line + offset / 2, 75_001);
        let original = pages.range();
        let mut expected = s.clone();
        expected.replace_range(original.clone(), "⚙\n");
        pages.replace(&mut s, "⚙\n");
        assert_eq!(pages.lines(&s), expected.lines().count());
        assert_eq!(&s[pages.range()], "⚙\n");
        assert_eq!(s, expected);
        let mut long = "語".repeat(100_000);
        pages.prepare(&long);
        let cursor = pages.jump(&long, 72_000);
        assert_eq!(pages.line, 1);
        assert_eq!(pages.column + cursor, 72_000);
        for pair in pages.edges.windows(2) {
            assert!(long[pair[0]..pair[1]].len() <= PAGE_BYTES * 2);
        }
        pages.replace(&mut long, "");
        assert_eq!(pages.lines(&long), 1);
        assert_eq!(pages.edges.last(), Some(&long.len()));
    }
}
