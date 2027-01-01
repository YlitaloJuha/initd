//! Moving a row to another place in its list. The row lifts and follows the
//! pointer, the others open a gap where it will land, and on release it glides
//! into it. Escape or a drop beside the list puts it back.
//!
//! A list makes a `Reorder` in every frame, draws its rows in `rows` order at
//! their `shift`, and changes its own order when a row is `dropped`.

use super::*;
use egui::{
    Color32, CursorIcon, Event, Id, PointerButton, Pos2, Rect, Response, Sense, Ui, Vec2,
    emath::lerp, epaint::Shadow,
};
use std::ops::Range;

/// How long a row takes to reach its place.
const GLIDE: f32 = 0.16;
/// How far beside the list a row can still be dropped.
const NEAR: f32 = 48.;

/// The sense of a grip, which is only there to drag its row.
pub(in crate::ui) fn grip(ui: &Ui, rect: Rect, row: Id) -> Response {
    ui.interact(rect, row, Sense::drag())
}

/// The sense of a row that also answers to a click.
pub(in crate::ui) fn row(ui: &Ui, rect: Rect, row: Id) -> Response {
    ui.interact(rect, row, Sense::click_and_drag())
}

#[derive(Clone, Copy)]
pub(in crate::ui) enum Axis {
    Sideways = 0,
    Down = 1,
}

/// Positions are measured along `axis`, in screen coordinates.
pub(in crate::ui) struct Layout {
    pub axis: Axis,
    /// Leading edge of the first row.
    pub start: f32,
    /// Distance between consecutive rows, including the gap.
    pub step: f32,
    /// Visible part of the list that accepts a drop.
    pub area: Rect,
}

#[derive(Clone, Copy)]
struct Glide {
    from: f32,
    to: f32,
    since: f64,
}

impl Glide {
    fn resting(at: f32) -> Self {
        Self {
            from: at,
            to: at,
            since: f64::NEG_INFINITY,
        }
    }

    fn done(&self, now: f64) -> bool {
        now - self.since >= f64::from(GLIDE)
    }

    fn at(&self, now: f64) -> f32 {
        if self.done(now) {
            return self.to;
        }
        lerp(
            self.from..=self.to,
            ease_out((now - self.since) as f32 / GLIDE),
        )
    }

    fn aim(&mut self, to: f32, now: f64) {
        if (self.to - to).abs() > 0.5 {
            *self = Self {
                from: self.at(now),
                to,
                since: now,
            };
        }
    }
}

#[derive(Clone, Copy)]
struct Drag {
    row: Id,
    /// Where the pointer holds the row.
    hold: f32,
    /// Where the pointer was last. egui forgets it outside the window.
    at: Pos2,
}

/// Kept from frame to frame only while something moves.
#[derive(Clone)]
struct State {
    pass: u64,
    step: f32,
    drag: Option<Drag>,
    /// The rows on top of the others.
    raised: Vec<Id>,
    lift: Glide,
    /// Every row with its distance from the start of the list.
    rows: Vec<(Id, Glide)>,
}

/// The list that has a row in the air.
#[derive(Clone, Copy)]
struct Live {
    list: Id,
    pass: u64,
    at: Pos2,
    cancel: bool,
}

fn live(ctx: &Context) -> Option<Live> {
    ctx.data(|d| d.get_temp::<Live>(Id::new("reorder")))
        .filter(|live| live.pass + 1 >= ctx.cumulative_pass_nr())
}

/// What ends a drag besides letting go in the window. Called before the frame.
///
/// Escape and another window in front put the row back. Escape is taken out, as
/// egui and the screens would also stop, close or leave something. `down` asks
/// the system for the main button, because the window hears nothing of a button
/// that goes up right after the pointer has left.
pub(in crate::ui) fn watch(ctx: &Context, input: &mut egui::RawInput, down: impl FnOnce() -> bool) {
    let Some(live) = live(ctx) else {
        return;
    };
    let mut gone = ctx.input(|i| i.pointer.latest_pos()).is_none();
    let mut cancel = false;
    // Then the row is dropped, whatever comes after that.
    let mut up = super::dialog::lets_go(ctx);
    input.events.retain(|event| {
        up |= super::dialog::ends_drag(event);
        match event {
            Event::PointerGone => gone = true,
            Event::PointerMoved(_) | Event::PointerButton { .. } => gone = false,
            Event::WindowFocused(false) => cancel |= !up,
            Event::Key {
                key: Key::Escape,
                pressed: true,
                ..
            } if !up => {
                cancel = true;
                return false;
            }
            _ => {}
        }
        true
    });
    if gone && !up && !down() {
        input.events.push(Event::PointerButton {
            pos: live.at,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: input.modifiers,
        });
    }
    if cancel {
        let live = Live {
            cancel: true,
            ..live
        };
        ctx.data_mut(|d| d.insert_temp(Id::new("reorder"), live));
    }
}

