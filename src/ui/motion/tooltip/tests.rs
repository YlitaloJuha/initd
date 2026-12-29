//! Buttons at fixed places, frame by frame, with what is painted on top of them.
use super::*;
use egui::{Modifiers, PointerButton, RawInput, Sense, Shape, vec2};
use std::time::Duration;

const FAR_OFF: Duration = Duration::from_secs(3600);

/// How a button gets its text.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Tip,
    Plain,
    Nothing,
}

struct Window {
    ctx: Context,
    time: f64,
    size: Vec2,
    buttons: Vec<(Rect, &'static str, Kind)>,
    clear: Vec<Rect>,
    columns: Vec<Rect>,
    /// A dialog over everything, or a menu.
    dialog: bool,
    menu: bool,
    zoom: f32,
    pointer: Pos2,
}

/// What one frame shows and what it asks for.
struct Seen {
    boxes: Vec<Rect>,
    text: Vec<(String, Pos2)>,
    ink: Option<egui::Color32>,
    wait: Duration,
    names: Vec<String>,
    /// What a screen reader has for the box.
    said: Vec<String>,
}

impl Seen {
    #[track_caller]
    fn only(&self) -> Rect {
        assert_eq!(self.boxes.len(), 1, "{:?} {:?}", self.boxes, self.text);
        assert_eq!(self.text.len(), 1);
        self.boxes[0]
    }

    #[track_caller]
    fn says(&self) -> &str {
        self.only();
        &self.text[0].0
    }

    fn none(&self) -> bool {
        self.boxes.is_empty() && self.text.is_empty()
    }
}

fn button(x: f32, y: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(30., 30.))
}

/// A toolbar with short and long names, in the middle of a window.
fn toolbar() -> Window {
    let names = ["Files", "Search everywhere · ⌘K", "Git", "Sessions"];
    let place = |(n, name)| (button(100. + 34. * n as f32, 100.), name, Kind::Tip);
    window(names.into_iter().enumerate().map(place).collect())
}

