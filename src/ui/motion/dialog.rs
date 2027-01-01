//! Dialogs, menus and popovers rise into place, and leave even faster.
//!
//! A screen draws a dialog with `Dialog`, and marks a popover of its own with
//! `popover`. The menus of egui are found here. What leaves is only a picture
//! of its last frame: the answer counts at once, and the picture takes no click
//! and no key.
//!
//! A question that comes in the place of another takes no answer at first, so
//! that nothing meant for the old one lands on it.

use super::*;
use egui::{
    Area, Color32, Event, Frame, LayerId, Modal, ModalResponse, Order, PointerButton, Popup, Pos2,
    RawInput, Rect, TextureId, Ui,
    accesskit::Action,
    epaint::{ClippedShape, Shape, TextureHandle},
    layers::{PaintList, ShapeIdx},
    vec2,
};

const IN: f32 = SHOW;
const OUT: f32 = TOUCH;
/// How far it comes up on its way in, in points.
const RISE: f32 = 6.;
/// How dark the window behind a dialog gets, of 255.
const DIM: u8 = 100;
/// Longer than the time between the clicks of a double-click.
pub(in crate::ui) const PAUSE: f64 = 0.4;
/// Farther than the second one lands from the first.
pub(in crate::ui) const NEAR: f32 = 24.;
/// What egui still takes for a click and not for a drag.
const CLICK: f32 = 6.;
/// Less than half of the space between two buttons.
const STAYS: f32 = 2.5;
/// The longest a key is down before it repeats.
const REPEAT: f64 = 2.;
/// The keys that answer a question.
const ANSWERS: [Key; 3] = [Key::Enter, Key::Space, Key::Escape];

/// From one amount to another.
#[derive(Clone, Copy, Default)]
struct Way {
    from: f32,
    to: f32,
    since: f64,
    seconds: f32,
}

impl Way {
    fn new(from: f32, to: f32, since: f64, seconds: f32) -> Self {
        Self {
            from,
            to,
            since,
            seconds,
        }
    }

    /// The last hundredth is not to be seen and takes no frame.
    fn at(&self, now: f64) -> f32 {
        let part = ease_out((now - self.since) as f32 / self.seconds.max(f32::EPSILON));
        if part > 0.99 {
            self.to
        } else {
            self.from + (self.to - self.from) * part
        }
    }
}

/// What was drawn in this frame, by its place in the shapes of a layer.
#[derive(Clone)]
struct Drawn {
    key: Id,
    layer: LayerId,
    from: usize,
    to: usize,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Dialog,
    /// A menu of egui, which already fades it in.
    Menu,
    /// Part of a panel. No page of the browser is behind it.
    Part,
}

/// Something in front of the window, or the picture that it leaves.
#[derive(Clone)]
struct Piece {
    key: Id,
    kind: Kind,
    shapes: Vec<ClippedShape>,
    /// Keeps the pictures in it while they are on the screen.
    _textures: Vec<TextureHandle>,
    way: Way,
    /// egui draws nothing the first time, when it only measures.
    blank: bool,
    /// It is a menu in a dialog.
    above: bool,
}

#[derive(Clone, Default)]
struct Stage {
    drawn: Vec<Drawn>,
    shown: Vec<Piece>,
    leaving: Vec<Piece>,
    dim: Way,
    /// When this was last drawn, in which size and whether with all fonts.
    time: f64,
    view: Option<(Rect, f32, bool)>,
    guard: Guard,
}

/// Runs `f` without holding a lock of egui.
fn with<R>(ctx: &Context, f: impl FnOnce(&mut Stage) -> R) -> R {
    let id = Id::new("dialogs");
    let mut stage = ctx.data_mut(|d| d.remove_temp::<Stage>(id).unwrap_or_default());
    let result = f(&mut stage);
    ctx.data_mut(|d| d.insert_temp(id, stage));
    result
}

/// A dialog in front of the window.
pub(in crate::ui) struct Dialog {
    key: Id,
    area: Area,
    frame: Option<Frame>,
    dim: u8,
    unasked: bool,
}

impl Dialog {
    /// `question` names what it is about. With another one, it is another dialog.
    pub(in crate::ui) fn new(id: Id, question: Id) -> Self {
        Self {
            key: question,
            area: Modal::default_area(id),
            frame: None,
            dim: DIM,
            unasked: false,
        }
    }

    pub(in crate::ui) fn area(mut self, area: Area) -> Self {
        self.area = area;
        self
    }

