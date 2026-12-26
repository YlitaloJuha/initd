//! A page that comes in over a list and goes back out. It slides a short way
//! and fades, and another page in its place comes the same way, or the other
//! way with Back.
//!
//! The page is used at the place where it is seen, from its first frame on.
//! What leaves is only what it looked like, so nothing on it answers any more.

use super::*;
use egui::{
    Color32, Id, Rect, Sense, Shape, Ui, Vec2,
    emath::GuiRounding as _,
    epaint::{ClippedShape, shape_transform::adjust_colors},
    layers::ShapeIdx,
    vec2,
};
use std::ops::Range;

/// How long a page takes to come.
pub(in crate::ui) const COME: f32 = 0.18;
/// How long it takes to go.
const GO: f32 = 0.11;
/// How far away it starts, and ends.
const WAY: f32 = 40.;

/// The way from one value to another. It ends by itself and then costs nothing.
#[derive(Clone, Copy)]
pub(in crate::ui) struct Move {
    from: f32,
    to: f32,
    /// From the first frame that asks when there is none.
    since: Option<f64>,
    lasts: f32,
}

impl Move {
    pub fn resting(at: f32) -> Self {
        Self {
            from: at,
            to: at,
            since: None,
            lasts: 0.,
        }
    }

    /// From nothing to all of it, from now on.
    pub fn new(ctx: &Context, lasts: f32) -> Self {
        Self {
            from: 0.,
            to: 1.,
            since: Some(ctx.input(|i| i.time)),
            lasts,
        }
    }

    fn passed(&self, ctx: &Context) -> f32 {
        let now = ctx.input(|i| i.time);
        self.since.map_or(0., |since| (now - since) as f32)
    }

    fn done(&self, ctx: &Context) -> bool {
        self.from == self.to || self.passed(ctx) >= self.lasts || !on(ctx)
    }

    pub fn at(&self, ctx: &Context) -> f32 {
        if self.done(ctx) {
            return self.to;
        }
        let part = ease_out(self.passed(ctx) / self.lasts);
        self.from + (self.to - self.from) * part
    }

    /// Where it is in this frame. It asks for the next one only on the way.
    pub fn step(&mut self, ctx: &Context) -> f32 {
        self.since.get_or_insert(ctx.input(|i| i.time));
        if !self.done(ctx) {
            ctx.request_repaint();
        }
        self.at(ctx)
    }
}

/// What was painted in one frame. It can be shown again but not used.
#[derive(Default)]
pub(in crate::ui) struct Still(Vec<ClippedShape>);

impl Still {
    /// Where the next thing on this layer is painted, as the start of a picture.
    pub fn mark(ui: &Ui) -> usize {
        let layer = ui.layer_id();
        ui.ctx()
            .graphics_mut(|layers| layers.entry(layer).next_idx().0)
    }

    pub fn take(&mut self, ui: &Ui, from: usize) {
        self.0.clear();
        ui.ctx().graphics(|layers| {
            let shapes = layers.get(ui.layer_id()).into_iter();
            let shapes = shapes.flat_map(|shapes| shapes.all_entries().skip(from));
            self.0.extend(shapes.cloned());
        });
    }

    pub fn clear(&mut self) {
        self.0 = vec![];
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn paint(&self, ui: &Ui, opacity: f32) {
        self.part(ui, 0..self.0.len(), 0., opacity, Rect::EVERYTHING);
    }

    fn part(&self, ui: &Ui, part: Range<usize>, aside: f32, opacity: f32, clip: Rect) {
        for old in &self.0[part] {
            let by = vec2(aside, 0.);
            let mut shape = old.shape.clone();
            shift(&mut shape, by);
            fade(&mut shape, opacity);
            let clip = clip.intersect(old.clip_rect.translate(by));
            ui.painter().with_clip_rect(clip).add(shape);
        }
    }
}

/// egui copies the whole text to move or fade it, which these two do not.
fn shift(shape: &mut Shape, by: Vec2) {
    match shape {
        Shape::Vec(shapes) => shapes.iter_mut().for_each(|shape| shift(shape, by)),
        Shape::Text(text) => text.pos += by,
        shape => shape.translate(by),
    }
}

fn fade(shape: &mut Shape, opacity: f32) {
    match shape {
        _ if opacity >= 1. => {}
        Shape::Vec(shapes) => shapes.iter_mut().for_each(|shape| fade(shape, opacity)),
        Shape::Text(text) => text.opacity_factor *= opacity,
        shape => adjust_colors(shape, move |color| {
            if *color != Color32::PLACEHOLDER {
                *color = color.gamma_multiply(opacity);
            }
        }),
    }
}

/// How much can be seen of the page itself and of what is on it. One is there before the other
/// comes, so that two texts never show through each other.
fn seen(shown: f32) -> [f32; 2] {
    [(shown * 2.).min(1.), (shown * 2. - 1.).max(0.)]
}

/// What a page looked like, and where.
#[derive(Default)]
struct Seen {
    still: Still,
    /// How much of it is around the content, which stays when the page changes.
    around: usize,
    /// How far the page was from its place, and the content from its own.
    aside: [f32; 2],
    /// How far the content had come.
    turned: f32,
}

#[derive(Default)]
pub(in crate::ui) struct Slide {
    /// The way of the page. None when there is neither a page nor a rest of one.
    here: Option<Move>,
    /// The way from one page to the next, and the side that this one comes from.
    turn: Option<(Move, f32)>,
    /// The page in the last frame.
    seen: Seen,
    /// The page before it, until it is gone.
    before: Seen,
}

impl Slide {
    /// It starts with the first frame that has the page.
    pub fn open(&mut self, ctx: &Context) {
        self.here = Some(Move {
            from: self.shown(ctx),
            to: 1.,
            since: None,
            lasts: COME,
        });
        self.turn = None;
        self.before = Seen::default();
    }

