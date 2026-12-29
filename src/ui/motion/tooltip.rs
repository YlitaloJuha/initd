//! One tooltip for all buttons. It waits before the first one. From there it
//! glides to the neighbours and takes the width of the new text.
//!
//! A button only says what to show, with [`Tip::tip`]. The box is painted once at
//! the end of the pass. It is no widget, so it can never take the pointer.

use super::*;
use egui::{
    Event, Frame, Id, LayerId, Order, Pos2, Rect, Response, Vec2, emath::GuiRounding, pos2,
};

/// From one button to the next.
const GLIDE: f32 = 0.12;
/// How long the pointer can be between two buttons before the first wait is back.
const PAUSE: f32 = 0.2;
/// As far as it glides. A button further away gets the box in its place at once.
const NEAR: f32 = 60.;
/// As far as the pointer can be from a button while the box waits for the next.
const REACH: f32 = 16.;
/// Between a button and its box, as in egui.
const GAP: f32 = 4.;
/// The most that a free place may be away from the button.
const FAR: f32 = 24.;
/// A hand that rests on the mouse is not a move.
const STILL: f32 = 4.;

pub(in crate::ui) trait Tip {
    /// Shows a short text beside this button, or another control, while the
    /// pointer is on it. A second text goes below the first.
    fn tip(self, text: impl AsRef<str>) -> Self;
}

impl Tip for Response {
    fn tip(self, text: impl AsRef<str>) -> Self {
        let text = text.as_ref();
        // Most buttons stop here, so a window full of them costs nothing.
        if !self.hovered() || text.is_empty() {
            return self;
        }
        let to_global = self.ctx.layer_transform_to_global(self.layer_id);
        // The part of it that is on show.
        let rect = to_global.map_or(self.interact_rect, |t| t * self.interact_rect);
        let tooltip = self.ctx.plugin_or_default::<Tooltip>();
        let mut tooltip = tooltip.lock();
        match &mut tooltip.button {
            Some(button) if button.id == self.id => {
                if text.contains(&button.text) {
                    text.clone_into(&mut button.text);
                } else if !button.text.contains(text) {
                    button.text.push('\n');
                    button.text.push_str(text);
                }
            }
            // The mark in a card, and not the card around it.
            Some(button) if button.rect.area() <= rect.area() => {}
            button => {
                *button = Some(Button {
                    id: self.id,
                    layer: self.layer_id,
                    rect,
                    text: text.to_owned(),
                });
            }
        }
        drop(tooltip);
        self
    }
}

/// Keeps every tooltip of this pass out of `area`. That is for a native view,
/// which covers what is painted here, and for a column of buttons. There the box
/// goes beside the column, because it would lie on the next button below.
pub(in crate::ui) fn keep_clear(ctx: &Context, area: Rect) {
    let tooltip = ctx.plugin_or_default::<Tooltip>();
    tooltip.lock().clear.push(area);
}

/// Like `keep_clear`, for a column of buttons. A button elsewhere may still use
/// this place if it has no other.
pub(in crate::ui) fn column(ctx: &Context, area: Rect) {
    let tooltip = ctx.plugin_or_default::<Tooltip>();
    tooltip.lock().columns.push(area);
}

#[derive(Clone)]
struct Button {
    id: Id,
    layer: LayerId,
    rect: Rect,
    text: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Side {
    Below,
    Above,
    Right,
    Left,
}

struct Shown {
    button: Button,
    side: Side,
    from: Rect,
    to: Rect,
    /// When it left `from`.
    start: f64,
    /// When the box came.
    since: f64,
    /// When the pointer left the button.
    left: Option<f64>,
}

impl Shown {
    fn part(&self, now: f64, seconds: f32) -> f32 {
        ((now - self.start) as f32 / seconds).clamp(0., 1.)
    }