    pub(in crate::ui) fn frame(mut self, frame: Frame) -> Self {
        self.frame = Some(frame);
        self
    }

    pub(in crate::ui) fn dim(mut self, dim: u8) -> Self {
        self.dim = dim;
        self
    }

    /// It comes by itself, while the user may be doing something else.
    pub(in crate::ui) fn unasked(mut self, unasked: bool) -> Self {
        self.unasked = unasked;
        self
    }

    pub(in crate::ui) fn show<T>(
        self,
        ctx: &Context,
        content: impl FnOnce(&mut Ui) -> T,
    ) -> ModalResponse<T> {
        let key = self.key;
        let start = began(ctx);
        let (new, dim) = with(ctx, |stage| {
            stage.guard.turn(ctx, Some(key), self.unasked);
            let dim = f32::from(self.dim);
            if stage.dim.to != dim {
                let now = stage.dim.at(ctx.input(|i| i.time));
                stage.dim = Way::new(now, dim, start, IN);
            }
            let new = !stage.shown.iter().any(|piece| piece.key == key);
            let now = ctx.input(|i| i.time);
            (new, if on(ctx) { stage.dim.at(now) } else { dim })
        });
        let mut from = 0;
        let modal = Modal {
            area: self.area.fade_in(false),
            backdrop_color: Color32::from_black_alpha(dim.round() as u8),
            frame: Some(Frame::NONE),
        };
        let shown = modal.show(ctx, |ui| {
            from = mark(ui).0;
            let frame = self.frame.unwrap_or_else(|| Frame::popup(ui.style()));
            frame.show(ui, content).inner
        });
        let layer = shown.response.layer_id;
        draw(ctx, key, layer, from, Kind::Dialog);
        if new {
            // egui only measures it at first, and what is behind it still takes the keyboard.
            // In a second pass the first frame on the screen is complete.
            ctx.request_discard("A dialog came");
        }
        shown
    }
}

/// A frame shows what it will be when it reaches the screen.
fn began(ctx: &Context) -> f64 {
    ctx.input(|i| i.time - f64::from(i.predicted_dt))
}

/// Where a popover starts in the shapes of its panel.
pub(in crate::ui) fn mark(ui: &Ui) -> ShapeIdx {
    ShapeIdx(length(ui.ctx(), ui.layer_id()))
}

/// Everything that a panel has drawn since `start` is a popover.
pub(in crate::ui) fn popover(ui: &Ui, key: Id, start: ShapeIdx) {
    draw(ui.ctx(), key, ui.layer_id(), start.0, Kind::Part);
}

fn length(ctx: &Context, layer: LayerId) -> usize {
    ctx.graphics(|g| g.get(layer).map_or(0, |list| list.next_idx().0))
}

fn draw(ctx: &Context, key: Id, layer: LayerId, from: usize, kind: Kind) {
    let to = length(ctx, layer);
    let drawn = Drawn {
        key,
        layer,
        from,
        to,
        kind,
    };
    with(ctx, |stage| stage.drawn.push(drawn));
}

/// Whether a dialog or menu is on the screen, also one that leaves. A page of
/// the browser is above both, so it stays away until then.
pub(in crate::ui) fn seen(ctx: &Context) -> bool {
    with(ctx, |stage| {
        let mut pieces = stage.shown.iter().chain(&stage.leaving);
        pieces.any(|piece| piece.kind != Kind::Part)
    })
}

/// Moves what comes and goes. Called when everything in the frame is drawn, with
/// the question of the next one.
pub(in crate::ui) fn settle(ctx: &Context, next: Option<Id>) {
    with(ctx, |stage| {
        stage.guard.turn(ctx, next, false);
        stage.settle(ctx, next);
    });
}

