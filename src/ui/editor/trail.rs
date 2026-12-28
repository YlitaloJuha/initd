//! The way back through code. Only jumps leave a place behind, and going back
//! or forward moves places between the two sides without adding any.
use super::*;
use crate::locations::Location;

/// Places kept in a session.
const PLACES: usize = 50;
/// Lines that still count as the same part of a file.
const NEAR: usize = 10;

/// Where someone is in a file, and what they selected there.
#[derive(Clone, PartialEq)]
pub(in crate::ui) struct Place {
    at: Location,
    selected: String,
    view: View,
}

impl Place {
    pub fn of(ctx: &Context, session: usize, doc: &Document, pages: &Pages) -> Self {
        let view = if kind(&doc.path) == "Markdown" {
            pages.view
        } else {
            View::Source
        };
        let caret = if view == View::Preview {
            0..0
        } else {
            find::selected(ctx, pages.edit_id(session, &doc.path))
        };
        let text = &doc.text()[pages.range()];
        let before = &text[..byte(text, caret.start)];
        let line = pages.line + before.matches('\n').count();
        let start = before.rfind('\n').map_or(0, |i| i + 1);
        let skipped = if start == 0 { pages.column } else { 0 };
        let mut place = Self {
            at: Location {
                path: doc.path.clone(),
                line,
                column: skipped + before[start..].chars().count() + 1,
            },
            selected: text[before.len()..byte(text, caret.end)].to_owned(),
            view,
        };
        // Reading scrolls the text and leaves the caret behind.
        let shown = &pages.shown;
        if view != View::Preview && !shown.is_empty() && !shown.contains(&line) {
            place.at.line = shown.start + shown.len() / 2;
            (place.at.column, place.selected) = (1, String::new());
        }
        place
    }

    /// Without a line, the jump only brings the file to the front. A preview
    /// has no line of its own.
    fn near(&self, path: &Path, line: Option<usize>) -> bool {
        let near = |n: usize| self.view != View::Preview && n.abs_diff(self.at.line) <= NEAR;
        self.at.path == path && line.is_none_or(near)
    }
}

struct Run {
    start: Place,
    end: (PathBuf, usize),
    typed: bool,
}

#[derive(Default)]
pub(in crate::ui) struct Trail {
    pub back: Vec<Place>,
    pub forward: Vec<Place>,
    run: Option<Run>,
}

impl Trail {
    /// The next move starts from here, whatever came before it.
    pub fn settle(&mut self) {
        self.run = None;
    }

    /// The files are in another folder now.
    pub fn follow(&mut self, there: impl Fn(&Path) -> PathBuf) {
        self.settle();
        for place in self.back.iter_mut().chain(&mut self.forward) {
            place.at.path = there(&place.at.path);
        }
    }

    /// Keep the place that a jump starts from. Small moves in a row are one
    /// jump, and so are the letters typed in a search.
    pub fn jumped(&mut self, from: Place, path: &Path, line: Option<usize>, typed: bool) {
        let here = (from.at.path.clone(), from.at.line);
        let same = typed || from.near(path, line);
        let run = self.run.take();
        let start = match run.filter(|run| run.typed == typed && run.end == here) {
            Some(run) if same => run.start,
            _ => from,
        };
        if !start.near(path, line) {
            self.forward.clear();
            if self.back.last() != Some(&start) {
                if self.back.len() == PLACES {
                    self.back.remove(0);
                }
                self.back.push(start.clone());
            }
        }
        self.run = line.filter(|_| same).map(|line| Run {
            start,
            end: (path.to_owned(), line),
            typed,
        });
    }
}

impl Explorer {
    fn place(&mut self, ctx: &Context, session: usize) -> Option<Place> {
        let doc = self.docs.get(self.active?)?;
        let pages = self.pages.entry(doc.path.clone()).or_default();
        pages.prepare(doc.text());
        Some(Place::of(ctx, session, doc, pages))
    }

    /// Note the place before file `n` comes to the front, at a line if one is known.
    pub(in crate::ui) fn leave(
        &mut self,
        ctx: &Context,
        session: usize,
        n: usize,
        line: Option<usize>,
    ) {
        // A place still on its way to the screen is nowhere to return to.
        if self.jump.is_some() {
            return;
        }
        match self.place(ctx, session) {
            Some(from) => (self.trail).jumped(from, &self.docs[n].path, line, false),
            None => self.trail.forward.clear(),
        }
    }
}

impl App {
    /// Return to the place before the last jump, or go forward again.
    pub(in crate::ui) fn travel(&mut self, ctx: &Context, back: bool) {
        let session = self.desk.active;
        let ex = self.explorer.get_mut(&session).unwrap();
        let here = ex.place(ctx, session);
        let sides = (&mut ex.trail.back, &mut ex.trail.forward);
        let (from, to) = if back { sides } else { (sides.1, sides.0) };
        while let Some(place) = from.pop() {
            let path = &place.at.path;
            let seen = |h: &Place| {
                *h == place || h.view == place.view && h.near(path, Some(place.at.line))
            };
            if !self.hide_editor && here.as_ref().is_some_and(seen) {
                continue;
            }
            let n = ex.docs.iter().position(|d| d.path == *path).or_else(|| {
                let roots = &self.desk.sessions[session].folders;
                let doc = Document::open(path.clone(), roots).ok()?;
                (doc.path == *path).then(|| ex.docs.push(doc))?;
                Some(ex.docs.len() - 1)
            });
            let Some(n) = n else { continue };
            to.extend(here);
            let doc = &ex.docs[n];
            let pages = ex.pages.entry(path.clone()).or_default();
            pages.prepare(doc.text());
            // Without a caret the text field would start at the end of the page.
            let lost = pages.table.is_none()
                && TextEdit::load_state(ctx, pages.edit_id(session, path))
                    .is_none_or(|state| state.cursor.char_range().is_none());
            // Left alone, the file still has its selection and scroll position.
            if lost || Place::of(ctx, session, doc, pages) != place {
                let start = pages.jump(doc.text(), place.at.offset(doc.text()));
                pages.view = place.view;
                let page = &doc.text()[pages.range()];
                // The text may have changed since.
                let same = page[byte(page, start)..].starts_with(&place.selected);
                let letters = place.selected.chars().count();
                pages.inline_caret = Some(start..start + if same { letters } else { 0 });
            }
            // At the end of this frame.
            self.dialog_return_focus = Some(pages.edit_id(session, path));
            remember_file(&mut ex.recent_files, path);
            ex.active = Some(n);
            ex.jump = None;
            ex.close_dirty = None;
            return self.show_editor();
        }
    }
}