pub(in crate::ui) struct Reorder {
    list: Id,
    axis: usize,
    raised: Range<usize>,
    dropped: Option<(usize, usize)>,
    now: f64,
    state: State,
}

impl Reorder {
    /// `rows` are the ids of what is dragged. An id must stay with its row when others come
    /// and go, or the drag ends. `moves` tells for a row and its new place what
    /// goes along with it and where that begins afterwards.
    pub(in crate::ui) fn new(
        ui: &Ui,
        list: Id,
        layout: Layout,
        rows: &[Id],
        moves: impl Fn(usize, usize) -> (Range<usize>, usize),
    ) -> Self {
        let Layout {
            axis,
            start,
            step,
            area,
        } = layout;
        let ctx = ui.ctx();
        let axis = axis as usize;
        let (now, pass) = (ctx.input(|i| i.time), ctx.cumulative_pass_nr());
        let slot = |n: usize| n as f32 * step;
        let resting = || State {
            pass,
            step,
            drag: None,
            raised: vec![],
            lift: Glide::resting(0.),
            rows: (rows.iter().enumerate())
                .map(|(n, &row)| (row, Glide::resting(slot(n))))
                .collect(),
        };
        let mut state = ctx
            .data_mut(|d| {
                let state = d.get_temp::<State>(list);
                d.remove::<State>(list);
                state
            })
            .filter(|s| s.pass + 1 >= pass)
            .unwrap_or_else(resting);
        // A list that grows or shrinks also shifts on the screen. Its rows are
        // then in place at once, or they would jump away first.
        let same = state.rows.len() == rows.len() && state.step == step;
        let known = std::mem::take(&mut state.rows);
        let unchanged = known.iter().map(|(id, _)| id).eq(rows);
        state.rows = (rows.iter().enumerate())
            .map(|(n, &row)| {
                let known = known.iter().find(|(id, _)| *id == row);
                let at = known.filter(|_| same || state.raised.contains(&row));
                (row, at.map_or(Glide::resting(slot(n)), |(_, at)| *at))
            })
            .collect();
        state.pass = pass;
        state.step = step;

        let place = |id: Id| rows.iter().position(|&row| row == id);
        let pointer = ctx.input(|i| i.pointer.clone());
        if let Some(n) = ctx.drag_started_id().and_then(place)
            && pointer.primary_down()
            && let Some(at) = pointer.press_origin()
        {
            state.drag = Some(Drag {
                row: rows[n],
                hold: at[axis] - start - state.rows[n].1.at(now),
                at,
            });
        }
        let cancel = live(ctx).is_some_and(|live| live.list == list && live.cancel);
        let mut raised = None;
        let mut target = None;
        let mut dropped = None;
        if let Some(Drag { row, hold, at }) = state.drag.take() {
            let at = pointer.interact_pos().unwrap_or(at);
            let released = ctx.drag_stopped_id() == Some(row) && pointer.primary_released();
            if cancel {
                ctx.stop_dragging();
            } else if let Some(n) = place(row)
                // What was on the screen when the button went up no longer holds.
                && (ctx.is_being_dragged(row) || (released && unchanged))
            {
                let block = moves(n, n).0;
                let clip = ui.clip_rect();
                let last = (clip.max[axis] - start).min(slot(rows.len())) - slot(block.len());
                let head = (at[axis] - hold - start - slot(n - block.start))
                    .min(last)
                    .max(clip.min[axis] - start)
                    .max(0.);
                let near = area.expand(NEAR).contains(at);
                let first = (head / step).round() as usize;
                let to = if !near || first == block.start {
                    n
                } else if first < block.start {
                    first
                } else {
                    (first + block.len() - 1).min(rows.len() - 1)
                };
                let (block, begin) = moves(n, to);
                for i in block.clone() {
                    state.rows[i].1 = Glide::resting(head + slot(i - block.start));
                }
                state.raised = rows[block.clone()].to_vec();
                if released {
                    dropped = (begin != block.start).then_some((n, to));
                } else {
                    state.drag = Some(Drag { row, hold, at });
                    raised = Some(block.clone());
                    ctx.set_cursor_icon(CursorIcon::Grabbing);
                    if near {
                        let above = (clip.min[axis] - at[axis]).max(0.);
                        let below = (at[axis] - clip.max[axis]).max(0.);
                        let more = [
                            start < clip.min[axis] - 0.5,
                            start + slot(rows.len()) > clip.max[axis] + 0.5,
                        ];
                        let past = above * f32::from(more[0]) - below * f32::from(more[1]);
                        if past != 0. {
                            let mut delta = Vec2::ZERO;
                            delta[axis] = past.clamp(-6., 6.);
                            ui.scroll_with_delta(delta);
                        }
                    }
                }
                target = Some((block, begin));
            }
        }
        // Where a row is once this drop is done.
        let settled = |i: usize| match &target {
            Some((block, begin)) if block.contains(&i) => begin + i - block.start,
            Some((block, begin)) => {
                let rest = if i < block.start { i } else { i - block.len() };
                rest + if rest < *begin { 0 } else { block.len() }
            }
            None => i,
        };
        for (i, (_, glide)) in state.rows.iter_mut().enumerate() {
            if raised.as_ref().is_none_or(|block| !block.contains(&i)) {
                glide.aim(slot(settled(i)), now);
            }
        }
        state.lift.aim(f32::from(state.drag.is_some()), now);
        if !on(ctx) {
            for glide in state.rows.iter_mut().map(|(_, glide)| glide) {
                *glide = Glide::resting(glide.to);
            }
            state.lift = Glide::resting(state.lift.to);
        }

        let glides = state.rows.iter().map(|(_, glide)| glide);
        let moving = glides.chain([&state.lift]).any(|glide| !glide.done(now));
        if moving {
            ctx.request_repaint();
        }
        if moving || state.drag.is_some() {
            ctx.data_mut(|d| d.insert_temp(list, state.clone()));
        } else {
            state.raised.clear();
        }
        ctx.data_mut(|d| {
            let id = Id::new("reorder");
            if let Some(Drag { at, .. }) = state.drag {
                let live = Live {
                    list,
                    pass,
                    at,
                    cancel: false,
                };
                d.insert_temp(id, live);
            } else if d.get_temp::<Live>(id).is_some_and(|live| live.list == list) {
                d.remove::<Live>(id);
            }
        });
        let mut on_top = (0..rows.len()).filter(|&i| state.raised.contains(&rows[i]));
        let first = on_top.next();
        let raised = first.map_or(0..0, |first| first..on_top.next_back().unwrap_or(first) + 1);
        Self {
            list,
            axis,
            raised,
            dropped,
            now,
            state,
        }
    }