impl Stage {
    fn settle(&mut self, ctx: &Context, next: Option<Id>) {
        let moves = on(ctx);
        let time = ctx.input(|i| i.time);
        // The last frame can be long ago, when nothing moved.
        let last = std::mem::replace(&mut self.time, time).max(began(ctx));
        let view = (
            ctx.content_rect(),
            ctx.pixels_per_point(),
            theme::letters::added(ctx),
        );
        let resized = self.view.replace(view).is_some_and(|old| old != view);
        let mut drawn = std::mem::take(&mut self.drawn);
        drawn.extend(self.menus(ctx, &drawn));
        let dialog = drawn.iter().any(|d| d.kind == Kind::Dialog);
        let mut again = false;

        let mut before = std::mem::take(&mut self.shown);
        for d in drawn {
            let known = before.iter().position(|p| p.key == d.key);
            let left = self.leaving.iter().position(|p| p.key == d.key);
            let left = left.map(|n| self.leaving.remove(n));
            let shapes = if moves { d.shapes(ctx) } else { vec![] };
            let blank = shapes.iter().all(|s| matches!(s.shape, Shape::Noop));
            let way = match known.map(|n| before.swap_remove(n)) {
                Some(piece) if !piece.blank => piece.way,
                _ => {
                    let from = left.map_or(0., |p| p.way.at(time));
                    Way::new(from, 1., began(ctx), IN)
                }
            };
            let part = way.at(time);
            if moves && part < 1. {
                again = true;
                d.pose(ctx, part);
            }
            // The answer came in this frame, and the next one is without it.
            again |= match d.kind {
                Kind::Dialog => {
                    let answered = next != Some(d.key);
                    if answered {
                        // Or a click in the next frame would still land on it.
                        ctx.request_discard("A dialog left");
                    }
                    answered
                }
                Kind::Menu => !Popup::is_id_open(ctx, d.key),
                Kind::Part => false,
            };
            self.shown.push(Piece {
                key: d.key,
                kind: d.kind,
                _textures: textures(ctx, &shapes),
                shapes,
                way,
                blank,
                above: d.kind == Kind::Menu && dialog,
            });
        }

        if moves && !resized {
            self.leaving.extend(before.into_iter().map(|mut piece| {
                piece.way = Way::new(piece.way.at(last), 0., last, OUT);
                piece
            }));
            self.leaving.retain(|piece| piece.way.at(time) > 0.);
        } else {
            self.leaving.clear();
        }
        if !dialog && self.dim.to > 0. {
            self.dim = Way::new(self.dim.at(last), 0., last, OUT);
        }
        let dim = if moves && !(resized && !dialog) {
            self.dim.at(time)
        } else {
            self.dim.to
        };
        if !dialog && dim > 0. {
            let ink = Color32::from_black_alpha(dim.round() as u8);
            let shape = Shape::rect_filled(view.0, 0., ink);
            ctx.graphics_mut(|g| g.entry(behind(Order::Middle)).add(view.0, shape));
        }
        for piece in &self.leaving {
            piece.paint(ctx, piece.way.at(time), dialog);
        }
        if again || dim != self.dim.to || !self.leaving.is_empty() {
            ctx.request_repaint();
        }
    }

    /// The menus and lists that egui has drawn, each in a layer with its name.
    fn menus(&self, ctx: &Context, drawn: &[Drawn]) -> Vec<Drawn> {
        let layers = ctx.memory(|m| m.areas().visible_layer_ids());
        let mut menus: Vec<_> = layers
            .into_iter()
            .filter(|layer| layer.order == Order::Foreground)
            .filter(|layer| {
                !drawn.iter().any(|d| d.layer == *layer)
                    // A click has closed it, and it is still there.
                    && (Popup::is_id_open(ctx, layer.id)
                        || self.shown.iter().any(|p| p.key == layer.id))
            })
            .map(|layer| Drawn {
                key: layer.id,
                layer,
                from: 0,
                to: length(ctx, layer),
                kind: Kind::Menu,
            })
            .collect();
        menus.retain(|menu| menu.to > 0);
        menus
    }
}

impl Drawn {
    fn shapes(&self, ctx: &Context) -> Vec<ClippedShape> {
        let part = self.to - self.from;
        ctx.graphics(|g| {
            let list = g
                .get(self.layer)
                .into_iter()
                .flat_map(PaintList::all_entries);
            list.skip(self.from).take(part).cloned().collect()
        })
    }

    /// Only the picture moves. What a click reaches is in its place at once.
    fn pose(&self, ctx: &Context, part: f32) {
        let (rise, ink) = (rise(ctx, part), self.kind != Kind::Menu);
        ctx.graphics_mut(|g| {
            let list = g.entry(self.layer);
            for n in self.from..self.to {
                list.mutate_shape(ShapeIdx(n), |shape| {
                    pose(shape, rise, if ink { part } else { 1. });
                });
            }
        });
    }
}

impl Piece {
    fn paint(&self, ctx: &Context, part: f32, dialog: bool) {
        let order = if self.above && dialog {
            Order::Foreground
        } else {
            Order::Middle
        };
        let rise = rise(ctx, part);
        ctx.graphics_mut(|g| {
            let list = g.entry(behind(order));
            for shape in &self.shapes {
                let mut shape = shape.clone();
                pose(&mut shape, rise, part);
                list.add(shape.clip_rect, shape.shape);
            }
        });
    }
}

