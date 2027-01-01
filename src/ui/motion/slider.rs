//! A rail with a dot for each step and a round handle. While dragged, the
//! handle is drawn to the nearest step, and it lands there when let go.
//! A range without steps has the same look and no pull.
use super::*;
use egui::{
    EventFilter, PointerButton, Rangef, Rect, Sense, WidgetInfo, WidgetType,
    accesskit::{Action, ActionData},
    emath::{Numeric, smart_aim},
    epaint::CircleShape,
    pos2, vec2,
};
use std::ops::RangeInclusive;

pub(in crate::ui) mod glow;

const HEIGHT: f32 = 22.;
const RAIL: f32 = 8.;
const HANDLE: f32 = 8.;
/// Closer dots than this would read as a line.
const DOTS: f32 = 7.;
/// How long the handle takes to cover most of the way.
const FOLLOW: f32 = 0.035;

pub(in crate::ui) struct Slider<'a> {
    name: &'a str,
    start: f64,
    end: f64,
    /// Zero for a range without steps.
    step: f64,
    width: f32,
    text: Box<dyn Fn(f64) -> String + 'a>,
    rest: Option<f64>,
    unset: &'a str,
    /// Thicker, with a color that says how far it is.
    lively: bool,
}

pub(in crate::ui) struct Slid {
    pub response: egui::Response,
    /// Where the handle is or lands. It follows a drag.
    pub at: Option<f64>,
    /// A new value, once: when the handle is let go, or for a key press.
    pub picked: Option<f64>,
    /// The step under the pointer.
    pub over: Option<f64>,
}

fn held_id() -> Id {
    Id::new("held slider")
}

/// True while a handle is held, so that its value is saved once, at the end.
/// The frame of the release counts too, as it can still move the handle.
pub(in crate::ui) fn held(ctx: &Context) -> bool {
    ctx.dragged_id()
        .or(ctx.drag_stopped_id())
        .is_some_and(|id| ctx.data(|d| d.get_temp::<Id>(held_id())) == Some(id))
}

/// A press and its release in one frame. To egui that is no drag.
fn tapped(response: &egui::Response) -> bool {
    response.hovered()
        && response.ctx.input(|i| {
            !i.pointer.primary_down()
                && i.pointer.primary_released()
                && i.events.iter().any(|event| {
                    matches!(event, egui::Event::PointerButton {
                        pos, button: PointerButton::Primary, pressed: true, ..
                    } if response.interact_rect.contains(*pos))
                })
        })
}

/// The rail without its fill. Quiet, but clear against the panel.
pub(in crate::ui) fn empty(c: &Colors) -> Color32 {
    mix(c.bar, c.muted, if c.light { 0.5 } else { 0.4 })
}

/// Draws a place on the rail towards the nearest of `last + 1` steps. It
/// lingers at a step and is halfway exactly between two.
fn pulled(at: f32, last: f32) -> f32 {
    if last < 1. {
        return 0.;
    }
    let step = (at * last).round();
    let off = at * last - step;
    (step + 0.5 * off.signum() * (2. * off.abs()).powf(1.7)) / last
}