    fn rect(&self, now: f64) -> Rect {
        self.from
            .lerp_towards(&self.to, ease_out(self.part(now, GLIDE)))
    }
}

#[derive(Default)]
struct Tooltip {
    /// What the pointer is on in this pass.
    button: Option<Button>,
    clear: Vec<Rect>,
    columns: Vec<Rect>,
    shown: Option<Shown>,
    /// Where the pointer was at the last press or key. Nothing shows until it
    /// has moved away from there.
    quiet: Option<Pos2>,
}

/// When a tooltip was last there, of this kind or a plain one. It is kept where
/// egui looks for it, so that the two also follow each other without a wait.
fn seen(ctx: &Context, time: f64) {
    let id = Id::new("when_was_a_toolip_last_shown");
    ctx.data_mut(|d| d.insert_temp(id, time));
}

/// Long ago, so that the next tooltip has to wait again.
const NEVER: f64 = f64::NEG_INFINITY;

impl egui::Plugin for Tooltip {
    fn debug_name(&self) -> &'static str {
        "tooltip"
    }

    // Before the app takes the keys that it knows.
    fn on_begin_pass(&mut self, ctx: &Context) {
        self.button = None;
        self.clear.clear();
        self.columns.clear();
        let (now, pointer, act, scroll) = ctx.input(|i| {
            let key = |e: &Event| {
                matches!(e, Event::Key { pressed: true, .. })
                    || matches!(
                        e,
                        Event::Text(_) | Event::Ime(_) | Event::Paste(_) | Event::Copy | Event::Cut
                    )
            };
            let hand = i.pointer.any_down() || i.pointer.any_released();
            let act = hand || i.events.iter().any(key);
            (
                i.time,
                i.pointer.latest_pos(),
                act,
                i.time_since_last_scroll() == 0.,
            )
        });
        if act {
            self.quiet = pointer;
        }
        if act || scroll {
            self.shown = None;
            seen(ctx, NEVER);
        } else if self.shown.is_some() {
            // A moment ago, so that a plain one of this pass can be told apart.
            seen(ctx, now - 0.001);
        }
    }

    fn on_end_pass(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        // Never beside a plain one.
        if egui::Tooltip::seconds_since_last_tooltip(ctx) == 0. {
            self.button = None;
        }
        match self.button.take() {
            // Its size is known once the letters are there.
            Some(button) if letters::check(ctx, &button.text) => {}
            Some(button) => self.arrive(ctx, now, button),
            None => self.leave(ctx, now),
        }
        self.paint(ctx, now);
    }
}

impl Tooltip {
    fn arrive(&mut self, ctx: &Context, now: f64, button: Button) {
        if !self.ready(ctx, &button) {
            self.shown = None;
            return;
        }
        let near = |s: &&Shown| gap(s.button.rect, button.rect) <= NEAR;
        let before = self.shown.as_ref().filter(near).map(|s| s.side);
        let size = text(ctx, &button.text).size() + margin(ctx);
        let window = ctx.content_rect().shrink(2.);
        let pixels = ctx.pixels_per_point();
        let all = [&self.clear[..], &self.columns[..]].concat();
        let place = |clear: &[Rect]| place(size, button.rect, window, clear, before);
        let Some((side, to)) = place(&all).or_else(|| place(&self.clear)) else {
            self.shown = None;
            return;
        };
        let to = Rect::from_min_size(to.min.round_to_pixels(pixels), size);
        // egui counts a pointer that is only close to the button.
        if ctx
            .input(|i| i.pointer.latest_pos())
            .is_some_and(|p| to.contains(p))
        {
            self.shown = None;
            return;
        }
        let mut next = Shown {
            button,
            side,
            from: to,
            to,
            start: now,
            since: now,
            left: None,
        };
        if let Some(old) = &self.shown {
            next.since = old.since;
            let same = old.button.id == next.button.id;
            if same && old.button.text == next.button.text {
                next.start = old.start;
                next.from = old.from;
            } else if before.is_some() {
                next.from = old.rect(now);
            } else {
                next.since = now;
            }
            // Never on the way across the button, or below a native view.
            let way = next.from.union(to);
            if way.intersects(next.button.rect)
                || all.iter().any(|c| way.intersects(*c))
                || ctx
                    .input(|i| i.pointer.latest_pos())
                    .is_some_and(|p| way.contains(p))
            {
                next.from = to;
            }
        }
        self.shown = Some(next);
    }

