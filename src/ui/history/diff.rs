//! The lines of one file's diff with their numbers, and the comments between them.
use super::comments::{self, Notes};
use super::*;
use crate::{
    review::{Comment, Found, Index, Lines, Place, ROWS, Subject},
    workspace::{commit::Stamp, patch::Row},
};
use egui::{Modifiers, UiBuilder, pos2};
use std::{
    cell::{Cell, RefCell},
    ops::Range,
};

const ROW: f32 = 18.;
const DIGIT: f32 = 7.;
/// The room for the mark that adds a comment.
const PLUS: f32 = 20.;

/// What was read about one file in the background.
#[derive(Default)]
pub(super) struct Page {
    /// The file when it was read, if it is one on disk.
    pub(super) stamp: Stamp,
    pub(super) rows: Vec<Row>,
    /// What a comment on these lines is about, if they take any.
    pub(super) subject: Option<Subject>,
    /// Only for lines that can change.
    pub(super) index: Option<Index>,
    /// Where the lines of the comments are now.
    pub(super) found: Vec<Found>,
}

pub(super) struct Diff {
    pub(super) stamp: Stamp,
    rows: Vec<Row>,
    subject: Option<Subject>,
    index: Option<Index>,
    found: RefCell<Vec<Found>>,
    fresh: Cell<bool>,
    /// How many digits the numbers before and after the change need.
    digits: [usize; 2],
}

/// The chosen lines and the scroll position. They outlive a refresh.
#[derive(Default)]
pub(super) struct View {
    /// The current line, and the other end of the chosen ones.
    cursor: usize,
    anchor: usize,
    at: (Option<u32>, Option<u32>),
    /// A comment that gets the focus once it is on the screen.
    pub(super) goto: Option<u64>,
    heights: HashMap<u64, f32>,
    /// The last row of each comment.
    spots: HashMap<u64, (Lines, Option<usize>)>,
    offset: f32,
    /// The box with the focus, which stays where it is when something above it changes.
    held: Option<(u64, f32)>,
}

/// One comment between the rows.
struct Spot {
    index: usize,
    id: u64,
    /// Its last row. Without one it is listed above the first.
    row: Option<usize>,
    y: f32,
    height: f32,
}

impl Spot {
    /// The first row below it.
    fn below(&self) -> usize {
        self.row.map_or(0, |row| row + 1)
    }
}

enum At {
    Row(usize),
    /// In the comment above this row.
    Above(usize),
}

fn at(spots: &[Spot], y: f32) -> At {
    let (mut top, mut first) = (0., 0);
    for spot in spots {
        if y < spot.y {
            break;
        }
        if y < spot.y + spot.height {
            return At::Above(spot.below());
        }
        (top, first) = (spot.y + spot.height, spot.below());
    }
    At::Row(first + ((y - top) / ROW).max(0.) as usize)
}

fn top(spots: &[Spot], row: usize) -> f32 {
    let above = spots.iter().take_while(|s| s.below() <= row);
    row as f32 * ROW + above.map(|s| s.height).sum::<f32>()
}

enum Press {
    Send,
    Open,
    Comment(bool),
    /// To this row, and whether the other end stays.
    Move(Step, bool),
}

#[derive(Clone, Copy)]
enum Step {
    Rows(isize),
    First,
    Last,
}