fn window(buttons: Vec<(Rect, &'static str, Kind)>) -> Window {
    let ctx = Context::default();
    configure(&ctx);
    ctx.set_zoom_factor(1.);
    let mut w = Window {
        ctx,
        time: 0.,
        size: vec2(600., 400.),
        buttons,
        clear: vec![],
        columns: vec![],
        dialog: false,
        menu: false,
        zoom: 1.,
        pointer: pos2(5., 5.),
    };
    // Past the first frames, which egui repeats by itself.
    for _ in 0..3 {
        w.after(0.01, vec![]);
    }
    w
}

impl Window {
    fn after(&mut self, seconds: f64, events: Vec<Event>) -> Seen {
        self.time += seconds;
        self.ctx.set_zoom_factor(self.zoom);
        let input = RawInput {
            time: Some(self.time),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events,
            ..Default::default()
        };
        let out = self.ctx.clone().run(input, |ctx| {
            for area in &self.clear {
                keep_clear(ctx, *area);
            }
            for area in &self.columns {
                column(ctx, *area);
            }
            egui::CentralPanel::default()
                .frame(Frame::NONE)
                .show(ctx, |ui| {
                    for (n, (rect, text, kind)) in self.buttons.iter().enumerate() {
                        let resp = ui.interact(*rect, Id::new(n), Sense::click());
                        resp.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, *text)
                        });
                        match kind {
                            Kind::Tip => drop(resp.tip(text)),
                            Kind::Plain => drop(resp.on_hover_text(*text)),
                            Kind::Nothing => {}
                        }
                    }
                });
            if self.dialog {
                egui::Modal::new(Id::new("dialog"))
                    .frame(Frame::NONE)
                    .backdrop_color(egui::Color32::TRANSPARENT)
                    .show(ctx, |ui| {
                        let resp = ui.allocate_response(vec2(40., 40.), Sense::click());
                        resp.tip("Close");
                    });
            }
            if self.menu {
                let at = Rect::from_min_size(pos2(400., 300.), vec2(10., 10.));
                egui::Popup::new(Id::new("menu"), ctx.clone(), at, LayerId::background())
                    .frame(Frame::NONE)
                    .open_memory(Some(egui::SetOpenCommand::Bool(true)))
                    .show(|ui| ui.allocate_space(vec2(40., 40.)));
            }
        });
        let mut seen = Seen {
            boxes: vec![],
            text: vec![],
            ink: None,
            wait: out.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
            names: vec![],
            said: vec![],
        };
        fn look(shape: &Shape, seen: &mut Seen) {
            match shape {
                Shape::Vec(all) => all.iter().for_each(|s| look(s, seen)),
                // The other one is the shadow.
                Shape::Rect(r) if r.blur_width == 0. && r.fill != egui::Color32::TRANSPARENT => {
                    seen.boxes.push(r.rect);
                }
                Shape::Text(t) => {
                    seen.text.push((t.galley.text().to_owned(), t.pos));
                    seen.ink = t.override_text_color;
                }
                _ => {}
            }
        }
        out.shapes.iter().for_each(|s| look(&s.shape, &mut seen));
        if let Some(tree) = out.platform_output.accesskit_update {
            let names = tree
                .nodes
                .iter()
                .filter(|(_, n)| n.role() == egui::accesskit::Role::Button);
            seen.names = names
                .filter_map(|(_, n)| n.label().map(String::from))
                .collect();
            let labels = tree.nodes.iter().map(|(_, n)| n);
            let labels = labels.filter(|n| n.role() == egui::accesskit::Role::Label);
            seen.said = labels.filter_map(|n| n.value().map(String::from)).collect();
        }
        seen
    }

    fn to(&mut self, at: Pos2) -> Seen {
        self.pointer = at;
        self.after(0.01, vec![Event::PointerMoved(at)])
    }

    fn on(&mut self, n: usize) -> Seen {
        self.to(self.buttons[n].0.center())
    }

    /// egui draws twice more after each event.
    fn calm(&mut self) -> Seen {
        self.after(0.01, vec![]);
        self.after(0.01, vec![])
    }

    /// Runs only the frames that were asked for, as the app does, and says how
    /// many those were and when the last one was.
    fn rest(&mut self, mut seen: Seen) -> (Seen, usize) {
        let mut frames = 0;
        while seen.wait < FAR_OFF {
            // A window with 100 frames a second.
            seen = self.after(seen.wait.as_secs_f64().max(0.01), vec![]);
            frames += 1;
            assert!(frames < 60, "it never stops");
        }
        (seen, frames)
    }

    /// The tooltip of a button, open and at rest.
    #[track_caller]
    fn open(&mut self, n: usize) -> Seen {
        let seen = self.on(n);
        let (seen, _) = self.rest(seen);
        assert_eq!(seen.says(), self.buttons[n].1);
        seen
    }
}

#[test]
fn the_first_one_waits_as_long_and_looks_the_same_as_a_plain_one() {
    let mut look = vec![];
    for (zoom, kind) in [
        (1., Kind::Tip),
        (1., Kind::Plain),
        (1.1, Kind::Tip),
        (1.1, Kind::Plain),
    ] {
        let mut w = toolbar();
        w.zoom = zoom;
        w.after(0.01, vec![]);
        w.buttons.iter_mut().for_each(|b| b.2 = kind);
        let start = w.on(1);
        assert!(start.none());
        let since = w.time;
        let mut seen = start;
        while seen.none() && w.time - since < 1. {
            seen = w.after(0.01, vec![]);
        }
        let waited = w.time - since;
        assert!((0.49..=0.52).contains(&waited), "{waited}");
        let (seen, _) = w.rest(seen);
        look.push((seen.only(), seen.text));
    }
    for two in look.chunks(2) {
        let [(tip, said), (plain, says)] = two else {
            unreachable!()
        };
        let apart = (tip.min - plain.min).length() + (tip.max - plain.max).length();
        assert!(apart < 0.1, "{tip:?} {plain:?}");
        assert_eq!(said[0].0, says[0].0);
        assert!(said[0].1.distance(says[0].1) < 0.1);
    }
    // A button without a text has none.
    let mut w = toolbar();
    w.buttons[0].1 = "";
    w.on(0);
    assert!(w.after(1., vec![]).none());
}