    /// The row that was let go in this frame and its new place.
    pub(in crate::ui) fn dropped(&self) -> Option<(usize, usize)> {
        self.dropped
    }

    /// The rows in the order to draw them. What is lifted comes last, on top.
    pub(in crate::ui) fn rows(&self) -> impl Iterator<Item = usize> + use<> {
        let raised = self.raised.clone();
        let others = (0..self.state.rows.len()).filter({
            let raised = raised.clone();
            move |i| !raised.contains(i)
        });
        others.chain(raised)
    }

    /// Whether the pointer holds this row.
    pub(in crate::ui) fn held(&self, i: usize) -> bool {
        self.state.drag.is_some() && self.raised.contains(&i)
    }

    /// The pointer over a row that shows `free` while nothing holds it.
    pub(in crate::ui) fn cursor(&self, i: usize, free: CursorIcon) -> CursorIcon {
        if self.held(i) {
            CursorIcon::Grabbing
        } else {
            free
        }
    }

    /// How far a row is from the place that it has in the list.
    pub(in crate::ui) fn shift(&self, i: usize) -> Vec2 {
        let mut shift = Vec2::ZERO;
        shift[self.axis] = self.state.rows[i].1.at(self.now) - i as f32 * self.state.step;
        shift
    }

    /// How high the raised rows are, from 0 in the list to 1 in the air.
    pub(in crate::ui) fn lift(&self) -> f32 {
        self.state.lift.at(self.now)
    }

    /// The shadow and the ground below a lifted row, drawn before the row.
    pub(in crate::ui) fn ground(&self, ui: &Ui, i: usize, mut rect: Rect, fill: Color32) {
        if i != self.raised.start || self.raised.is_empty() {
            return;
        }
        rect.max[self.axis] += (self.raised.len() - 1) as f32 * self.state.step;
        let dark = if ui.visuals().dark_mode { 120. } else { 46. };
        let shadow = Shadow {
            offset: [0, 2],
            blur: 10,
            spread: 0,
            color: Color32::from_black_alpha((dark * self.lift()) as u8),
        };
        ui.painter().add(shadow.as_shape(rect, 6));
        ui.painter().rect_filled(rect, 6., fill);
    }

    /// Lets the rows glide when something else than a drag changes their order.
    /// `moved` passes over the others. Call it before the change.
    pub(in crate::ui) fn glide(&self, ctx: &Context, moved: Range<usize>) {
        if on(ctx) {
            let mut state = self.state.clone();
            state.raised = state.rows[moved].iter().map(|(row, _)| *row).collect();
            ctx.data_mut(|d| d.insert_temp(self.list, state));
        }
    }
}