/// What the keys do in the lines. Those with Shift or Alt come first, because a key also counts without
/// looking at them.
fn pressed(ui: &Ui, page: isize) -> Vec<Press> {
    use egui::Key::*;
    let mut keys = vec![];
    ui.input_mut(|i| {
        if i.consume_key(Modifiers::COMMAND, Enter) || i.consume_key(Modifiers::CTRL, Enter) {
            keys.push(Press::Send);
        }
        if i.consume_key(Modifiers::NONE, Enter) || i.consume_key(Modifiers::NONE, Space) {
            keys.push(Press::Open);
        }
        for (key, back) in [(ArrowUp, true), (ArrowDown, false)] {
            for _ in 0..i.count_and_consume_key(Modifiers::ALT, key) {
                keys.push(Press::Comment(back));
            }
        }
        for (key, step) in [
            (ArrowUp, Step::Rows(-1)),
            (ArrowDown, Step::Rows(1)),
            (PageUp, Step::Rows(-page)),
            (PageDown, Step::Rows(page)),
            (Home, Step::First),
            (End, Step::Last),
        ] {
            for (modifiers, extend) in [(Modifiers::SHIFT, true), (Modifiers::NONE, false)] {
                for _ in 0..i.count_and_consume_key(modifiers, key) {
                    keys.push(Press::Move(step, extend));
                }
            }
        }
    });
    keys
}

impl View {
    /// Keeps the current line when its file was read again.
    fn renew(&mut self, rows: &[Row]) {
        self.spots.clear();
        let same = rows
            .iter()
            .position(|r| r.numbered() && (r.old, r.new) == self.at);
        let same = same.or_else(|| {
            let new = self.at.1?;
            rows.iter().position(|r| r.new == Some(new))
        });
        let first = || rows.iter().position(Row::numbered);
        self.cursor = same.or_else(first).unwrap_or_default();
        self.anchor = self.cursor;
    }

    fn go(&mut self, rows: &[Row], row: usize) {
        self.cursor = row;
        self.at = rows.get(row).map_or((None, None), |r| (r.old, r.new));
    }

    fn chosen(&self) -> (usize, usize) {
        (self.cursor.min(self.anchor), self.cursor.max(self.anchor))
    }

    /// The comments on this file from top to bottom.
    fn place(&mut self, diff: &Diff, list: &[Comment], subject: &Subject) -> Vec<Spot> {
        let own = list.iter().enumerate();
        let own = own.filter(|(_, c)| c.subject.same(subject));
        let mut spots: Vec<_> = own
            .map(|(index, c)| {
                let known = self.spots.get(&c.id).filter(|(lines, _)| *lines == c.lines);
                let row = known.map_or_else(|| c.lines.end(&diff.rows), |(_, row)| *row);
                self.spots.insert(c.id, (c.lines, row));
                Spot {
                    index,
                    id: c.id,
                    row: row.filter(|_| c.place == Place::Shown),
                    y: 0.,
                    height: self.heights.get(&c.id).copied().unwrap_or(48.),
                }
            })
            .collect();
        spots.sort_by_key(Spot::below);
        let mut above = 0.;
        for spot in &mut spots {
            spot.y = spot.below() as f32 * ROW + above;
            above += spot.height;
        }
        spots
    }
}

impl Diff {
    pub(super) fn new(page: Page) -> Self {
        let rows = page.rows;
        let digits = [|r: &Row| r.old, |r: &Row| r.new].map(|side| {
            let last = rows.iter().rev().find_map(side);
            last.map_or(0, |n| n.to_string().len())
        });
        Self {
            stamp: page.stamp,
            rows,
            subject: page.subject,
            index: page.index,
            found: RefCell::new(page.found),
            fresh: Cell::new(true),
            digits,
        }
    }

    /// Takes over where the comments are now, once for each time the file was read. False when
    /// one of them was written meanwhile, so that its lines were not looked up.
    pub(super) fn settle(&self, view: &mut View, notes: Option<&mut Notes>) -> bool {
        if !self.fresh.take() {
            return true;
        }
        view.renew(&self.rows);
        let (Some(notes), Some(subject)) = (notes, &self.subject) else {
            return true;
        };
        if subject.past().is_some() {
            return true;
        }
        let found = self.found.take();
        let mut known = true;
        for c in notes.list.iter_mut().filter(|c| c.subject.same(subject)) {
            let Some(found) = found.iter().find(|f| f.id == c.id) else {
                known = false;
                continue;
            };
            notes.changed |= c.moved(found);
            c.rebase(subject, &self.rows, self.index.as_ref());
        }
        known
    }

