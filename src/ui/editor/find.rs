//! Find in the open file. The current match is the one at the caret, so clicks,
//! edits and page changes never leave an old position behind.
use super::*;
use crate::ui::find::Bar;
use egui::text::{CCursor, CCursorRange};
use std::{ops::Range, sync::Weak};

#[derive(Default)]
pub(in crate::ui) struct Find {
    bar: Bar,
    pub focus: bool,
    text: Weak<String>,
    // Bytes in the whole file.
    hits: Vec<Range<usize>>,
}

/// Matches on the visible page, in the characters that the text field counts.
#[derive(Default)]
pub(super) struct Marks {
    hits: Vec<Range<usize>>,
    current: Option<usize>,
}

pub(super) fn selected(ctx: &Context, id: egui::Id) -> Range<usize> {
    TextEdit::load_state(ctx, id)
        .and_then(|state| state.cursor.char_range())
        .map_or(0..0, |r| r.as_sorted_char_range())
}

pub(super) fn select(ctx: &Context, id: egui::Id, range: Range<usize>) {
    let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
    let range = CCursorRange::two(CCursor::new(range.start), CCursor::new(range.end));
    state.cursor.set_char_range(Some(range));
    state.store(ctx, id);
}

impl Find {
    fn search(&mut self, doc: &Document) {
        self.hits = search(doc.text(), &self.bar.query);
        self.text = doc.revision();
    }

    /// Returns whether the bar was closed and whether to scroll to a match.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        session: usize,
        doc: &Document,
        pages: &mut Pages,
    ) -> (bool, bool) {
        let ctx = ui.ctx().clone();
        let id = egui::Id::new("find in file");
        let text = doc.text();
        let page = pages.range();
        let caret = selected(&ctx, pages.edit_id(session, &doc.path));
        let [start, end] =
            [caret.start, caret.end].map(|n| page.start + byte(&text[page.clone()], n));
        let focus = std::mem::take(&mut self.focus);
        let mut go = false;
        if focus {
            // Mixed line endings leave an invisible CR at the end of a line.
            let picked = text[start..end].trim_end_matches('\r');
            // Preview and the grid of a table hide what is selected in the source.
            let hidden = pages.table.is_some()
                || pages.view == View::Preview && kind(&doc.path) == "Markdown";
            if !hidden && !picked.is_empty() && !picked.contains('\n') {
                self.bar.query = picked.to_owned();
                go = true;
            }
            select(&ctx, id, 0..self.bar.query.chars().count());
        }
        if go || !self.text.ptr_eq(&doc.revision()) {
            self.search(doc);
        }
        let current = self.hits.binary_search_by_key(&start, |h| h.start).ok();
        let found = (current, self.hits.len());
        let closed = ui
            .horizontal(|ui| {
                ui.set_height(32.);
                ui.add_space(5.);
                self.bar.show(ui, id, "Find in file", found, focus)
            })
            .inner;
        if closed {
            // Without a caret the text field would start at the end of the page.
            select(&ctx, pages.edit_id(session, &doc.path), caret);
            return (true, false);
        }
        if self.bar.edited {
            self.search(doc);
            go = true;
        }
        let step = std::mem::take(&mut self.bar.step);
        let count = self.hits.len();
        if count == 0 || (step == 0 && !go) {
            return (false, false);
        }
        let before = |at| self.hits.partition_point(|h| h.start < at);
        let next = match step {
            0 => before(start),
            1 => before(start + 1),
            _ => before(start) + count - 1,
        };
        let at = self.hits[next % count].start;
        if pages.view == View::Preview {
            pages.view = View::Source;
        }
        pages.table = None;
        // Selecting the same page again would disturb a synchronized preview.
        if !page.contains(&at) {
            pages.select_byte(text, at);
        }
        let caret = text[pages.range().start..at].chars().count();
        select(&ctx, pages.edit_id(session, &doc.path), caret..caret);
        ctx.request_repaint();
        (false, true)
    }

    pub(super) fn marks(
        &self,
        ctx: &Context,
        id: egui::Id,
        doc: &Document,
        page: Range<usize>,
    ) -> Marks {
        // A paste may have changed the text after this frame's search.
        if !self.text.ptr_eq(&doc.revision()) {
            return Marks::default();
        }
        let (mut at, mut chars) = (page.start, 0);
        let mut offset = |byte: usize| {
            chars += doc.text()[at..byte].chars().count();
            at = byte;
            chars
        };
        let first = self.hits.partition_point(|h| h.end <= page.start);
        let hits: Vec<_> = self.hits[first..]
            .iter()
            .take_while(|h| h.start < page.end)
            .map(|h| offset(h.start.max(page.start))..offset(h.end.min(page.end)))
            .collect();
        // The first of these may start on the page before.
        let caret = page.start + byte(&doc.text()[page.clone()], selected(ctx, id).start);
        let starts = &self.hits[first..];
        let current = starts.binary_search_by_key(&caret, |h| h.start).ok();
        Marks { hits, current }
    }
}