    /// Whether this button gets its tooltip now. If it is only too early, this
    /// asks for the one frame in which it is not.
    fn ready(&mut self, ctx: &Context, button: &Button) -> bool {
        let (pointer, idle, early) = ctx.input(|i| {
            let moved = i.pointer.time_since_last_movement();
            let idle = moved.min(i.time_since_last_scroll());
            (i.pointer.latest_pos(), idle, i.predicted_dt)
        });
        if let (Some(quiet), Some(pointer)) = (self.quiet, pointer)
            && quiet.distance(pointer) <= STILL
        {
            return false;
        }
        self.quiet = None;
        // Below an open menu, everything is silent.
        let top = |m: &egui::Memory| m.areas().top_layer_id(Order::Foreground);
        if egui::Popup::is_any_open(ctx) && ctx.memory(top) != Some(button.layer) {
            return false;
        }
        let left = ctx.style().interaction.tooltip_delay - idle;
        // The rest of a rounded sum is not worth a frame.
        if egui::Tooltip::seconds_since_last_tooltip(ctx) < PAUSE || left <= 0.001 {
            return true;
        }
        ctx.request_repaint_after_secs(left + early);
        false
    }

    /// Between two buttons the box stays for a moment.
    fn leave(&mut self, ctx: &Context, now: f64) {
        let Some(shown) = &mut self.shown else { return };
        let left = *shown.left.get_or_insert(now);
        let rest = PAUSE - (now - left) as f32;
        let (way, button) = (shown.rect(now).union(shown.to), &shown.button);
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        let covered = pointer.and_then(|p| ctx.layer_id_at(p)) != Some(button.layer);
        let between = pointer.is_some_and(|p| {
            let near = button.rect.expand(REACH).contains(p);
            near && !button.rect.contains(p) && !way.contains(p)
        });
        if egui::Tooltip::seconds_since_last_tooltip(ctx) == 0. {
            // A plain one has taken its place.
        } else if covered {
            seen(ctx, NEVER);
        } else if between && rest > 0.001 {
            let early = ctx.input(|i| i.predicted_dt);
            ctx.request_repaint_after_secs(rest + early);
            return;
        } else {
            seen(ctx, left);
        }
        self.shown = None;
    }

    fn paint(&self, ctx: &Context, now: f64) {
        let Some(shown) = &self.shown else { return };
        let (rect, fresh, solid) = if on(ctx) {
            // Something shows in the first frame already.
            let age = (now - shown.since) as f32 + ctx.input(|i| i.predicted_dt) * 0.5;
            let came = (age / TOUCH).min(1.);
            let changed = if shown.from == shown.to {
                1.
            } else {
                shown.part(now, GLIDE)
            };
            if came.min(changed) < 1. {
                ctx.request_repaint();
            }
            (shown.rect(now), changed, ease_out(came))
        } else {
            (shown.to, 1., 1.)
        };
        let id = Id::new("tooltip");
        let mut p = ctx.layer_painter(LayerId::new(Order::Tooltip, id));
        p.set_opacity(solid);
        let frame = Frame::popup(&ctx.style());
        let inside = rect - frame.total_margin();
        p.add(frame.paint(inside));
        // The new text is there at once and fully inked when the box arrives.
        let text = text(ctx, &shown.button.text);
        let p = p.with_clip_rect(rect.shrink(frame.stroke.width));
        let ink = ctx.style().visuals.text_color();
        let ink = ink.gamma_multiply(egui::lerp(0.4..=1., fresh));
        p.galley_with_override_text_color(inside.min, text, ink);
        // As egui does for the label in a tooltip. The button has its own name.
        ctx.accesskit_node_builder(id, |node| {
            node.set_role(egui::accesskit::Role::Label);
            node.set_value(shown.button.text.as_str());
        });
    }
}

fn text(ctx: &Context, text: &str) -> std::sync::Arc<egui::Galley> {
    let style = ctx.style();
    let room = ctx.content_rect().width() - margin(ctx).x - 2. * GAP;
    let width = style.spacing.tooltip_width.min(room);
    let font = egui::TextStyle::Body.resolve(&style);
    let ink = style.visuals.text_color();
    ctx.fonts_mut(|f| f.layout(text.to_owned(), font, ink, width))
}

fn margin(ctx: &Context) -> Vec2 {
    Frame::popup(&ctx.style()).total_margin().sum()
}