    pub fn close(&mut self, ctx: &Context) {
        let from = self.shown(ctx);
        self.here = (from > 0. && on(ctx)).then(|| Move {
            from,
            to: 0.,
            since: Some(ctx.input(|i| i.time)),
            lasts: GO,
        });
        self.turn = None;
        self.before = Seen::default();
        if self.here.is_none() {
            self.seen = Seen::default();
        }
    }

    /// Another page takes the place of this one.
    pub fn turn(&mut self, ctx: &Context, back: bool) {
        if !on(ctx) {
            return;
        }
        let side = if back { -1. } else { 1. };
        // Halfway to a page and back again goes on from there.
        let from = match &self.turn {
            Some((old, from)) if *from != side => 1. - old.at(ctx),
            _ => 0.,
        };
        let turn = Move {
            from,
            to: 1.,
            since: Some(ctx.input(|i| i.time)),
            lasts: if back { GO } else { COME },
        };
        self.turn = Some((turn, side));
        self.before = std::mem::take(&mut self.seen);
        ctx.request_repaint();
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// How much of the page is there, from 0 to 1.
    pub fn shown(&self, ctx: &Context) -> f32 {
        self.here.map_or(0., |here| here.at(ctx))
    }

    pub fn moving(&self, ctx: &Context) -> bool {
        self.here.is_some_and(|here| !here.done(ctx))
    }

    /// How long ago the page came.
    pub fn since(&self, ctx: &Context) -> f32 {
        self.here.map_or(0., |here| here.passed(ctx))
    }

    /// Whether there is a page, and not only what is left of one.
    pub fn is_open(&self) -> bool {
        self.here.is_some_and(|here| here.to == 1.)
    }

    /// Whether it was opened but had no frame yet.
    pub fn waits(&self) -> bool {
        self.here.is_some_and(|here| here.since.is_none())
    }

    /// Go on by one frame. False when there is nothing left to show.
    pub fn step(&mut self, ctx: &Context) -> bool {
        let Some(here) = &mut self.here else {
            return false;
        };
        here.step(ctx);
        if here.to == 0. && here.done(ctx) {
            self.clear();
            return false;
        }
        if let Some((turn, _)) = &mut self.turn {
            turn.step(ctx);
            if turn.done(ctx) {
                self.turn = None;
                self.before = Seen::default();
            }
        }
        true
    }

    /// How far beside its place a page is, on whole pixels, so that its text
    /// moves as one.
    fn aside(ui: &Ui, shown: f32) -> f32 {
        ((1. - shown) * WAY).round_to_pixels(ui.pixels_per_point())
    }

    /// Draw the page in `area`, as far as it has come. `around` is what stays
    /// when another page takes its place. Both get the area where the page is
    /// now. Nothing shows outside of `bounds`.
    pub fn page<T>(
        &mut self,
        ui: &mut Ui,
        [bounds, area]: [Rect; 2],
        around: impl FnOnce(&mut Ui, Rect) -> T,
        body: impl FnOnce(&mut Ui, Rect),
    ) -> T {
        let shown = self.shown(ui.ctx());
        let aside = Self::aside(ui, shown);
        let area = area.translate(vec2(aside, 0.));
        let (turned, side) = self
            .turn
            .map_or((1., 1.), |(turn, side)| (turn.at(ui.ctx()), side));
        let own = side * Self::aside(ui, turned);
        ui.shrink_clip_rect(bounds);
        let start = Still::mark(ui);
        let given = around(ui, area);
        let content = Still::mark(ui);
        ui.shrink_clip_rect(area);
        body(ui, area.translate(vec2(own, 0.)));
        self.seen.still.take(ui, start);
        self.seen.around = content - start;
        self.seen.aside = [aside, own];
        self.seen.turned = turned;
        if shown < 1. || turned < 1. {
            let end = Still::mark(ui);
            let ([page, on_it], [_, new]) = (seen(shown), seen(turned));
            ui.ctx().graphics_mut(|layers| {
                let shapes = layers.entry(ui.layer_id());
                for i in start..end {
                    let opacity = if i < content { page } else { on_it * new };
                    shapes.mutate_shape(ShapeIdx(i), |old| fade(&mut old.shape, opacity));
                }
            });
        }
        let old = &self.before;
        if turned < 1. && !old.still.is_empty() {
            let to = aside - side * Self::aside(ui, 1. - turned);
            old.still.part(
                ui,
                old.around..old.still.0.len(),
                to - old.aside[0] - old.aside[1],
                seen(shown)[1] * seen(1. - turned)[1],
                area,
            );
        }
        given
    }

    /// Draw what is left of a page that was closed. It keeps the pointer from
    /// the list that it still covers.
    pub fn leave(&self, ui: &Ui, [bounds, area]: [Rect; 2]) {
        let shown = self.shown(ui.ctx());
        let aside = Self::aside(ui, shown);
        let old = &self.seen;
        let by = aside - old.aside[0];
        let (around, all) = (old.around, old.still.0.len());
        let [page, on_it] = seen(shown);
        old.still.part(ui, 0..around, by, page, bounds);
        let on_it = on_it * seen(old.turned)[1];
        old.still.part(ui, around..all, by, on_it, bounds);
        let area = area.translate(vec2(aside, 0.)).intersect(bounds);
        ui.interact(area, Id::new("page that leaves"), Sense::CLICK);
    }
}