impl Marks {
    pub fn current(&self) -> Option<CCursorRange> {
        let hit = &self.hits[self.current?];
        Some(CCursorRange::two(
            CCursor::new(hit.start),
            CCursor::new(hit.end),
        ))
    }

    /// Paint behind the text at `under`, except for the current match, which
    /// needs its own ink on top.
    pub fn paint(
        &self,
        ui: &Ui,
        under: egui::layers::ShapeIdx,
        output: &egui::text_edit::TextEditOutput,
        reveal: bool,
    ) {
        let c = colors();
        let clip = ui.clip_rect();
        let (galley, pos) = (&output.galley, output.galley_pos);
        if reveal && let Some(hit) = self.current() {
            let [start, end] = hit.sorted_cursors().map(|c| galley.pos_from_cursor(c));
            // Keep some of the surrounding text in view, from the start of the
            // line if it fits.
            let mut hit = start.union(end).translate(pos.to_vec2());
            hit = hit.expand2(clip.size() * vec2(0.1, 0.25));
            let left = ui.max_rect().left();
            if hit.right() - left < clip.width() {
                hit.min.x = left;
            }
            ui.scroll_to_rect(hit, None);
        }
        let mut quiet = Vec::new();
        let mut start = 0;
        for row in &galley.rows {
            let end = start + row.glyphs.len();
            let area = row.rect().translate(pos.to_vec2());
            if area.top() > clip.bottom() {
                break;
            }
            let first = self.hits.partition_point(|h| h.end <= start);
            for (i, hit) in self.hits.iter().enumerate().skip(first) {
                if area.bottom() < clip.top() || hit.start >= end {
                    break;
                }
                let x = |n: usize| area.left() + row.x_offset(n.clamp(start, end) - start);
                let mark = egui::Rect::from_x_y_ranges(x(hit.start)..=x(hit.end), area.y_range())
                    .intersect(clip);
                if !mark.is_positive() {
                    continue;
                }
                if Some(i) == self.current {
                    ui.painter().rect_filled(mark, 0, c.accent);
                    ui.painter()
                        .with_clip_rect(mark)
                        .galley_with_override_text_color(pos, galley.clone(), c.on_accent);
                } else {
                    let ink = mix(c.canvas, c.accent, 0.16);
                    quiet.push(egui::Shape::rect_filled(mark, 0, ink));
                }
            }
            start = end + usize::from(row.ends_with_newline);
        }
        ui.painter().set(under, egui::Shape::Vec(quiet));
    }
}

/// Every match as bytes in the text, ignoring case.
fn search(text: &str, query: &str) -> Vec<Range<usize>> {
    if query.is_empty() {
        return vec![];
    }
    let needle: String = query.chars().flat_map(char::to_lowercase).collect();
    let mut lower = String::with_capacity(text.len());
    // Letters that take more or fewer bytes in lowercase, there and in the text.
    let mut uneven = vec![(0..0, 0..0)];
    for (i, c) in text.char_indices() {
        let start = lower.len();
        lower.extend(c.to_lowercase());
        if lower.len() - start != c.len_utf8() {
            uneven.push((start..lower.len(), i..i + c.len_utf8()));
        }
    }
    let source = |at: usize| {
        let n = uneven.partition_point(|(low, _)| low.start <= at);
        let (low, letter) = &uneven[n - 1];
        if at < low.end {
            letter.clone()
        } else {
            let at = at - low.end + letter.end;
            at..at + 1
        }
    };
    let mut hits: Vec<_> = lower
        .match_indices(&needle)
        .map(|(i, _)| source(i).start..source(i + needle.len() - 1).end)
        .collect();
    // Two matches can share a letter that becomes several in lowercase.
    hits.dedup_by(|next, last| next.start < last.end);
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_cover_whole_letters_and_never_overlap() {
        assert_eq!(search("İİİ ẞi", "I"), [0..2, 2..4, 4..6, 10..11]);
        assert_eq!(search("İİİ İİ", "\u{307}i"), [0..4, 7..11]);
    }

    #[test]
    fn only_a_new_text_or_query_searches_the_file_again() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = model::normalise(dir.path())?;
        std::fs::write(root.join("a.txt"), "a, b, a")?;
        let mut doc = Document::open(root.join("a.txt"), std::slice::from_ref(&root))?;
        let ctx = Context::default();
        configure(&ctx);
        let mut find = Find::default();
        let found = |find: &mut Find, doc: &Document| {
            let mut pages = Pages::default();
            pages.prepare(doc.text());
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| find.show(ui, 0, doc, &mut pages));
            });
            find.hits.len()
        };
        find.bar.query = "a".into();
        assert_eq!(found(&mut find, &doc), 2);
        // Only another search would bring the lost match back.
        find.hits.pop();
        find.bar.step = 1;
        assert_eq!(found(&mut find, &doc), 1);
        doc.edit(|s| s.replace_range(3..4, "a"));
        assert_eq!(found(&mut find, &doc), 3);
        doc.edit(|s| s.replace_range(3..4, "b"));
        assert_eq!(found(&mut find, &doc), 2);
        Ok(())
    }
}