/// The space between two buttons.
fn gap(a: Rect, b: Rect) -> f32 {
    let x = (b.left() - a.right()).max(a.left() - b.right());
    let y = (b.top() - a.bottom()).max(a.top() - b.bottom());
    x.max(y).max(0.)
}

/// The free place closest to a button, if there is one. If several are as close,
/// it is the side where the box is already, or else the one below, as in egui.
fn place(
    size: Vec2,
    button: Rect,
    window: Rect,
    clear: &[Rect],
    now: Option<Side>,
) -> Option<(Side, Rect)> {
    let mut best: Option<(f32, Side, Rect)> = None;
    let column = clear.iter().any(|c| c.contains_rect(button));
    let sides: &[Side] = match column {
        true => &[Side::Right, Side::Left],
        false => &[Side::Below, Side::Above, Side::Right, Side::Left],
    };
    // From a column to a row, it would lie on the next button.
    let beside = |side: &Side| matches!(side, Side::Right | Side::Left);
    let now = now.filter(|side| beside(side) == column);
    for side in now.into_iter().chain(sides.iter().copied()) {
        if let Some(rect) = fit(side, size, button, window, clear) {
            let away = gap(button, rect);
            if away <= FAR && best.is_none_or(|(least, ..)| away < least - 0.5) {
                best = Some((away, side, rect));
            }
        }
    }
    best.map(|(_, side, rect)| (side, rect))
}

fn fit(side: Side, size: Vec2, button: Rect, window: Rect, clear: &[Rect]) -> Option<Rect> {
    let middle = button.center().y - size.y * 0.5;
    let mut min = match side {
        Side::Below => pos2(button.left(), button.bottom() + GAP),
        Side::Above => pos2(button.left(), button.top() - GAP - size.y),
        Side::Right => pos2(button.right() + GAP, middle),
        Side::Left => pos2(button.left() - GAP - size.x, middle),
    };
    let across = matches!(side, Side::Below | Side::Above);
    let mut room = window;
    for area in clear {
        if !area.intersects(Rect::from_min_size(min, size)) {
            continue;
        }
        // Along the edge of the button if that is enough, or else further out.
        match side {
            _ if across && area.left() >= button.right() => {
                room.max.x = room.max.x.min(area.left() - GAP);
            }
            _ if across && area.right() <= button.left() => {
                room.min.x = room.min.x.max(area.right() + GAP);
            }
            _ if !across && area.top() >= button.bottom() => {
                room.max.y = room.max.y.min(area.top() - GAP);
            }
            _ if !across && area.bottom() <= button.top() => {
                room.min.y = room.min.y.max(area.bottom() + GAP);
            }
            // A page that ends beside the button leaves the line below it.
            _ if !across && area.bottom() <= button.bottom() => {
                room.min.y = room.min.y.max(area.bottom() + 0.5);
            }
            Side::Below => min.y = area.bottom() + GAP,
            Side::Above => min.y = area.top() - GAP - size.y,
            Side::Right => min.x = area.right() + GAP,
            Side::Left => min.x = area.left() - GAP - size.x,
        }
    }
    if across {
        min.x = min.x.min(room.right() - size.x).max(room.left());
    } else {
        min.y = min.y.min(room.bottom() - size.y).max(room.top());
    }
    let rect = Rect::from_min_size(min, size);
    let free = |r: &Rect| !r.intersects(rect);
    (window.expand(1.).contains_rect(rect) && clear.iter().all(free)).then_some(rect)
}

/// What is on show, and what it keeps out of.
#[cfg(test)]
pub(in crate::ui) fn shown(ctx: &Context) -> (Option<(Rect, String)>, Vec<Rect>) {
    let tooltip = ctx.plugin_or_default::<Tooltip>();
    let tooltip = tooltip.lock();
    let shown = tooltip.shown.as_ref();
    let now = ctx.input(|i| i.time);
    let shown = shown.map(|s| (s.rect(now), s.button.text.clone()));
    (shown, tooltip.clear.clone())
}

#[cfg(test)]
mod plain;
#[cfg(test)]
pub(super) use plain::PLAIN;
#[cfg(test)]
mod tests;