#[test]
fn waiting_costs_one_frame_and_a_tooltip_at_rest_none() {
    let mut w = toolbar();
    w.on(0);
    // There is one frame to wait for.
    let seen = w.calm();
    let opens = seen.wait.as_secs_f32();
    assert!((0.45..=0.5).contains(&opens), "{opens}");
    // The rest are those in which it appears, and egui's last one.
    let (seen, frames) = w.rest(seen);
    assert_eq!(seen.says(), "Files");
    assert!(frames <= 10, "{frames}");
    // Also while something else draws.
    assert_eq!(w.after(1., vec![]).wait, Duration::MAX);
    // Without a button there is nothing to ask for.
    assert!(w.to(pos2(20., 300.)).none());
    assert_eq!(w.calm().wait, Duration::MAX);
    // Another button without a text is no reason either.
    w.buttons[0].2 = Kind::Nothing;
    w.on(0);
    assert_eq!(w.calm().wait, Duration::MAX);
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn letters_of_another_script_are_there_as_soon_as_it_opens() {
    let mut w = toolbar();
    w.buttons[0].1 = "文件";
    let mut seen = w.on(0);
    while seen.none() {
        seen = w.after(seen.wait.as_secs_f64().max(0.01), vec![]);
    }
    let there = |f: &mut egui::epaint::FontsView<'_>| {
        f.has_glyphs(&egui::FontId::proportional(14.), "文件")
    };
    assert!(w.ctx.fonts_mut(there));
    let first = seen.only();
    assert_eq!(w.rest(seen).0.only(), first);
}

#[test]
fn it_glides_to_the_neighbour_and_takes_its_width() {
    let mut w = toolbar();
    let first = w.open(0);
    let (from, ink) = (first.only(), first.ink);
    let mut seen = w.on(1);
    assert_ne!(seen.ink, ink);
    // There at once, with the new text in the old place.
    assert_eq!(seen.says(), w.buttons[1].1);
    assert_eq!(seen.only(), from);
    let start = w.time;
    let mut last = from;
    while seen.wait < FAR_OFF {
        seen = w.after(0.01, vec![]);
        let now = seen.only();
        assert!(now.left() >= last.left() && now.width() >= last.width());
        assert_eq!(now.y_range(), from.y_range());
        // The text goes along with the box.
        assert!((seen.text[0].1.x - now.left() - 7.).abs() < 0.6 || seen.text[0].1.x > now.left());
        if w.time - start < 0.11 {
            assert!(now != from, "it stands still");
        }
        if now != last {
            assert!(w.time - start < 0.135, "too slow");
        }
        last = now;
    }
    assert_eq!(seen.ink, ink);
    let plain = |w: &mut Window, n: usize| {
        let mut other = toolbar();
        other.size = w.size;
        other.open(n).only()
    };
    assert_eq!(last, plain(&mut w, 1));
    // Back to a short name, and on before it has arrived.
    w.on(2);
    w.after(0.05, vec![]);
    let on_the_way = w.after(0.01, vec![]).only();
    let turned = w.on(3).only();
    assert!(turned.left() >= on_the_way.left() - 0.01);
    let seen = w.after(0.01, vec![]);
    let (seen, _) = w.rest(seen);
    assert_eq!(seen.only(), plain(&mut w, 3));
}

#[test]
fn a_far_button_has_it_at_once_in_its_own_place() {
    // Also in the same row.
    for y in [300., 100.] {
        let mut w = toolbar();
        w.buttons.push((button(450., y), "Settings", Kind::Tip));
        // At the first one, the only place is above.
        w.clear = vec![Rect::from_min_max(pos2(90., 132.), pos2(131., 250.))];
        assert_eq!(w.open(0).only().bottom(), 96.);
        let far = w.on(4);
        assert_eq!(far.says(), "Settings");
        let there = far.only();
        let (seen, _) = w.rest(far);
        assert_eq!(seen.only(), there);
        assert_eq!(there.left_top(), pos2(450., y + 34.));
    }
}