    /// The room for the numbers, which stay in place when the text scrolls sideways.
    fn gutter(&self) -> f32 {
        let width = |digits: usize| {
            if digits == 0 {
                0.
            } else {
                digits as f32 * DIGIT + 8.
            }
        };
        self.digits.into_iter().map(width).sum()
    }

    /// The farthest row on the way to another one that is in the same block of changes.
    fn reach(&self, from: usize, to: usize) -> usize {
        let numbered = |n: &usize| self.rows.get(*n).is_some_and(Row::numbered);
        if to < from {
            (to.max(from.saturating_sub(ROWS - 1))..=from)
                .rev()
                .take_while(numbered)
                .last()
        } else {
            (from..=to.min(from + ROWS - 1)).take_while(numbered).last()
        }
        .unwrap_or(from)
    }

    fn step(&self, from: usize, step: Step) -> usize {
        let numbered = |n: &usize| self.rows[*n].numbered();
        let all = 0..self.rows.len();
        let end = |back: bool| {
            if back {
                all.clone().find(numbered)
            } else {
                all.clone().rfind(numbered)
            }
        };
        let to = match step {
            Step::First => end(true),
            Step::Last => end(false),
            Step::Rows(n) if n < 0 => {
                let to = from.saturating_sub(n.unsigned_abs());
                (0..=to).rfind(numbered).or_else(|| end(true))
            }
            Step::Rows(n) => {
                let to = (from + n.unsigned_abs()).min(all.end);
                (to..all.end).find(numbered).or_else(|| end(false))
            }
        };
        to.unwrap_or(from)
    }

    /// Opens the comment on the chosen lines, or adds one.
    fn comment(&self, view: &mut View, notes: &mut Notes, spots: &[Spot], subject: &Subject) {
        let (from, to) = view.chosen();
        let chosen = self.rows.get(from..=to).unwrap_or_default();
        if notes.locked || chosen.is_empty() || !chosen.iter().all(Row::numbered) {
            return;
        }
        let mut here = spots.iter().filter(|s| s.row == Some(to));
        let same = here.find(|s| from == to || notes.list[s.index].rows() == chosen.len());
        view.goto = if let Some(spot) = same {
            Some(spot.id)
        } else if notes.full() {
            None
        } else {
            let c = Comment::new(subject.clone(), &self.rows, self.index.as_ref(), from, to);
            let id = c.id;
            notes.list.push(c);
            Some(id)
        };
    }

    /// What a screen reader says about the chosen lines.
    fn name(&self, view: &View) -> String {
        let (from, to) = view.chosen();
        let Some(row) = self.rows.get(view.cursor).filter(|r| r.numbered()) else {
            return "Lines".into();
        };
        let mut lines = Lines::of(&self.rows[from..=to]).name();
        lines[..1].make_ascii_uppercase();
        let kind = match (row.old, row.new) {
            (None, _) => "added",
            (_, None) => "removed",
            _ => "unchanged",
        };
        let text = row.text.get(1..).unwrap_or_default().trim();
        format!("{lines}, {kind}, {}", model::short(text, 200))
    }