/// A layer that takes no pointer. The middle one is above the panels and below
/// every dialog and menu.
fn behind(order: Order) -> LayerId {
    LayerId::new(order, Id::new("leaving"))
}

/// In whole pixels, or the text would shimmer.
fn rise(ctx: &Context, part: f32) -> f32 {
    let scale = ctx.pixels_per_point();
    (RISE * (1. - part) * scale).round() / scale
}

fn pose(shape: &mut ClippedShape, rise: f32, part: f32) {
    let by = vec2(0., rise);
    shape.clip_rect = shape.clip_rect.translate(by);
    shape.shape.translate(by);
    if part < 1. {
        fade(&mut shape.shape, part);
    }
}

/// Holds on to the pictures, as their owner lets go of them with the dialog.
fn textures(ctx: &Context, shapes: &[ClippedShape]) -> Vec<TextureHandle> {
    fn find(shape: &Shape, ids: &mut Vec<TextureId>) {
        if let Shape::Vec(shapes) = shape {
            return shapes.iter().for_each(|shape| find(shape, ids));
        }
        let id = shape.texture_id();
        if id != TextureId::default() && !ids.contains(&id) {
            ids.push(id);
        }
    }
    let mut ids = vec![];
    shapes.iter().for_each(|s| find(&s.shape, &mut ids));
    let manager = ctx.tex_manager();
    ids.retain(|id| {
        let mut manager = manager.write();
        let there = manager.meta(*id).is_some();
        if there {
            manager.retain(*id);
        }
        there
    });
    let hold = |id| TextureHandle::new(manager.clone(), id);
    ids.into_iter().map(hold).collect()
}

/// Which clicks and keys are for the question in front.
#[derive(Clone, Default)]
struct Guard {
    question: Option<Id>,
    /// It takes no click before this, and no key.
    clicks: f64,
    keys: f64,
    /// This frame drew the question. What the next one gets came meanwhile, however long it took.
    new: bool,
    /// So what came for this frame or before is not for the question.
    unseen: Option<u64>,
    /// Whether that is only for clicks near the last one.
    near: bool,
    /// The keys that were down when the question changed.
    down: Vec<Down>,
    pressed: Option<(f64, Pos2)>,
    /// A button went down on another question, and is still down.
    begun: bool,
    /// What egui has to hear in a frame of its own, after the rest.
    later: Vec<(Came, Event)>,
    /// When the first answer of this frame came.
    came: Came,
}

/// The first frame that could have heard an event. It is judged by that, also if it waits.
#[derive(Clone, Copy, Default)]
pub(in crate::ui) struct Came {
    pub(in crate::ui) frame: u64,
    pub(in crate::ui) time: f64,
}

#[derive(Clone)]
struct Down {
    key: Key,
    held: bool,
    heard: f64,
    /// Pressed again before this, it still means the same.
    until: f64,
}

impl Down {
    fn new(key: Key, heard: f64, until: f64) -> Self {
        Self {
            key,
            held: true,
            heard,
            until,
        }
    }
}