#[test]
fn between_two_buttons_it_stays_for_a_moment_and_then_the_wait_is_back() {
    let mut w = toolbar();
    // egui counts the next 5 points as the button. This is wider.
    for (n, b) in w.buttons.iter_mut().enumerate() {
        b.0 = b.0.translate(vec2(9. * n as f32, 0.));
    }
    w.after(0.01, vec![]);
    let shown = w.open(0).only();
    // In the space between them, it neither moves nor blinks.
    let gap = pos2(136., 115.);
    let seen = w.to(gap);
    assert_eq!((seen.only(), seen.says()), (shown, "Files"));
    assert!(!w.on(1).none(), "the next one has to be there at once");
    let seen = w.after(0.2, vec![]);
    w.rest(seen);
    // It does not stay there, and asks for one frame to go.
    assert!(!w.to(gap).none());
    let seen = w.calm();
    let rest = seen.wait.as_secs_f32();
    assert!(!seen.none() && (0.15..0.2).contains(&rest), "{rest}");
    let (seen, frames) = w.rest(seen);
    assert!(seen.none() && frames == 1, "{frames}");
    w.after(0.1, vec![]);
    assert!(w.on(1).none());
    assert!(w.after(0.4, vec![]).none());
    // Away from the buttons it goes at once. For a moment, the way back is short.
    w.open(1);
    assert!(w.to(pos2(150., 200.)).none());
    assert!(!w.on(1).none());
    assert!(w.to(pos2(150., 200.)).none());
    w.after(0.25, vec![]);
    assert!(w.on(1).none());
}

#[test]
fn it_stays_in_the_window_beside_the_button() {
    for (size, at) in [
        (vec2(600., 400.), pos2(568., 100.)),
        (vec2(600., 400.), pos2(100., 368.)),
        (vec2(600., 400.), pos2(568., 368.)),
        (vec2(600., 400.), pos2(2., 2.)),
        // Barely wider than the text.
        (vec2(190., 100.), pos2(80., 30.)),
        (vec2(190., 70.), pos2(150., 38.)),
    ] {
        let place = button(at.x, at.y);
        let mut w = window(vec![(place, "Search everywhere · ⌘K", Kind::Tip)]);
        w.size = size;
        w.after(0.01, vec![]);
        let shown = w.open(0).only();
        assert!(
            Rect::from_min_size(Pos2::ZERO, size).contains_rect(shown),
            "{size:?} {at:?}"
        );
        assert!(!shown.intersects(place), "{size:?} {at:?} {shown:?}");
    }
    // A long text wraps, and nothing shows where it would cover its button.
    let long = "A very long text that says a good deal more than what a button is called by anyone";
    let mut w = window(vec![(button(80., 60.), long, Kind::Tip)]);
    w.size = vec2(240., 190.);
    w.after(0.01, vec![]);
    let shown = w.open(0).only();
    assert!(shown.height() > 40. && shown.width() < 240.);
    w.size = vec2(100., 60.);
    w.to(pos2(5., 5.));
    w.after(1., vec![]);
    let seen = w.on(0);
    assert!(w.rest(seen).0.none());
}