    pub(super) fn show(
        &self,
        ui: &mut Ui,
        key: impl std::hash::Hash,
        view: &mut View,
        notes: Option<&mut Notes>,
    ) {
        ui.spacing_mut().item_spacing.y = 0.;
        let mut notes = notes.zip(self.subject.as_ref());
        let spots = notes.as_ref();
        let spots = spots.map_or_else(Vec::new, |(notes, s)| view.place(self, notes.list, s));
        let height = self.rows.len() as f32 * ROW + spots.iter().map(|s| s.height).sum::<f32>();
        let mut area = ScrollArea::both()
            .id_salt(("diff", key))
            .auto_shrink([false, false]);
        if let Some((id, y)) = view.held
            && let Some(spot) = spots.iter().find(|s| s.id == id)
            && spot.y != y
        {
            area = area.vertical_scroll_offset((view.offset + spot.y - y).max(0.));
        }
        let output = area.show_viewport(ui, |ui, seen| {
            ui.set_height(height);
            let count = self.rows.len();
            let bound = |y: f32, more: usize| match at(&spots, y) {
                At::Row(row) => (row + more).min(count),
                At::Above(row) => row,
            };
            let rows = bound(seen.min.y, 0)..bound(seen.max.y, 1);
            self.rows(ui, view, &spots, rows.clone(), notes.is_some());
            if let Some((notes, subject)) = &mut notes {
                self.comments(ui, view, notes, &spots, rows, subject);
            }
        });
        view.offset = output.state.offset.y;
    }