/// Takes out what is not meant for the question in front. Called before the frame. What was
/// typed before a press has its own frame first, unless they have to stay `together`.
pub(in crate::ui) fn watch(ctx: &Context, input: &mut RawInput, together: bool) {
    let now = input.time.unwrap_or_else(|| ctx.input(|i| i.time));
    // With the window on its way out there may be no next frame.
    let closes = input.viewport().close_requested();
    let from = ctx.input(|i| {
        let origin = i.pointer.press_origin()?;
        // Any move belongs to a drag that egui knows.
        let drags = i.pointer.is_decidedly_dragging();
        let at = i.pointer.latest_pos().filter(|_| drags);
        Some(at.map_or((origin, CLICK), |at| (at, 0.)))
    });
    let new = Came {
        frame: ctx.cumulative_frame_nr(),
        time: now,
    };
    with(ctx, |stage| {
        let guard = &mut stage.guard;
        if std::mem::take(&mut guard.new) {
            guard.unseen = Some(new.frame);
        }
        let later = std::mem::take(&mut guard.later);
        let (mut came, mut events): (Vec<_>, Vec<_>) = later.into_iter().unzip();
        events.append(&mut input.events);
        came.resize(events.len(), new);
        stays(&mut events);
        // One answer in a frame. The next is for what stands there then.
        let answer = events.iter().position(answers).filter(|n| {
            let more = |e| answers(e) || presses(e);
            guard.question.is_some() && events[n + 1..].iter().any(more)
        });
        // A press elsewhere takes the focus from a text box in egui before the box gets what was
        // typed first. A file closed by that press would lose it without a question.
        let press = (events.iter().position(types))
            .and_then(|n| Some(n + events[n..].iter().position(presses)?))
            .filter(|_| !together && !closes);
        let ends = [
            answer.map(|n| n + 1),
            press,
            moves_on(&events).filter(|_| !closes),
            up_after_moves(&events, from).filter(|_| !closes),
        ];
        if let Some(end) = ends.into_iter().flatten().min() {
            let later = came.split_off(end).into_iter();
            guard.later = later.zip(events.split_off(end)).collect();
            ctx.request_repaint();
        }
        let first = events.iter().position(|e| answers(e) || presses(e));
        guard.came = first.map_or(new, |n| came[n]);
        let mut came = came.into_iter();
        events.retain(|event| guard.hears(event, came.next().unwrap_or(new), now));
        let released = |event: &Event| matches!(event, Event::PointerButton { pressed: false, .. });
        if guard.begun
            && let Some(n) = events.iter().position(released)
            && let Event::PointerButton { pos, .. } = events[n]
        {
            // To egui a button that goes up elsewhere is no click.
            guard.begun = false;
            events.insert(n, Event::PointerMoved(pos + vec2(NEAR, 0.)));
        }
        input.events = events;
    });
}

/// A page or a question came or went inside the dialog. A key that is down did that, and goes
/// on repeating.
pub(in crate::ui) fn turned(ctx: &Context) {
    let time = ctx.input(|i| i.time);
    with(ctx, |stage| {
        let down = &mut stage.guard.down;
        for key in ANSWERS {
            if ctx.input(|i| i.key_down(key)) {
                down.retain(|down| down.key != key);
                down.push(Down::new(key, time, time));
            }
        }
    });
}

/// When the click or the key came that this frame hears.
pub(in crate::ui) fn came(ctx: &Context) -> Came {
    with(ctx, |stage| stage.guard.came)
}

/// Whether the main button went up already, which egui hears in the next frame.
pub(in crate::ui) fn lets_go(ctx: &Context) -> bool {
    with(ctx, |stage| {
        stage.guard.later.iter().any(|(_, e)| ends_drag(e))
    })
}

pub(super) fn ends_drag(event: &Event) -> bool {
    matches!(
        event,
        Event::PointerButton {
            button: PointerButton::Primary,
            pressed: false,
            ..
        }
    )
}

/// Where the pointer is then.
fn at(event: &Event) -> Option<Pos2> {
    match event {
        Event::PointerMoved(to) => Some(*to),
        event => button(event),
    }
}

fn button(event: &Event) -> Option<Pos2> {
    match event {
        Event::PointerButton { pos, .. } => Some(*pos),
        _ => None,
    }
}

/// A whole click with a shaky hand is one at the place of its press. In frames of their own, the
/// press and the release could be too far apart in time for egui.
fn stays(events: &mut [Event]) {
    for n in 0..events.len() {
        let (from, rest) = match events[n..].split_first_mut() {
            Some((press, rest)) if presses(press) => (button(press), rest),
            _ => continue,
        };
        let (Some(from), Some(up)) = (from, rest.iter().position(|e| button(e).is_some())) else {
            continue;
        };
        let click = &mut rest[..=up];
        let near = |e: &Event| at(e).is_none_or(|at| from.distance(at) <= CLICK);
        if !presses(&click[up]) && click.iter().all(near) {
            for event in click {
                if let Event::PointerMoved(at) | Event::PointerButton { pos: at, .. } = event {
                    *at = from;
                }
            }
        }
    }
}

/// egui looks for what is under a button where the pointer is at the end of the frame. After a
/// click on Deny that can be the button beside it, or the nearest one from between them.
fn moves_on(events: &[Event]) -> Option<usize> {
    let mut from = None;
    events.iter().position(|event| {
        let far =
            matches!((from, at(event)), (Some(from), Some(at)) if Pos2::distance(from, at) > STAYS);
        from = button(event).or(from);
        far
    })
}