#[test]
fn a_press_a_key_and_scrolling_end_it() {
    let press = |w: &Window, pressed| Event::PointerButton {
        pos: w.pointer,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let key = |key, pressed| Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let wheel = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0., -20.),
        modifiers: Modifiers::NONE,
    };
    let mut w = toolbar();
    for act in 0..5 {
        w.open(0);
        let events = match act {
            0 => vec![press(&w, true)],
            1 => vec![key(Key::A, true), key(Key::A, false)],
            2 => vec![Event::Text("a".into())],
            3 => vec![Event::Ime(egui::ImeEvent::Commit("あ".into()))],
            _ => vec![wheel.clone()],
        };
        assert!(w.after(0.01, events).none(), "{act}");
        if act == 0 {
            // The button is down, and up again.
            assert!(w.after(1., vec![]).none());
            assert!(w.after(0.01, vec![press(&w, false)]).none());
        }
        if act < 4 {
            // A hand on the mouse is never quite still.
            assert!(w.after(1., vec![]).none(), "{act}");
            w.to(w.pointer + vec2(1., 1.));
            assert!(w.after(1., vec![]).none(), "{act}");
            // The neighbour waits like the first one.
            let next = w.on(1);
            assert!(next.none(), "{act}");
            assert!(!w.rest(next).0.none(), "{act}");
        } else {
            let still = w.after(0.1, vec![]);
            assert!(still.none());
            assert!(!w.rest(still).0.none(), "once the page rests");
        }
        w.to(pos2(20., 300.));
        w.after(1., vec![]);
    }
}

#[test]
fn a_dialog_or_a_menu_ends_it_without_a_press() {
    for menu in [false, true] {
        let mut w = toolbar();
        w.open(0);
        *(if menu { &mut w.menu } else { &mut w.dialog }) = true;
        // The layer above counts from the frame after the one that opened it.
        w.after(0.01, vec![]);
        let seen = w.after(0.01, vec![]);
        assert!(seen.none(), "{menu}");
        assert!(w.on(1).none());
        assert!(w.after(1., vec![]).none(), "{menu}");
    }
    // A button of the dialog waits like the first one, also below the pointer.
    for at in [pos2(300., 200.), pos2(115., 115.)] {
        let mut w = toolbar();
        w.buttons[0].0 = Rect::from_center_size(at, vec2(30., 30.));
        w.open(0);
        w.dialog = true;
        w.after(0.01, vec![]);
        w.after(0.01, vec![]);
        let seen = w.to(pos2(301., 200.));
        assert!(seen.none(), "{at:?} {:?}", seen.text);
        assert_eq!(w.rest(seen).0.says(), "Close");
    }
}

#[test]
fn reduce_motion_moves_it_at_once() {
    let mut w = toolbar();
    w.ctx.style_mut(|s| s.animation_time = 0.);
    w.on(0);
    let seen = w.calm();
    // The one in which it opens, fully there.
    let (seen, frames) = w.rest(seen);
    assert_eq!((seen.says(), frames), ("Files", 1));
    let next = w.on(1).only();
    assert_eq!(next.left(), 134.);
    let seen = w.calm();
    assert_eq!((seen.only(), seen.wait), (next, Duration::MAX));
}