    fn rows(&self, ui: &mut Ui, view: &View, spots: &[Spot], rows: Range<usize>, taking: bool) {
        let gutter = self.gutter() + if taking { PLUS } else { 0. };
        let origin = ui.max_rect().left_top();
        let clip = ui.clip_rect();
        let lines = lines_id(ui);
        let active =
            taking && (ui.memory(|m| m.has_focus(lines)) || ui.ctx().is_being_dragged(lines));
        let (from, to) = view.chosen();
        let mut y = origin.y + top(spots, rows.start);
        let mut spots = spots
            .iter()
            .skip_while(|s| s.below() <= rows.start)
            .peekable();
        let mut numbers = vec![];
        for (n, row) in self.rows.iter().enumerate().take(rows.end).skip(rows.start) {
            while let Some(spot) = spots.next_if(|s| s.below() <= n) {
                y += spot.height;
            }
            let ink = match row.text.as_bytes().first() {
                Some(b'+') => colors().good,
                Some(b'-') => colors().red,
                Some(b'@' | b' ') => colors().fg,
                _ => colors().muted,
            };
            let rect = Rect::from_min_size(pos2(origin.x, y), vec2(ui.max_rect().width(), ROW));
            let across = Rect::from_x_y_ranges(clip.x_range(), rect.y_range());
            if active && (from..=to).contains(&n) {
                ui.painter().rect_filled(across, 0., colors().select);
            }
            let place = UiBuilder::new()
                .id_salt(("row", n))
                .max_rect(rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center));
            ui.scope_builder(place, |ui| {
                ui.spacing_mut().item_spacing.x = 0.;
                // Keep the original indentation on a common left margin.
                ui.add_space(gutter);
                let text = RichText::new(&row.text).monospace().size(12.).color(ink);
                ui.add(egui::Label::new(text).extend());
            });
            numbers.push((y, row));
            y += ROW;
        }
        // Drawn over the text, which can be scrolled below them.
        let p = ui.painter();
        let area = Rect::from_min_size(clip.left_top(), vec2(gutter, clip.height()));
        p.rect_filled(area, 0., colors().bar);
        for (y, row) in numbers {
            let mut right = clip.left() - 8.;
            for (digits, number) in self.digits.into_iter().zip([row.old, row.new]) {
                if digits == 0 {
                    continue;
                }
                right += digits as f32 * DIGIT + 8.;
                if let Some(n) = number {
                    let font = FontId::monospace(11.);
                    let at = pos2(right, y + ROW / 2.);
                    p.text(at, Align2::RIGHT_CENTER, n, font, colors().faint);
                }
            }
        }
    }

    /// The marks beside the numbers, the keys, and the comments between the rows.
    fn comments(
        &self,
        ui: &mut Ui,
        view: &mut View,
        notes: &mut Notes,
        spots: &[Spot],
        rows: Range<usize>,
        subject: &Subject,
    ) {
        let origin = ui.max_rect().top();
        let clip = ui.clip_rect();
        let gutter = self.gutter() + PLUS;
        let lines = lines_id(ui);
        let row_at = |y: f32| match at(spots, y - origin) {
            At::Row(row) if self.rows.get(row).is_some_and(Row::numbered) => Some(row),
            _ => None,
        };
        let across = |row: usize| {
            let y = origin + top(spots, row);
            Rect::from_x_y_ranges(clip.x_range(), y..=y + ROW)
        };
        for spot in spots {
            let Some(last) = spot.row else { continue };
            let first = (last + 1).saturating_sub(notes.list[spot.index].rows());
            for row in first.max(rows.start)..(last + 1).min(rows.end) {
                let x = clip.left() + gutter - 1.;
                let edge = Stroke::new(2_f32, colors().accent);
                ui.painter().vline(x, across(row).y_range(), edge);
            }
        }

        let mut open = false;
        let mut go = None;
        if self.rows.iter().any(Row::numbered) {
            if ui.memory(|m| m.has_focus(lines)) {
                let arrows = egui::EventFilter {
                    vertical_arrows: true,
                    ..Default::default()
                };
                ui.memory_mut(|m| m.set_focus_lock_filter(lines, arrows));
                // Before the lines see Enter, which would count as a click.
                let page = (clip.height() / ROW) as isize - 1;
                for key in pressed(ui, page.max(1)) {
                    match key {
                        Press::Send => notes.send = true,
                        Press::Open => open = true,
                        Press::Comment(back) => {
                            // The one on this line was just left, so it is the last choice.
                            let here = |s: &&Spot| s.row == Some(view.cursor);
                            let above = |s: &&Spot| s.below() <= view.cursor;
                            let next = if back {
                                spots.iter().rfind(above)
                            } else {
                                spots.iter().find(|s| !above(s) && !here(s))
                            };
                            let next = next.or_else(|| spots.iter().find(here));
                            view.goto = next.map(|s| s.id).or(view.goto);
                        }
                        Press::Move(step, extend) => {
                            let to = self.step(view.cursor, step);
                            if extend {
                                view.go(&self.rows, self.reach(view.anchor, to));
                            } else {
                                view.go(&self.rows, to);
                                view.anchor = to;
                            }
                            go = Some(view.cursor);
                        }
                    }
                }
            }
            let area = Rect::from_min_size(clip.left_top(), vec2(gutter, clip.height()));
            let resp = ui.interact(area, lines, Sense::click_and_drag());
            let pointer = resp.interact_pointer_pos();
            if resp.drag_started()
                && let Some(from) = ui.input(|i| i.pointer.press_origin())
                && let Some(row) = row_at(from.y)
            {
                view.go(&self.rows, row);
                view.anchor = row;
            }
            if resp.dragged()
                && let Some(at) = pointer
            {
                let past = (clip.top() - at.y).max(0.) - (at.y - clip.bottom()).max(0.);
                if past != 0. {
                    ui.scroll_with_delta(vec2(0., past.clamp(-ROW, ROW)));
                    ui.ctx().request_repaint();
                }
                if let Some(row) = row_at(at.y.clamp(clip.top(), clip.bottom() - 1.)) {
                    view.go(&self.rows, self.reach(view.anchor, row));
                }
            }
            open |= resp.drag_stopped();
            if resp.clicked() {
                match pointer.map(|at| row_at(at.y)) {
                    Some(Some(row)) if ui.input(|i| i.modifiers.shift) => {
                        view.go(&self.rows, self.reach(view.anchor, row));
                        open = true;
                    }
                    Some(Some(row)) => {
                        view.go(&self.rows, row);
                        view.anchor = row;
                        open = true;
                    }
                    Some(None) => {}
                    // From a screen reader, without a pointer.
                    None => open = true,
                }
            }
            if resp.gained_focus() && !(rows.start..rows.end).contains(&view.cursor) {
                let first = rows.clone().find(|n| self.rows[*n].numbered());
                view.go(&self.rows, first.unwrap_or(view.cursor));
                view.anchor = view.cursor;
            }
            if resp.has_focus() {
                let edge = Stroke::new(1.5_f32, colors().accent);
                let inside = egui::StrokeKind::Inside;
                let rect = across(view.cursor);
                ui.painter().rect_stroke(rect, 2., edge, inside);
            }
            let name = self.name(view);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
            if resp.has_focus() {
                // The focus stays while the line changes, so that has to be said.
                ui.ctx().accesskit_node_builder(lines, |node| {
                    node.set_live(egui::accesskit::Live::Polite);
                });
            }
            let hover = ui.ctx().pointer_hover_pos();
            let hover = hover.filter(|_| ui.rect_contains_pointer(clip) && !resp.dragged());
            let hover = hover.and_then(|at| row_at(at.y));
            let hover = hover.or(resp.has_focus().then_some(view.cursor));
            if let Some(row) = hover.filter(|_| !notes.locked && !notes.full()) {
                let center = pos2(area.right() - PLUS / 2., across(row).center().y);
                let place = Rect::from_center_size(center, vec2(15., 15.));
                ui.painter().rect_filled(place, 4., colors().accent);
                let ink = Stroke::new(1.5_f32, colors().canvas);
                ui.painter()
                    .hline(center.x - 4.0..=center.x + 4., center.y, ink);
                ui.painter()
                    .vline(center.x, center.y - 4.0..=center.y + 4., ink);
            }
        }
        if let Some(row) = go {
            let still = egui::style::ScrollAnimation::none();
            ui.scroll_to_rect_animation(across(row), None, still);
        }
        if open {
            self.comment(view, notes, spots, subject);
        }

        view.held = None;
        let mut gone = None;
        for spot in spots {
            let field = comments::field(spot.id);
            let focused = ui.memory(|m| m.has_focus(field));
            let goto = view.goto == Some(spot.id);
            let place = Rect::from_min_size(
                pos2(clip.left() + gutter + 6., origin + spot.y),
                vec2((clip.width() - gutter - 22.).clamp(120., 720.), spot.height),
            );
            // The one with the focus is always there, or it would lose it.
            if !focused && !goto && !clip.intersects(place) {
                continue;
            }
            if goto {
                view.goto = None;
                let still = egui::style::ScrollAnimation::none();
                ui.scroll_to_rect_animation(place.expand2(vec2(0., ROW)), None, still);
                if let Some(row) = spot.row {
                    view.go(&self.rows, row);
                    view.anchor = row;
                }
            }
            let place_ui = UiBuilder::new()
                .id_salt(("comment", spot.id))
                .max_rect(place);
            let mut child = ui.new_child(place_ui);
            let exit = notes.edit(&mut child, spot.index, goto);
            let height = child.min_rect().height().ceil() + 8.;
            if view.heights.insert(spot.id, height) != Some(height) {
                ui.ctx().request_repaint();
            }
            if focused || goto {
                view.held = Some((spot.id, spot.y));
            }
            match exit {
                None => continue,
                Some(comments::Exit::Next(back)) => {
                    let n = spots
                        .iter()
                        .position(|s| s.id == spot.id)
                        .unwrap_or_default();
                    let next = if back { n.checked_sub(1) } else { Some(n + 1) };
                    view.goto = next.and_then(|n| spots.get(n)).map(|s| s.id);
                    continue;
                }
                Some(comments::Exit::Delete) => gone = Some(spot.index),
                Some(comments::Exit::Lines) => {}
            }
            view.held = None;
            ui.memory_mut(|m| m.request_focus(lines));
        }
        if let Some(index) = gone {
            notes.list.remove(index);
            notes.edited = true;
        }
    }
}

/// The numbers are one stop for Tab, whatever row is the current one.
fn lines_id(ui: &Ui) -> egui::Id {
    ui.id().with("lines")
}