/// egui knows of a drag, and of its last moves, only in a frame with the button still down.
fn up_after_moves(events: &[Event], from: Option<(Pos2, f32)>) -> Option<usize> {
    let (from, reach) = from?;
    let n = events.iter().position(|e| button(e).is_some())?;
    let far = |e: &Event| matches!(e, Event::PointerMoved(to) if from.distance(*to) > reach);
    events[..n].iter().any(far).then_some(n)
}

fn presses(event: &Event) -> bool {
    matches!(event, Event::PointerButton { pressed: true, .. })
}

/// Can change a text box that has the focus.
fn types(event: &Event) -> bool {
    use Event::{Cut, Ime, Key, Paste, Text};
    matches!(
        event,
        Text(_) | Paste(_) | Cut | Ime(_) | Key { pressed: true, .. }
    )
}

fn answers(event: &Event) -> bool {
    match event {
        Event::PointerButton { pressed, .. } => !pressed,
        event => chooses(event),
    }
}

/// Answers without the pointer.
fn chooses(event: &Event) -> bool {
    match event {
        Event::Key { key, pressed, .. } => *pressed && ANSWERS.contains(key),
        Event::AccessKitActionRequest(request) => request.action == Action::Click,
        _ => false,
    }
}

impl Guard {
    /// Another question is in front, or none.
    fn turn(&mut self, ctx: &Context, question: Option<Id>, unasked: bool) {
        if self.question == question {
            return;
        }
        let replaced = self.question.is_some() || unasked;
        // It came with the answer, and was for the same question. egui still has to hear of a
        // button that goes up.
        self.later
            .retain(|(_, event)| !chooses(event) && !presses(event));
        self.begun = self.question.is_some() && ctx.input(|i| i.pointer.any_down());
        self.question = question;
        let time = ctx.input(|i| i.time);
        let mut down = std::mem::take(&mut self.down);
        down.retain(|down| down.held && time - down.heard < REPEAT);
        self.down = ctx.input(|i| {
            let down = ANSWERS.into_iter().filter(|key| i.key_down(*key));
            // Escape twice closes two things.
            let twice = |key| if key == Key::Escape { 0. } else { PAUSE };
            down.map(|key| Down::new(key, time, time + twice(key)))
                .collect()
        });
        // One that went down in the pause is unknown to egui.
        down.retain(|old| self.down.iter().all(|new| new.key != old.key));
        self.down.extend(down);
        self.near = !replaced;
        self.new = question.is_some();
        self.unseen = None;
        if question.is_none() {
            // Whatever is behind it hears everything at once.
            (self.clicks, self.keys) = (time, time);
            return;
        }
        // Of what is behind it now.
        Popup::close_all(ctx);
        if replaced {
            (self.clicks, self.keys) = (time + PAUSE, time + PAUSE);
        } else {
            // The second click of a double-click on what has opened it.
            self.clicks = self.pressed.map_or(time, |(pressed, _)| pressed + PAUSE);
            self.keys = time;
        }
        // Without a frame soon, what the next one hears did not come during this one.
        ctx.request_repaint();
        // These came before it was there.
        ctx.input_mut(|i| i.events.retain(|event| !chooses(event)));
    }

    fn hears(&mut self, event: &Event, came: Came, now: f64) -> bool {
        let unseen = self.unseen.is_some_and(|frame| came.frame <= frame);
        let keys = came.time >= self.keys && (self.near || !unseen);
        match event {
            // Without its press, letting go is no click.
            Event::PointerButton {
                pos, pressed: true, ..
            } => {
                let near = |(_, last): (f64, Pos2)| last.distance(*pos) < NEAR;
                let early = unseen || came.time < self.clicks;
                if early && (!self.near || self.pressed.is_some_and(near)) {
                    return false;
                }
                self.pressed = Some((now, *pos));
            }
            Event::Key { key, pressed, .. } if ANSWERS.contains(key) => {
                let n = self.down.iter().position(|down| down.key == *key);
                let mut down = n.map(|n| self.down.swap_remove(n));
                let old = down.as_ref().is_some_and(|down| {
                    came.time < down.until || down.held && came.time - down.heard < REPEAT
                });
                let hears = !pressed || !old && keys;
                if !hears {
                    // It goes on repeating.
                    let until = down.as_ref().map_or(now, |down| down.until);
                    down = Some(Down::new(*key, now, until));
                }
                if let Some(mut down) = down {
                    down.held = *pressed;
                    self.down.push(down);
                }
                return hears;
            }
            Event::AccessKitActionRequest(_) => return keys || !chooses(event),
            Event::WindowFocused(false) => self.down.clear(),
            _ => {}
        }
        true
    }
}