#[test]
fn it_keeps_out_of_a_page_and_beside_a_column() {
    // A bar above a native view that fills the rest of the window.
    let mut w = toolbar();
    w.clear = vec![Rect::from_min_max(pos2(0., 134.), pos2(600., 400.))];
    for n in 0..4 {
        let shown = w.open(n).only();
        assert_eq!(shown.bottom(), 96.);
    }
    // A view beside the button only moves the box along.
    let mut w = toolbar();
    w.clear = vec![Rect::from_min_max(pos2(180., 0.), pos2(600., 400.))];
    let shown = w.open(1).only();
    assert!(shown.top() == 134. && shown.right() <= 180., "{shown:?}");

    // Where the page leaves no room, none is better than half of one.
    let page = Rect::from_min_max(pos2(0., 40.), pos2(560., 400.));
    let mut w = window(vec![(button(565., 360.), "Settings", Kind::Tip)]);
    w.clear = vec![page, Rect::from_min_max(pos2(560., 0.), pos2(600., 400.))];
    w.on(0);
    let seen = w.calm();
    assert!(w.rest(seen).0.none());

    // Or a place far away from the button.
    let strip = Rect::from_min_size(Pos2::ZERO, vec2(40., 400.));
    let mut w = window(vec![(button(5., 100.), "Files", Kind::Tip)]);
    w.clear = vec![strip, Rect::from_min_max(pos2(40., 0.), pos2(300., 400.))];
    w.on(0);
    let seen = w.calm();
    assert!(w.rest(seen).0.none());
    // Or one that is too narrow for the text.
    let long = "Search everywhere in all folders";
    let mut w = window(vec![(button(5., 100.), long, Kind::Tip)]);
    w.clear = vec![Rect::from_min_max(pos2(60., 0.), pos2(600., 400.))];
    w.on(0);
    let seen = w.calm();
    assert!(w.rest(seen).0.none());

    // A view between two places is no way for the box.
    let names = [(100., "Files"), (160., "Git")];
    let mut w = window(names.map(|(x, n)| (button(x, 100.), n, Kind::Tip)).into());
    w.open(0);
    assert_eq!(w.on(1).only().left(), 100.);
    w.to(pos2(20., 300.));
    w.after(1., vec![]);
    let view = Rect::from_min_max(pos2(150., 130.), pos2(157., 400.));
    w.clear = vec![view];
    assert!(w.open(0).only().right() < 150.);
    assert_eq!(w.on(1).only().left(), 160.);

    // Above the first button, it stays above the next.
    let mut w = toolbar();
    w.clear = vec![Rect::from_min_max(pos2(90., 132.), pos2(131., 250.))];
    assert_eq!(w.open(0).only().bottom(), 96.);
    assert_eq!(w.open(1).only().bottom(), 96.);

    // From a column to a row, it does not cover the rest of the row.
    let mut w = toolbar();
    w.buttons.push((button(5., 100.), "Sidebar", Kind::Tip));
    w.buttons[0].0 = button(50., 100.);
    w.clear = vec![strip];
    assert_eq!(w.open(4).only().left(), 44.);
    assert_eq!(w.open(0).only().top(), 134.);

    // The last button of a column, with two lines.
    let mut w = window(vec![(button(5., 368.), "Settings\nLast", Kind::Tip)]);
    w.clear = vec![strip];
    let shown = w.open(0).only();
    assert!(shown.bottom() <= 398. && shown.left() == 44.);

    // Buttons above each other at both sides of the window.
    for (x, strip) in [(5., 0.), (565., 560.)] {
        let names = ["Files", "Search everywhere", "Git"];
        let place = |(n, name)| (button(x, 5. + 34. * n as f32), name, Kind::Tip);
        let mut w = window(names.into_iter().enumerate().map(place).collect());
        let strip = Rect::from_min_size(pos2(strip, 0.), vec2(40., 400.));
        w.clear = vec![strip];
        let first = w.open(0).only();
        assert!(!first.intersects(strip));
        w.on(1);
        let way = w.after(0.03, vec![]).only();
        assert!(way.center().y > first.center().y && !way.intersects(strip));
        let beside = w.open(1).only().center().y - w.buttons[1].0.center().y;
        assert!(beside.abs() < 1., "{beside}");
    }
}

#[test]
fn a_column_is_a_place_only_if_there_is_no_other() {
    // A line right below a column, as below the rail at the left.
    let rail = Rect::from_min_max(Pos2::ZERO, pos2(40., 376.));
    let line = |x: f32| Rect::from_min_size(pos2(x, 380.), vec2(18., 18.));
    let mut w = window(vec![
        (line(5.), "Agents", Kind::Tip),
        (line(45.), "Keys", Kind::Tip),
    ]);
    w.columns = vec![rail];
    let shown = w.open(0).only();
    assert!(shown.bottom() == 376. && shown.intersects(rail));
    // The next one is beside it, and the box does not go over the column.
    let shown = w.on(1).only();
    assert!(shown.left() == 45. && !shown.intersects(rail), "{shown:?}");

    // It counts only while it is there.
    let mut w = toolbar();
    w.columns = vec![Rect::from_min_max(pos2(90., 132.), pos2(131., 250.))];
    assert_eq!(w.open(0).only().bottom(), 96.);
    w.to(pos2(20., 300.));
    w.after(1., vec![]);
    w.columns.clear();
    assert_eq!(w.open(0).only().top(), 134.);
}