impl<'a> Slider<'a> {
    pub fn new<T: Numeric>(name: &'a str, range: RangeInclusive<T>, step: f64) -> Self {
        Self {
            name,
            start: range.start().to_f64(),
            end: range.end().to_f64(),
            step,
            width: 148.,
            text: Box::new(|value| format!("{value:.0}")),
            rest: None,
            unset: "",
            lively: false,
        }
    }
    /// For a choice that costs more the further it goes: its color warms up on the way, and
    /// near the end it glows.
    pub fn lively(mut self) -> Self {
        self.lively = true;
        self
    }
    /// The radius of the handle and the thickness of the rail.
    fn sizes(&self) -> (f32, f32) {
        if self.lively {
            (glow::HANDLE, glow::RAIL)
        } else {
            (HANDLE, RAIL)
        }
    }
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }
    /// What a value is called.
    pub fn text(mut self, text: impl Fn(f64) -> String + 'a) -> Self {
        self.text = Box::new(text);
        self
    }
    /// What no value is called, and the step it stands for, if that is known.
    pub fn rest(mut self, rest: Option<f64>, unset: &'a str) -> Self {
        self.rest = rest;
        self.unset = unset;
        self
    }

    /// Changes the value on the way. For values that only have to be drawn.
    pub fn live<T: Numeric>(self, ui: &mut Ui, value: &mut T) -> egui::Response {
        let slid = self.show(ui, Some(value.to_f64()));
        if let Some(at) = slid.at {
            *value = T::from_f64(at);
        }
        slid.response
    }

    fn part(&self, value: f64) -> f32 {
        let span = self.end - self.start;
        if span > 0. {
            ((value - self.start) / span).clamp(0., 1.) as f32
        } else {
            0.
        }
    }
    fn value(&self, part: f32) -> f64 {
        self.start + f64::from(part) * (self.end - self.start)
    }
    fn nearest(&self, value: f64) -> f64 {
        let value = if self.step > 0. {
            self.start + ((value - self.start) / self.step).round() * self.step
        } else {
            value
        };
        value.clamp(self.start, self.end)
    }

    pub fn show(self, ui: &mut Ui, value: Option<f64>) -> Slid {
        let (radius, _) = self.sizes();
        let size = vec2(self.width, HEIGHT.max(2. * radius + 6.));
        let (rect, mut response) = ui.allocate_exact_size(size, Sense::drag());
        let ctx = ui.ctx().clone();
        let id = response.id;
        let track = rect.x_range().shrink(radius);
        let last = if self.step > 0. {
            ((self.end - self.start) / self.step).round() as f32
        } else {
            0.
        };
        let part = |x: f32| ((x - track.min) / track.span().max(1.)).clamp(0., 1.);
        let under = |x: f32| {
            if self.step > 0. {
                self.nearest(self.value(part(x)))
            } else {
                // The roundest number under the pointer.
                smart_aim::best_in_range_f64(self.value(part(x - 0.5)), self.value(part(x + 0.5)))
            }
        };

        let mut at = value;
        let mut picked = None;
        let mut goal = None;
        let held = response.dragged_by(PointerButton::Primary);
        let dropped = response.drag_stopped_by(PointerButton::Primary) || tapped(&response);
        if (held || dropped)
            && let Some(pointer) = response.interact_pointer_pos().or(response.hover_pos())
        {
            let next = under(pointer.x);
            at = Some(next);
            if held {
                ctx.data_mut(|d| d.insert_temp(held_id(), id));
                if self.step > 0. {
                    goal = Some(pulled(part(pointer.x), last));
                }
            } else {
                picked = at;
                // A save may have waited for this.
                ctx.request_repaint();
            }
        } else if let Some(next) = self.pressed(ui, id, response.has_focus(), value) {
            at = Some(next);
            picked = at;
        }
        picked = picked.filter(|next| Some(*next) != value);
        if at != value {
            response.mark_changed();
        }

        let goal = at.map(|value| match goal {
            Some(goal) if on(&ctx) => goal,
            _ => self.part(value),
        });
        let handle = self.glide(&ctx, id, goal, track.span());
        self.describe(&response, at);
        if ui.is_rect_visible(rect) {
            self.paint(ui, &response, track, last, handle, held);
        }
        let over = response.hover_pos().map(|pointer| under(pointer.x));
        Slid {
            response: response.on_hover_cursor(egui::CursorIcon::PointingHand),
            at,
            picked,
            over,
        }
    }

    /// What the keyboard or a screen reader asks for.
    fn pressed(&self, ui: &Ui, id: Id, focus: bool, value: Option<f64>) -> Option<f64> {
        if focus {
            let filter = EventFilter {
                horizontal_arrows: true,
                ..Default::default()
            };
            ui.memory_mut(|m| m.set_focus_lock_filter(id, filter));
        }
        ui.input(|i| {
            if !ui.is_enabled() {
                return None;
            }
            let asked = |action| i.num_accesskit_action_requests(id, action) as f64;
            let mut moves = asked(Action::Increment) - asked(Action::Decrement);
            if focus && i.modifiers.is_none() {
                let keys = |key| i.num_presses(key) as f64;
                moves += keys(Key::ArrowRight) - keys(Key::ArrowLeft);
                if keys(Key::Home) > 0. {
                    return Some(self.start);
                }
                if keys(Key::End) > 0. {
                    return Some(self.end);
                }
            }
            for request in i.accesskit_action_requests(id, Action::SetValue) {
                if let Some(ActionData::NumericValue(next)) = request.data {
                    return Some(self.nearest(next));
                }
            }
            (moves != 0.).then(|| match value.or(self.rest) {
                Some(from) => self.nearest(from + moves * self.nudge()),
                None => self.start,
            })
        })
    }
    /// How far a key moves it.
    fn nudge(&self) -> f64 {
        if self.step > 0. {
            self.step
        } else {
            (self.end - self.start) / 30.
        }
    }

    /// Where the handle is on its way to `goal`. It asks for frames only
    /// until it is there. It starts from the step it rested at, and at its
    /// place when the rail comes into view.
    fn glide(&self, ctx: &Context, id: Id, goal: Option<f32>, span: f32) -> Option<f32> {
        type Seen = (Option<f32>, u64);
        let slot = id.with("handle");
        let pass = ctx.cumulative_pass_nr();
        let from = ctx
            .data(|d| d.get_temp::<Seen>(slot))
            .filter(|(_, seen)| pass <= seen + 1)
            .and_then(|(at, _)| at.or(self.rest.map(|rest| self.part(rest))));
        let at = goal.map(|goal| match from {
            Some(from) if on(ctx) && (goal - from).abs() * span > 0.3 => {
                ctx.request_repaint();
                let dt = ctx.input(|i| i.stable_dt).min(0.1);
                goal + (from - goal) * (-dt / FOLLOW).exp()
            }
            _ => goal,
        });
        ctx.data_mut(|d| d.insert_temp::<Seen>(slot, (at, pass)));
        at
    }

    fn describe(&self, response: &egui::Response, at: Option<f64>) {
        response.widget_info(|| WidgetInfo {
            value: at,
            current_text_value: Some(at.map_or_else(|| self.unset.to_owned(), &self.text)),
            label: Some(self.name.to_owned()),
            enabled: response.enabled(),
            ..WidgetInfo::new(WidgetType::Slider)
        });
        response.ctx.accesskit_node_builder(response.id, |node| {
            node.set_min_numeric_value(self.start);
            node.set_max_numeric_value(self.end);
            node.set_numeric_value_step(self.nudge());
            node.add_action(Action::SetValue);
            if at.is_none_or(|at| at < self.end) {
                node.add_action(Action::Increment);
            }
            if at.is_none_or(|at| at > self.start) {
                node.add_action(Action::Decrement);
            }
        });
    }

    fn paint(
        &self,
        ui: &Ui,
        response: &egui::Response,
        track: Rangef,
        last: f32,
        handle: Option<f32>,
        held: bool,
    ) {
        let c = colors();
        let p = ui.painter();
        let (size, thick) = self.sizes();
        let y = response.rect.center().y;
        let place = |part: f32| pos2(track.min + part * track.span(), y);
        let end = handle.map(place);
        let mut rail = Rect::from_x_y_ranges(track, y..=y).expand(thick / 2.);
        // Close to the start only a sliver would show beside the handle.
        if let Some(end) = end.filter(|end| end.x - size - 4. < rail.left()) {
            rail.min.x = end.x - thick / 2.;
        }
        let empty = empty(&c);
        p.rect_filled(rail, thick / 2., empty);
        let lively = handle.filter(|_| self.lively);
        if let Some(end) = end {
            let fill = rail.with_max_x(end.x);
            match lively {
                Some(part) => glow::fill(p, fill, part),
                None => drop(p.rect_filled(fill, thick / 2., c.control)),
            }
        }
        if last >= 1. && track.span() / last >= DOTS {
            // Many dots stay in the background.
            let size = if track.span() / last < 2. * DOTS {
                1.
            } else {
                1.5
            };
            for i in 0..=last as usize {
                let dot = place(i as f32 / last);
                let ink = if end.is_none_or(|end| dot.x >= end.x) {
                    mix(empty, c.fg, 0.5)
                } else if lively.is_some() {
                    Color32::from_white_alpha(130)
                } else {
                    mix(c.control, c.on_accent, 0.65)
                };
                p.circle_filled(dot, size, ink);
            }
        }
        let focus = response.has_focus();
        let grip = shown(ui.ctx(), response.id.with("held"), held, TOUCH);
        if let (Some(center), Some(part)) = (end, lively) {
            glow::handle(p, center, size - 1. + grip, part, c.light);
        } else if let Some(center) = end {
            let radius = size - 1. + grip;
            // A thin gap, as the fill can have the colour of the handle.
            p.circle_filled(center, radius + 1.5, c.bar);
            p.add(CircleShape {
                center,
                radius: radius - 0.75,
                fill: if c.light { c.bar } else { c.fg },
                stroke: Stroke::new(1.5_f32, c.control),
            });
        } else if let Some(rest) = self.rest {
            p.add(CircleShape {
                center: place(self.part(rest)),
                radius: size - 2.,
                fill: c.bar,
                stroke: Stroke::new(1.5_f32, c.muted),
            });
        }
        if focus && let Some(center) = end {
            p.circle_stroke(center, size + 2., Stroke::new(1.5_f32, c.accent));
        } else if focus {
            let edge = Stroke::new(1.5_f32, c.accent);
            p.rect_stroke(rail.expand(3.), thick, edge, egui::StrokeKind::Inside);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Pos2, RawInput, accesskit};

    /// One slider in an empty window, driven frame by frame.
    struct Bench {
        ctx: Context,
        time: f64,
        steps: f64,
        value: Option<f64>,
        rest: Option<f64>,
        slid: Vec<Slid>,
        out: egui::FullOutput,
    }
    impl Bench {
        fn new(steps: f64, value: Option<f64>) -> Self {
            let ctx = Context::default();
            ctx.enable_accesskit();
            let mut bench = Self {
                ctx,
                time: 0.,
                steps,
                value,
                rest: None,
                slid: vec![],
                out: Default::default(),
            };
            bench.frame(vec![]);
            bench.frame(vec![]);
            bench
        }
        fn frame(&mut self, events: Vec<Event>) -> &Slid {
            self.time += 1. / 60.;
            let input = RawInput {
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let mut slid = None;
            self.out = self.ctx.clone().run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let slider = Slider::new("Level", 0.0..=self.steps, 1.)
                        .text(|at| format!("Step {at}"))
                        .rest(self.rest, "Default");
                    slid = Some(slider.show(ui, self.value));
                });
            });
            let slid = slid.unwrap();
            if slid.picked.is_some() {
                self.value = slid.picked;
            }
            self.slid.push(slid);
            self.slid.last().unwrap()
        }
        /// Halfway between two steps is 0.5 past the first.
        fn at(&self, step: f64) -> Pos2 {
            let rect = self.slid.last().unwrap().response.rect.shrink(HANDLE);
            let part = (step / self.steps.max(1.)) as f32;
            pos2(rect.left() + part * rect.width(), rect.center().y)
        }
        fn press(&mut self, step: f64, pressed: bool) -> &Slid {
            let pos = self.at(step);
            let button = Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            self.frame(vec![Event::PointerMoved(pos), button])
        }
        fn drag(&mut self, step: f64) -> &Slid {
            let pos = self.at(step);
            self.frame(vec![Event::PointerMoved(pos)])
        }
        fn key(&mut self, key: Key) -> &Slid {
            let event = |pressed| Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            };
            self.frame(vec![event(true), event(false)])
        }
        fn focus(&mut self) {
            self.slid.last().unwrap().response.request_focus();
            self.frame(vec![]);
        }
        /// The middle of the handle, in steps.
        fn handle(&self) -> f64 {
            let start = self.at(0.).x;
            let mut circles = self.out.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Circle(c) if c.radius > HANDLE - 2. => Some(c.center.x),
                _ => None,
            });
            f64::from((circles.next_back().expect("a handle") - start) / (self.at(1.).x - start))
        }
        fn moving(&self) -> bool {
            let root = &self.out.viewport_output[&egui::ViewportId::ROOT];
            root.repaint_delay.is_zero()
        }
        fn settle(&mut self) {
            for _ in 0..60 {
                self.frame(vec![]);
                if !self.moving() {
                    return;
                }
            }
            panic!("the handle never rests");
        }
        fn node(&self) -> accesskit::Node {
            let tree = self.out.platform_output.accesskit_update.as_ref().unwrap();
            let node = tree.nodes.iter();
            node.map(|(_, node)| node)
                .find(|node| node.role() == accesskit::Role::Slider)
                .unwrap()
                .clone()
        }
    }

    #[test]
    fn the_handle_is_drawn_to_a_step_and_lands_there() {
        let mut bench = Bench::new(4., Some(1.));
        bench.press(1., true);
        for (pointer, step) in [(2.3, 2.), (2.7, 3.), (1.4, 1.), (1.6, 2.)] {
            assert_eq!(bench.drag(pointer).at, Some(step));
            // A pointer that is still asks for no frames.
            bench.settle();
            // On its side of the pointer, but not yet at the step.
            let handle = bench.handle();
            let (near, far) = ((handle - step).abs(), (pointer - step).abs());
            assert!(near < far && near > 0.02, "{pointer}: {handle}");
            assert_eq!((handle - step).signum(), (pointer - step).signum());
        }
        for (from, to) in [(2.4, 2.), (2.6, 3.)] {
            bench.press(from, true);
            assert!(bench.slid.iter().all(|s| s.picked != Some(to)));
            assert_eq!(bench.press(from, false).picked, Some(to));
            bench.settle();
            assert!((bench.handle() - to).abs() < 0.01);
        }
        let told = bench.slid.iter().filter(|s| s.picked.is_some()).count();
        assert_eq!(told, 2, "each release counts once");
    }

    #[test]
    fn a_click_picks_the_nearest_step_and_the_ends_hold() {
        let mut bench = Bench::new(4., Some(0.));
        for (at, step) in [(3_f64, 3.), (0.8, 1.), (9., 4.), (-5., 0.)] {
            // Within the rail, as a press beside it belongs to something else.
            bench.press(at.clamp(0., 4.), true);
            bench.drag(at);
            bench.press(at, false);
            assert_eq!(bench.value, Some(step));
            bench.frame(vec![]);
            assert!(!held(&bench.ctx));
        }
        bench.press(2., true);
        assert!(held(&bench.ctx));
    }

    #[test]
    fn a_tap_within_one_frame_counts() {
        let mut bench = Bench::new(4., Some(0.));
        let tap = |pos| {
            let mut events = vec![Event::PointerMoved(pos)];
            events.extend([true, false].map(|pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            }));
            events
        };
        assert_eq!(bench.frame(tap(bench.at(2.8))).picked, Some(3.));
        assert_eq!(bench.frame(vec![]).picked, None, "once");
        assert!(!held(&bench.ctx));
        // Below the rail, or with a press that began elsewhere.
        let below = bench.at(1.) + vec2(0., 2. * HEIGHT);
        assert_eq!(bench.frame(tap(below)).picked, None);
        let mut events = tap(bench.at(1.));
        events[1] = tap(below)[1].clone();
        assert_eq!(bench.frame(events).picked, None);
        assert_eq!(bench.value, Some(3.));
    }

    #[test]
    fn the_empty_rail_is_clear_in_every_theme() {
        let light = |c: Color32| {
            let c = egui::Rgba::from(c);
            0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b()
        };
        let contrast = |a, b| {
            let (a, b) = (light(a) + 0.05, light(b) + 0.05);
            a.max(b) / a.min(b)
        };
        let ctx = Context::default();
        for theme in 0..=PRESETS.len() {
            for scheme in [crate::store::Scheme::Dark, crate::store::Scheme::Light] {
                let theme = if theme == PRESETS.len() {
                    JETBRAINS_GREY
                } else {
                    theme
                };
                let prefs = crate::store::Appearance {
                    theme,
                    scheme,
                    ..Default::default()
                };
                theme::apply(&ctx, &prefs, &[]);
                let _ = ctx.run(Default::default(), |_| {});
                let c = colors();
                let rail = contrast(empty(&c), c.bar);
                assert!(rail > 2., "{theme}: {rail}");
            }
        }
    }

    #[test]
    fn keys_move_it_by_a_step_and_to_the_ends() {
        let mut bench = Bench::new(4., Some(1.));
        bench.key(Key::End);
        assert_eq!(bench.value, Some(1.), "without the focus");
        bench.focus();
        for (key, step) in [
            (Key::ArrowRight, 2.),
            (Key::ArrowLeft, 1.),
            (Key::End, 4.),
            (Key::ArrowRight, 4.),
            (Key::Home, 0.),
            (Key::ArrowLeft, 0.),
        ] {
            bench.key(key);
            assert_eq!(bench.value, Some(step), "{key:?}");
        }
        let told = bench.slid.iter().filter(|s| s.picked.is_some()).count();
        assert_eq!(told, 4, "a key at the end changes nothing");
    }

    #[test]
    fn without_a_value_a_key_starts_where_the_handle_rests() {
        for (rest, step) in [(None, 0.), (Some(2.), 3.)] {
            let mut bench = Bench::new(4., None);
            bench.rest = rest;
            bench.focus();
            assert_eq!(bench.slid.last().unwrap().at, None);
            assert_eq!(bench.node().value(), Some("Default"));
            assert_eq!(bench.node().numeric_value(), None);
            bench.key(Key::ArrowRight);
            assert_eq!(bench.value, Some(step));
        }
        // The step that the default stands for can still be picked by itself.
        let mut bench = Bench::new(4., None);
        bench.rest = Some(2.);
        bench.press(2., true);
        assert_eq!(bench.press(2., false).picked, Some(2.));
    }

    #[test]
    fn a_single_step_and_reduce_motion_leave_nothing_to_move() {
        let mut bench = Bench::new(0., Some(0.));
        bench.press(0., true);
        assert_eq!(bench.press(0., false).picked, None);
        bench.focus();
        bench.key(Key::ArrowRight);
        assert_eq!(bench.value, Some(0.));

        let mut bench = Bench::new(4., Some(0.));
        bench.ctx.all_styles_mut(|s| s.animation_time = 0.);
        bench.frame(vec![]);
        bench.press(2.4, true);
        assert!((bench.handle() - 2.).abs() < 0.01, "at the step at once");
        bench.drag(3.4);
        assert!((bench.handle() - 3.).abs() < 0.01);
        bench.press(3.4, false);
        bench.focus();
        bench.key(Key::Home);
        assert!(bench.handle().abs() < 0.01);
    }

    #[test]
    fn screen_readers_hear_the_name_the_value_and_the_range() {
        let mut bench = Bench::new(4., Some(1.));
        let node = bench.node();
        assert_eq!(node.label(), Some("Level"));
        assert_eq!(node.value(), Some("Step 1"));
        assert_eq!(node.numeric_value(), Some(1.));
        assert_eq!(node.min_numeric_value(), Some(0.));
        assert_eq!(node.max_numeric_value(), Some(4.));
        assert_eq!(node.numeric_value_step(), Some(1.));
        let target = accesskit::NodeId(bench.slid.last().unwrap().response.id.value());
        for (action, data, step) in [
            (Action::Increment, None, 2.),
            (Action::Decrement, None, 1.),
            (Action::SetValue, Some(ActionData::NumericValue(3.2)), 3.),
        ] {
            let request = accesskit::ActionRequest {
                action,
                target,
                data,
            };
            bench.frame(vec![Event::AccessKitActionRequest(request)]);
            assert_eq!(bench.value, Some(step), "{action:?}");
        }
    }

    #[test]
    fn a_range_without_steps_follows_the_pointer_without_a_pull() {
        let ctx = Context::default();
        let mut width = 5_f32;
        let mut rect = Rect::NOTHING;
        for (n, part) in [0., 0.37, 0.61, 1.].into_iter().enumerate() {
            let x = |rect: Rect| rect.left() + HANDLE + part * (rect.width() - 2. * HANDLE);
            for pass in 0..3 {
                let mut events = vec![];
                if n > 0 || pass > 0 {
                    let pos = pos2(x(rect), rect.center().y);
                    events.push(Event::PointerMoved(pos));
                    events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: true,
                        modifiers: Default::default(),
                    });
                }
                let input = RawInput {
                    events,
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        rect = Slider::new("Width", 2.0..=32., 0.)
                            .live(ui, &mut width)
                            .rect;
                    });
                });
            }
            assert!((width - (2. + 30. * part)).abs() < 0.2, "{part}: {width}");
        }
    }
}