#[test]
fn it_does_not_glide_over_the_pointer() {
    // The box of the lower button starts below the hand, the other one above it.
    let small = Rect::from_min_size(pos2(100., 102.), vec2(26., 26.));
    let mut w = window(vec![
        (small, "Files", Kind::Tip),
        (button(130., 100.), "Search everywhere", Kind::Tip),
    ]);
    let first = w.open(0).only();
    let hand = pos2(145., 133.);
    assert!(first.top() < hand.y);
    let shown = w.to(hand).only();
    assert!(shown.left() == 130. && !shown.contains(hand), "{shown:?}");
}

#[test]
fn it_never_covers_the_button_or_the_pointer_on_any_way() {
    // Rows below each other, a toolbar above them and a few in odd places.
    let mut all: Vec<_> = (0..5)
        .map(|n| (button(20. + 34. * n as f32, 10.), "Tool", Kind::Tip))
        .collect();
    for n in 0..8 {
        let row = Rect::from_min_size(pos2(20., 50. + 28. * n as f32), vec2(220., 28.));
        all.push((row, "A row with a longer name", Kind::Tip));
        let mark = Rect::from_min_size(pos2(244., 54. + 28. * n as f32), vec2(20., 20.));
        all.push((mark, "Remove", Kind::Tip));
    }
    all.push((button(560., 365.), "Settings", Kind::Tip));
    let mut w = window(all);
    let screen = Rect::from_min_size(Pos2::ZERO, w.size);
    let stops = [
        pos2(35., 25.),
        pos2(180., 25.),
        pos2(180., 270.),
        pos2(254., 270.),
        pos2(254., 60.),
        pos2(30., 200.),
        pos2(170., 20.),
        pos2(575., 380.),
    ];
    let mut shown = 0;
    for steps in [4, 11, 40] {
        w.open(0);
        for way in stops.windows(2) {
            for n in 1..=steps {
                let seen = w.to(way[0].lerp(way[1], n as f32 / steps as f32));
                let Some(now) = seen.boxes.first() else {
                    continue;
                };
                shown += 1;
                assert_eq!(seen.boxes.len(), 1);
                assert!(screen.contains_rect(*now), "{now:?}");
                assert!(!now.contains(w.pointer), "{now:?} {:?}", w.pointer);
                let at = w.buttons.iter().find(|b| b.0.contains(w.pointer));
                assert!(
                    at.is_none_or(|b| !b.0.intersects(*now)),
                    "{now:?} {at:?}",
                    at = at.map(|b| b.0)
                );
            }
        }
    }
    assert!(shown > 150, "{shown}");
    // Off the button in one step, onto the box.
    let mut w = toolbar();
    let onto = pos2(115., 142.);
    assert!(w.open(0).only().contains(onto));
    assert!(w.to(onto).none());
    // Slowly down, off the button and onto the place of the box. egui counts the
    // first points there as the button.
    for start in [false, true] {
        for n in 0..60 {
            let at = pos2(115., 125. + n as f32 * 0.5);
            if start {
                w.to(pos2(20., 300.));
                w.after(1., vec![]);
            } else if n == 0 {
                w.open(0);
            }
            let mut seen = w.to(at);
            if start {
                seen = w.after(0.6, vec![]);
            }
            let clear = seen.boxes.iter().all(|b| !b.contains(at));
            assert!(clear, "{at:?} {:?}", seen.boxes);
        }
    }
}

#[test]
fn a_plain_one_follows_at_once_and_there_are_never_two() {
    let mut w = toolbar();
    w.buttons[1].2 = Kind::Plain;
    w.open(0);
    w.after(5., vec![]);
    w.on(1);
    // The first frame of a plain one has no size yet.
    let plain = w.after(0.01, vec![]);
    assert_eq!(plain.says(), w.buttons[1].1);
    let seen = w.on(2);
    // egui lets the old one go first.
    let seen = if seen.none() { w.on(2) } else { seen };
    assert_eq!(seen.says(), "Git");
    // Close to the button before, which the box would wait for.
    let mut w = toolbar();
    w.buttons[1].2 = Kind::Plain;
    w.open(0);
    w.to(pos2(137., 115.));
    for _ in 0..30 {
        let seen = w.after(0.01, vec![]);
        assert_eq!(seen.says(), w.buttons[1].1);
    }
    // A button inside of something with a plain tooltip.
    let mut w = window(vec![(button(100., 100.), "Copy", Kind::Tip)]);
    for _ in 0..80 {
        w.time += 0.01;
        let input = RawInput {
            time: Some(w.time),
            events: vec![Event::PointerMoved(pos2(110., 110.))],
            ..Default::default()
        };
        let _ = w.ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let inner = Rect::from_min_size(pos2(100., 100.), vec2(20., 20.));
                let outer = inner.expand(60.);
                ui.interact(inner, Id::new("inner"), Sense::hover())
                    .tip("Pace");
                ui.interact(outer, Id::new("outer"), Sense::hover())
                    .tip("Recorded");
            });
            let tooltip = ctx.plugin_or_default::<Tooltip>();
            let tooltip = tooltip.lock();
            assert!(tooltip.button.as_ref().is_none_or(|b| b.text == "Pace"));
        });
    }
}

#[test]
fn a_second_text_goes_below_the_first_and_says_nothing_twice() {
    let ctx = Context::default();
    let (mut text, mut time) = (String::new(), 0.);
    let mut say = |texts: &[&str]| {
        for _ in 0..3 {
            time += 1.;
            let input = RawInput {
                time: Some(time),
                events: vec![Event::PointerMoved(pos2(10., 10.))],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let r = Rect::from_min_size(Pos2::ZERO, vec2(30., 30.));
                    let resp = ui.interact(r, Id::new("button"), Sense::click());
                    texts.iter().fold(resp, |resp, text| resp.tip(text));
                });
                let tooltip = ctx.plugin_or_default::<Tooltip>();
                let button = tooltip.lock().button.clone();
                text = button.map(|b| b.text).unwrap_or_default();
            });
        }
        std::mem::take(&mut text)
    };
    assert_eq!(say(&["Terminal", "⌘J"]), "Terminal\n⌘J");
    assert_eq!(say(&["Hopper", "Open Hopper"]), "Open Hopper");
    assert_eq!(say(&["Stop all", "Stop all"]), "Stop all");
    assert_eq!(say(&["", "Only this"]), "Only this");
}

#[test]
fn a_screen_reader_hears_the_same_names() {
    let mut w = toolbar();
    w.ctx.enable_accesskit();
    let names: Vec<_> = w.buttons.iter().map(|b| b.1.to_owned()).collect();
    let sorted = |mut names: Vec<String>| {
        names.sort();
        names
    };
    assert_eq!(sorted(w.after(0.01, vec![]).names), sorted(names.clone()));
    w.open(0);
    let seen = w.on(1);
    assert_eq!(sorted(seen.names), sorted(names));
    assert_eq!(seen.said, [w.buttons[1].1]);
}

#[test]
fn it_goes_with_a_button_that_moves() {
    let mut w = toolbar();
    let before = w.open(0).only();
    w.buttons[0].0 = w.buttons[0].0.translate(vec2(-6., 4.));
    w.to(w.buttons[0].0.center());
    let after = w.calm();
    assert_eq!(after.only(), before.translate(vec2(-6., 4.)));
    assert_eq!(after.wait, Duration::MAX);
    // The same button with another name, as after a click.
    w.buttons[0].1 = "Hide the files";
    let seen = w.after(0.01, vec![]);
    assert_eq!(seen.says(), "Hide the files");
    assert!(seen.wait < FAR_OFF);
    assert!(w.rest(seen).0.only().width() > before.width());
}
