//! Rows that open a gap for the one being dragged: the waiting prompts and the
//! session tabs, with the pointer in the whole window.
use super::*;
use egui::{Event, Pos2, ViewportCommand, pos2, vec2};

const SIZE: [u32; 2] = [1240, 800];
const GRIP: &str = "Drag to reorder · or press ↑ and ↓";

// One frame of a screen with 100 frames a second.
fn next(app: &mut App, ctx: &Context, events: Vec<Event>) -> egui::FullOutput {
    let time = ctx.input(|i| i.time) + 0.01;
    frame(app, ctx, SIZE, time, events)
}
// The frames until everything has reached its place and egui has decided on a tooltip.
fn rest(app: &mut App, ctx: &Context) -> egui::FullOutput {
    // The animation uses frame time, but the autosave uses wall time. Finish a pending save
    // here so its completion cannot request a repaint on the frame we check for idle.
    if app.save_at.is_some() || app.store.saving() {
        assert!(app.save_now());
    }
    for _ in 0..80 {
        next(app, ctx, vec![]);
    }
    next(app, ctx, vec![])
}
fn hold(app: &mut App, ctx: &Context, from: Pos2, by: egui::Vec2) -> egui::FullOutput {
    next(app, ctx, hover(from));
    next(app, ctx, vec![primary(from, true)]);
    next(app, ctx, hover(from + by * 0.5));
    next(app, ctx, hover(from + by))
}
fn wait(out: &egui::FullOutput) -> Duration {
    out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
}
fn queue(app: &App) -> String {
    let texts = app.desk.session().queue.iter();
    texts.map(|p| &*p.draft.text).collect::<Vec<_>>().join(" ")
}
fn add(app: &mut App, text: &str) {
    let s = app.desk.session_mut();
    s.queue.push_back(Pending::plain(s.order.clone(), text));
}
fn waiting(texts: &str) -> Result<(tempfile::TempDir, App, Context)> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    app.sidebar = false;
    app.desk.session_mut().folders = vec![dir.path().to_owned()];
    app.desk.session_mut().paused = true;
    for text in texts.split(' ') {
        add(&mut app, text);
    }
    settled(&mut app, &ctx, SIZE, 0.);
    Ok((dir, app, ctx))
}
// Where a prompt is held, and how high the rows are.
fn grip(app: &mut App, ctx: &Context, text: &str) -> (Pos2, f32) {
    let out = rest(app, ctx);
    let grips = chat_transcript::controls(&out, egui::accesskit::Role::Button, GRIP);
    let y = label_pos(&out, text).y;
    (pos2(grips[0].x, y), grips[1].y - grips[0].y)
}
fn row(out: &egui::FullOutput, text: &str) -> f32 {
    label_pos(out, text).y
}

#[test]
fn the_others_open_a_gap_and_the_prompt_glides_into_it() -> Result<()> {
    let (_dir, mut app, ctx) = waiting("one two three four")?;
    let (at, step) = grip(&mut app, &ctx, "one");
    let before = rest(&mut app, &ctx);
    let place = |n: f32| row(&before, "one") + n * step;
    let near = |a: f32, b: f32| (a - b).abs() < 0.6;

    let by = vec2(0., 2. * step + 6.);
    hold(&mut app, &ctx, at, by);
    let out = next(&mut app, &ctx, vec![]);
    // The held row is at the pointer at once and the others are on their way.
    assert!(near(row(&out, "one"), at.y + by.y));
    let two = row(&out, "two");
    assert!(two < place(1.) && two > place(0.), "{two}");
    assert_eq!(wait(&out), Duration::ZERO);
    // The gap is open in less than a fifth of a second.
    for _ in 0..17 {
        next(&mut app, &ctx, vec![]);
    }
    let out = next(&mut app, &ctx, vec![]);
    for (text, n) in [("two", 0.), ("three", 1.), ("four", 3.)] {
        assert!(near(row(&out, text), place(n)), "{text}");
    }
    assert_eq!(queue(&app), "one two three four");
    assert!(app.save_at.is_none());
    // Holding still needs no frames.
    let out = rest(&mut app, &ctx);
    assert!(wait(&out) > Duration::ZERO);

    next(&mut app, &ctx, vec![primary(at + by, false)]);
    assert_eq!(queue(&app), "two three one four");
    assert!(app.save_at.is_some());
    // The others stay where they are, and the row lands between them.
    let out = next(&mut app, &ctx, vec![]);
    for (text, n) in [("two", 0.), ("three", 1.), ("four", 3.)] {
        assert!(near(row(&out, text), place(n)), "{text}");
    }
    let one = row(&out, "one");
    assert!(one > place(2.) + 1. && one < place(2.) + 6., "{one}");
    let out = rest(&mut app, &ctx);
    assert!(near(row(&out, "one"), place(2.)));
    assert!(wait(&out) > Duration::ZERO);
    Ok(())
}

/// Slow frames that hear a letter with the press, and then all the rest or all but the drop.
#[test]
fn a_prompt_is_dragged_right_after_typing_too() -> Result<()> {
    for together in [true, false] {
        let (_dir, mut app, ctx) = waiting("one two three")?;
        let (from, step) = grip(&mut app, &ctx, "one");
        app.focus_prompt = true;
        rest(&mut app, &ctx);
        let to = from + vec2(0., 2. * step + 6.);
        let mut way = [hover(from + vec2(0., step)), hover(to)].concat();
        let mut frames = vec![[typed("b"), hover(from), vec![primary(from, true)]].concat()];
        if together {
            way.push(primary(to, false));
            frames.push(way);
        } else {
            frames.extend([way, vec![primary(to, false)]]);
        }
        for events in frames {
            let time = ctx.input(|i| i.time) + 0.2;
            frame(&mut app, &ctx, SIZE, time, events);
        }
        rest(&mut app, &ctx);
        assert_eq!(queue(&app), "two three one", "{together}");
        assert_eq!(app.desk.session().draft.text, "b");
    }
    Ok(())
}

/// The whole drag is in one slow frame, and the drop waits for the next.
#[test]
fn what_comes_after_a_quick_drop_does_not_undo_it() -> Result<()> {
    for then in [
        vec![key(Key::Escape)],
        vec![egui::Event::WindowFocused(false)],
    ] {
        let (_dir, mut app, ctx) = waiting("one two three")?;
        let (from, step) = grip(&mut app, &ctx, "one");
        let to = from + vec2(0., 2. * step + 6.);
        let way = [hover(from + vec2(0., step)), hover(to)].concat();
        for events in [
            [hover(from), vec![primary(from, true)]].concat(),
            [way, vec![primary(to, false)]].concat(),
            then,
        ] {
            let time = ctx.input(|i| i.time) + 0.2;
            frame(&mut app, &ctx, SIZE, time, events);
        }
        rest(&mut app, &ctx);
        assert_eq!(queue(&app), "two three one");
    }
    Ok(())
}

/// The system would move the window until the next click.
#[test]
fn the_window_is_not_dragged_once_the_button_is_up() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    rest(&mut app, &ctx);
    let from = pos2(SIZE[0] as f32 - 200., 18.);
    let to = from + vec2(60., 0.);
    let press = [hover(from), vec![primary(from, true)]].concat();
    let drop = [hover(to), vec![primary(to, false)]].concat();
    for (frames, asks) in [
        (vec![[press.clone(), drop.clone()].concat()], 0),
        (vec![press, drop], 1),
    ] {
        let mut asked = 0;
        for events in frames.into_iter().chain([vec![], vec![], vec![]]) {
            let time = ctx.input(|i| i.time) + 0.2;
            let out = frame(&mut app, &ctx, SIZE, time, events);
            let commands = out.viewport_output.values().flat_map(|v| &v.commands);
            asked += commands
                .filter(|c| matches!(c, egui::ViewportCommand::StartDrag))
                .count();
        }
        assert_eq!(asked, asks);
    }
    Ok(())
}

#[test]
fn escape_or_a_drop_beside_the_queue_puts_the_prompt_back() -> Result<()> {
    let (_dir, mut app, ctx) = waiting("one two three")?;
    app.desk.session_mut().draft.text = "A draft".into();
    app.focus_prompt = true;
    app.find_in_chat();
    let (at, step) = grip(&mut app, &ctx, "one");
    let focus = ctx.memory(|m| m.focused());
    assert!(focus.is_some());
    let before = rest(&mut app, &ctx);
    let same = |out: &egui::FullOutput| {
        for text in ["one", "two", "three"] {
            assert_eq!(row(out, text), row(&before, text), "{text}");
        }
    };

    let by = vec2(0., 2. * step);
    hold(&mut app, &ctx, at, by);
    rest(&mut app, &ctx);
    let out = next(&mut app, &ctx, vec![key(Key::Escape)]);
    assert!(row(&out, "two") < row(&before, "two"), "glides back");
    same(&rest(&mut app, &ctx));
    // Nothing else took the key, and the button that is still down moves nothing.
    assert_eq!(ctx.memory(|m| m.focused()), focus);
    next(&mut app, &ctx, hover(at + by * 0.5));
    next(&mut app, &ctx, vec![primary(at + by * 0.5, false)]);
    same(&rest(&mut app, &ctx));
    assert_eq!(queue(&app), "one two three");

    // Far away the gap closes before the button goes up.
    hold(&mut app, &ctx, at, by);
    let away = pos2(at.x, 200.);
    next(&mut app, &ctx, hover(away));
    let out = rest(&mut app, &ctx);
    assert!(row(&out, "two") >= row(&before, "two") - 0.5);
    next(&mut app, &ctx, vec![primary(away, false)]);
    same(&rest(&mut app, &ctx));
    assert_eq!(queue(&app), "one two three");
    // Both in one frame, or with the other button, move nothing either.
    hold(&mut app, &ctx, at, by);
    let both = vec![key(Key::Escape), primary(at + by, false)];
    next(&mut app, &ctx, both);
    rest(&mut app, &ctx);
    let second = |pressed| pointer(at, egui::PointerButton::Secondary, pressed);
    next(&mut app, &ctx, vec![second(true)]);
    next(&mut app, &ctx, hover(at + by));
    next(&mut app, &ctx, vec![second(false)]);
    same(&rest(&mut app, &ctx));
    assert_eq!(queue(&app), "one two three");
    // The next Escape is an ordinary one again.
    next(&mut app, &ctx, vec![key(Key::Escape)]);
    assert_ne!(ctx.memory(|m| m.focused()), focus);
    Ok(())
}

#[test]
fn a_drag_goes_on_outside_the_window_and_ends_there() -> Result<()> {
    let gone = || vec![Event::PointerGone];
    let (_dir, mut app, ctx) = tabs(3)?;
    let before = rest(&mut app, &ctx);
    let at = tab(&before, "Cart");
    let step = tab(&before, "Refunds").x - at.x;
    let above = pos2(at.x + step, -12.);
    // What the system says of the button when the window hears nothing of it.
    let button = |down: bool| {
        let mut input = egui::RawInput::default();
        motion::reorder::watch(&ctx, &mut input, || down);
        input.events
    };

    // Out over the top edge, a while without a word, and in again.
    let leave = |app: &mut App| {
        hold(app, &ctx, at, above - at);
        next(app, &ctx, gone());
        let out = rest(app, &ctx);
        assert_eq!(tab(&out, "Cart").x, above.x);
        assert_eq!(tab(&out, "Refunds").x, at.x);
        assert!(app.on_tab);
        assert!(wait(&out) > Duration::ZERO, "{:?}", ctx.repaint_causes());
        assert_eq!(app.desk.open_tabs, [0, 1, 2]);
    };
    leave(&mut app);
    let back = at + vec2(2. * step, 0.);
    next(&mut app, &ctx, hover(back));
    next(&mut app, &ctx, vec![primary(back, false)]);
    assert_eq!(app.desk.open_tabs, [1, 2, 0]);

    // Let go outside, close to the tabs or far from them.
    for (end, expected) in [(above, [1, 0, 2]), (pos2(above.x, -200.), [0, 1, 2])] {
        app.desk.open_tabs = vec![0, 1, 2];
        rest(&mut app, &ctx);
        leave(&mut app);
        next(&mut app, &ctx, vec![primary(end, false)]);
        next(&mut app, &ctx, gone());
        assert_eq!(app.desk.open_tabs, expected);
        let out = rest(&mut app, &ctx);
        assert!(!app.on_tab);
        assert!(wait(&out) > Duration::ZERO, "{:?}", ctx.repaint_causes());
    }
    // The button goes up before the pointer moves again, and only the system knows.
    app.desk.open_tabs = vec![0, 1, 2];
    rest(&mut app, &ctx);
    assert!(button(false).is_empty());
    hold(&mut app, &ctx, at, above - at);
    assert!(button(false).is_empty(), "its release is on its way");
    next(&mut app, &ctx, hover(at));
    next(&mut app, &ctx, vec![primary(at, false)]);
    rest(&mut app, &ctx);
    leave(&mut app);
    assert!(button(true).is_empty());
    let released = button(false);
    assert_eq!(released, [primary(above, false)]);
    next(&mut app, &ctx, released);
    assert_eq!(app.desk.open_tabs, [1, 0, 2]);
    rest(&mut app, &ctx);
    assert!(button(false).is_empty());

    // The queue, with another window coming to the front.
    let (_dir, mut app, ctx) = waiting("one two three")?;
    let (at, step) = grip(&mut app, &ctx, "one");
    let before = rest(&mut app, &ctx);
    let by = vec2(0., step);
    hold(&mut app, &ctx, at, by);
    next(&mut app, &ctx, gone());
    let out = rest(&mut app, &ctx);
    assert!((row(&out, "two") - row(&before, "one")).abs() < 0.6);
    next(&mut app, &ctx, vec![Event::WindowFocused(false)]);
    let out = rest(&mut app, &ctx);
    assert_eq!(row(&out, "two"), row(&before, "two"));
    next(&mut app, &ctx, hover(at + by));
    next(&mut app, &ctx, vec![primary(at + by, false)]);
    rest(&mut app, &ctx);
    assert_eq!(queue(&app), "one two three");
    Ok(())
}

#[test]
fn a_held_row_shows_a_closed_hand() -> Result<()> {
    use egui::CursorIcon::{Grab, Grabbing, PointingHand};
    let cursor = |out: &egui::FullOutput| out.platform_output.cursor_icon;
    let (_dir, mut app, ctx) = waiting("one two three")?;
    let (at, step) = grip(&mut app, &ctx, "one");
    next(&mut app, &ctx, hover(at));
    assert_eq!(cursor(&next(&mut app, &ctx, vec![])), Grab);
    let by = vec2(0., step);
    assert_eq!(cursor(&hold(&mut app, &ctx, at, by)), Grabbing);
    assert_eq!(cursor(&rest(&mut app, &ctx)), Grabbing);
    next(&mut app, &ctx, vec![primary(at + by, false)]);
    assert_eq!(cursor(&rest(&mut app, &ctx)), Grab);

    let (_dir, mut app, ctx) = tabs(3)?;
    let at = tab(&rest(&mut app, &ctx), "Cart");
    next(&mut app, &ctx, hover(at));
    assert_eq!(cursor(&next(&mut app, &ctx, vec![])), PointingHand);
    let by = vec2(60., 0.);
    assert_eq!(cursor(&hold(&mut app, &ctx, at, by)), Grabbing);
    assert_eq!(cursor(&rest(&mut app, &ctx)), Grabbing);
    next(&mut app, &ctx, vec![primary(at + by, false)]);
    assert_eq!(cursor(&rest(&mut app, &ctx)), PointingHand);
    Ok(())
}

#[test]
fn a_queue_that_changes_during_a_drag_never_moves_another_prompt() -> Result<()> {
    type Change = fn(&mut App);
    let sent: Change = |app| drop(app.desk.session_mut().queue.pop_front());
    let added: Change = |app| add(app, "new");
    let twin: Change = |app| add(app, "three");
    let removed: Change = |app| app.desk.session_mut().unqueue(2);
    let replaced: Change = |app| {
        app.desk.session_mut().queue.pop_front();
        add(app, "new");
    };
    let cleared: Change = |app| app.desk.session_mut().queue.clear();
    // "three" is dragged one row up, and then the queue changes.
    for (name, change, expected) in [
        ("sent", sent, "three two four five"),
        ("added", added, "one three two four five new"),
        ("replaced", replaced, "three two four five new"),
        // Which of the two is held is no longer sure.
        ("twin", twin, "one two three four five three"),
        ("removed", removed, "one two four five"),
        ("cleared", cleared, ""),
    ] {
        let (_dir, mut app, ctx) = waiting("one two three four five")?;
        let (at, step) = grip(&mut app, &ctx, "three");
        let mut to = at - vec2(0., step);
        hold(&mut app, &ctx, at, to - at);
        rest(&mut app, &ctx);
        change(&mut app);
        let out = rest(&mut app, &ctx);
        let now = queue(&app);
        if now != expected {
            // The list grew or shrank upwards. The last row did not move.
            let row_of = |text| expected.split(' ').position(|t| t == text).unwrap();
            let last = now.split(' ').next_back().unwrap();
            to.y = row(&out, last) - (row_of(last) - row_of("three")) as f32 * step;
        }
        next(&mut app, &ctx, hover(to));
        rest(&mut app, &ctx);
        next(&mut app, &ctx, vec![primary(to, false)]);
        let out = rest(&mut app, &ctx);
        assert_eq!(queue(&app), expected, "{name}");
        assert!(wait(&out) > Duration::ZERO, "{name}");
    }

    // Sent in the very frame of the release: what the gap showed is gone.
    for (change, expected) in [(sent, "two three four"), (replaced, "two three four new")] {
        let (_dir, mut app, ctx) = waiting("one two three four")?;
        let (at, step) = grip(&mut app, &ctx, "four");
        let to = at - vec2(0., 2. * step);
        hold(&mut app, &ctx, at, to - at);
        change(&mut app);
        next(&mut app, &ctx, vec![primary(to, false)]);
        rest(&mut app, &ctx);
        assert_eq!(queue(&app), expected);
    }

    // One of two alike goes where it was dropped.
    let (_dir, mut app, ctx) = waiting("same two same")?;
    app.desk.session_mut().queue[2].order.profiles[0].effort = "high".into();
    let (at, step) = grip(&mut app, &ctx, "two");
    let at = at + vec2(0., step);
    let to = at - vec2(0., 2. * step);
    hold(&mut app, &ctx, at, to - at);
    next(&mut app, &ctx, vec![primary(to, false)]);
    rest(&mut app, &ctx);
    assert_eq!(queue(&app), "same same two");
    let first = &app.desk.session().queue[0];
    assert_eq!(first.order.profiles[0].effort, "high");
    Ok(())
}

#[test]
fn a_prompt_and_its_check_are_lifted_together() -> Result<()> {
    let (_dir, mut app, ctx) = waiting("one ask check four")?;
    let queued = &mut app.desk.session_mut().queue;
    queued[1].draft.checked = true;
    queued[2].draft.check = true;
    let (at, step) = grip(&mut app, &ctx, "check");
    let by = vec2(0., -step);
    hold(&mut app, &ctx, at, by);
    let out = rest(&mut app, &ctx);
    let rows = ["ask", "check", "one", "four"].map(|t| row(&out, t));
    for pair in rows.windows(2) {
        assert!((pair[1] - pair[0] - step).abs() < 1., "{rows:?}");
    }
    next(&mut app, &ctx, vec![primary(at + by, false)]);
    assert_eq!(queue(&app), "ask check one four");
    // Nothing gets between the two.
    rest(&mut app, &ctx);
    let (at, step) = grip(&mut app, &ctx, "four");
    let by = vec2(0., -2. * step);
    hold(&mut app, &ctx, at, by);
    next(&mut app, &ctx, vec![primary(at + by, false)]);
    assert_eq!(queue(&app), "four ask check one");
    Ok(())
}

#[test]
fn a_long_queue_scrolls_while_a_prompt_is_held_at_its_edge() -> Result<()> {
    let (_dir, mut app, ctx) = waiting("a1 a2 a3 a4 a5 a6 a7 a8 a9")?;
    let (at, step) = grip(&mut app, &ctx, "a1");
    // Below the five and a half rows that fit.
    let by = vec2(0., 5.6 * step);
    hold(&mut app, &ctx, at, by);
    for _ in 0..10 {
        rest(&mut app, &ctx);
    }
    let out = rest(&mut app, &ctx);
    assert!(shows(&out, "a9") && wait(&out) > Duration::ZERO);
    next(&mut app, &ctx, vec![primary(at + by, false)]);
    assert_eq!(queue(&app), "a2 a3 a4 a5 a6 a7 a8 a9 a1");
    Ok(())
}

#[test]
fn the_arrows_glide_the_rows_past_each_other() -> Result<()> {
    let (_dir, mut app, ctx) = waiting("one two three")?;
    let out = rest(&mut app, &ctx);
    let tree = out.platform_output.accesskit_update.as_ref().unwrap();
    let top = |n: &egui::accesskit::Node| n.bounds().unwrap().y0;
    let grips = tree.nodes.iter().filter(|(_, n)| n.label() == Some(GRIP));
    let first = grips.min_by(|a, b| top(&a.1).total_cmp(&top(&b.1)));
    let focus = egui::accesskit::ActionRequest {
        action: egui::accesskit::Action::Focus,
        target: first.unwrap().0,
        data: None,
    };
    next(&mut app, &ctx, vec![Event::AccessKitActionRequest(focus)]);
    next(&mut app, &ctx, vec![]);
    next(&mut app, &ctx, vec![key(Key::ArrowDown)]);
    assert_eq!(queue(&app), "two one three");
    next(&mut app, &ctx, vec![]);
    let on_the_way = next(&mut app, &ctx, vec![]);
    let there = rest(&mut app, &ctx);
    assert!(row(&on_the_way, "one") > row(&out, "one"));
    assert!(row(&on_the_way, "one") < row(&there, "one"));
    assert_eq!(row(&there, "one"), row(&out, "two"));
    assert!(wait(&there) > Duration::ZERO);
    next(&mut app, &ctx, vec![key(Key::ArrowDown)]);
    assert_eq!(queue(&app), "two three one");
    Ok(())
}

#[test]
fn with_reduce_motion_the_rows_jump_to_their_places() -> Result<()> {
    let (_dir, mut app, ctx) = waiting("one two three")?;
    app.desk.appearance.reduce_motion = true;
    let (at, step) = grip(&mut app, &ctx, "one");
    let before = rest(&mut app, &ctx);
    let by = vec2(0., step + 6.);
    let out = hold(&mut app, &ctx, at, by);
    assert_eq!(row(&out, "two"), row(&before, "one"));
    assert_eq!(row(&out, "one"), row(&before, "one") + by.y);
    next(&mut app, &ctx, vec![primary(at + by, false)]);
    let out = next(&mut app, &ctx, vec![]);
    assert_eq!(queue(&app), "two one three");
    assert_eq!(row(&out, "one"), row(&before, "two"));
    Ok(())
}

const TABS: [&str; 4] = ["Cart", "Refunds", "Guide", "Rates"];

fn tabs(count: usize) -> Result<(tempfile::TempDir, App, Context)> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    app.sidebar = false;
    app.desk.sessions.clear();
    for title in &TABS[..count] {
        let mut s = model::Session::new(vec![], Route::Single(Provider::Claude));
        s.title = (*title).into();
        app.desk.sessions.push(s);
    }
    app.desk.open_tabs = (0..count).collect();
    settled(&mut app, &ctx, SIZE, 0.);
    Ok((dir, app, ctx))
}
fn tab(out: &egui::FullOutput, title: &str) -> Pos2 {
    let found = out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == title && t.pos.y < 36. => {
            Some(t.galley.rect.translate(t.pos.to_vec2()).left_center())
        }
        _ => None,
    });
    found.unwrap_or_else(|| panic!("missing tab {title}"))
}
fn moves_window(out: &egui::FullOutput) -> bool {
    let commands = &out.viewport_output[&egui::ViewportId::ROOT].commands;
    commands.contains(&ViewportCommand::StartDrag)
}

#[test]
fn session_tabs_are_put_in_order_and_stay_so() -> Result<()> {
    let (_dir, mut app, ctx) = tabs(4)?;
    let before = rest(&mut app, &ctx);
    let at = tab(&before, "Cart");
    let step = tab(&before, "Refunds").x - at.x;
    let by = vec2(2. * step + 9., 4.);
    let out = hold(&mut app, &ctx, at, by);
    assert!(app.on_tab && !moves_window(&out));
    let out = next(&mut app, &ctx, vec![]);
    let refunds = tab(&out, "Refunds").x;
    assert!(refunds < at.x + step && refunds > at.x);
    let out = rest(&mut app, &ctx);
    assert_eq!(tab(&out, "Refunds").x, at.x);
    assert_eq!(tab(&out, "Cart").x, at.x + by.x);
    assert!(wait(&out) > Duration::ZERO);
    assert_eq!(app.desk.open_tabs, [0, 1, 2, 3]);
    next(&mut app, &ctx, vec![primary(at + by, false)]);
    assert_eq!(app.desk.open_tabs, [1, 2, 0, 3]);
    assert_eq!(app.desk.active, 0);
    assert!(app.save_at.is_some());
    let out = rest(&mut app, &ctx);
    assert_eq!(tab(&out, "Cart").x, at.x + 2. * step);
    assert!(wait(&out) > Duration::ZERO);

    // Past the last one it lands at the end, and below the tabs nowhere.
    let end = pos2(SIZE[0] as f32 - 20., at.y);
    hold(&mut app, &ctx, at, end - at);
    next(&mut app, &ctx, vec![primary(end, false)]);
    assert_eq!(app.desk.open_tabs, [2, 0, 3, 1]);
    rest(&mut app, &ctx);
    let below = at + vec2(step, 200.);
    hold(&mut app, &ctx, at, below - at);
    next(&mut app, &ctx, vec![primary(below, false)]);
    rest(&mut app, &ctx);
    hold(&mut app, &ctx, at, vec2(step, 0.));
    next(&mut app, &ctx, vec![key(Key::Escape)]);
    next(&mut app, &ctx, vec![primary(at + vec2(step, 0.), false)]);
    rest(&mut app, &ctx);
    assert_eq!(app.desk.open_tabs, [2, 0, 3, 1]);

    // The next tab is the one beside it now.
    let ctrl = egui::Modifiers::CTRL;
    let t = ctx.input(|i| i.time);
    let press = vec![key_with(Key::Tab, true, ctrl)];
    frame_at_scale(&mut app, &ctx, SIZE, t + 0.1, press, 1., ctrl);
    assert_eq!(app.desk.active, 3);
    // Nothing new is saved, only the order of what was there.
    assert!(app.save_now());
    assert_eq!(saved(app)?.open_tabs, [2, 0, 3, 1]);
    Ok(())
}

#[test]
fn tabs_still_switch_close_and_open_their_menu() -> Result<()> {
    let (_dir, mut app, ctx) = tabs(3)?;
    let out = rest(&mut app, &ctx);
    // A hand that shakes a little still clicks.
    let at = tab(&out, "Guide");
    next(&mut app, &ctx, hover(at));
    next(&mut app, &ctx, vec![primary(at, true)]);
    next(&mut app, &ctx, hover(at + vec2(4., 0.)));
    next(&mut app, &ctx, vec![primary(at + vec2(4., 0.), false)]);
    assert_eq!((app.desk.active, &*app.desk.open_tabs), (2, &[0, 1, 2][..]));
    let out = click_with(&mut app, &ctx, SIZE, at, egui::PointerButton::Secondary);
    label_pos(&out, "Close tab");
    next(&mut app, &ctx, vec![key(Key::Escape)]);
    rest(&mut app, &ctx);

    // The bar beside the tabs moves the window, and so does a single tab.
    let empty = pos2(SIZE[0] as f32 - 200., 18.);
    next(&mut app, &ctx, hover(empty));
    let out = next(&mut app, &ctx, vec![primary(empty, true)]);
    assert!(!app.on_tab && moves_window(&out));
    next(&mut app, &ctx, vec![primary(empty, false)]);

    // A tab that closes while another is dragged leaves the right one.
    let out = rest(&mut app, &ctx);
    let at = tab(&out, "Guide");
    let step = tab(&out, "Refunds").x - tab(&out, "Cart").x;
    hold(&mut app, &ctx, at, vec2(-step, 0.));
    app.close_tab(&ctx, 0);
    rest(&mut app, &ctx);
    let to = at - vec2(2. * step, 0.);
    next(&mut app, &ctx, hover(to));
    next(&mut app, &ctx, vec![primary(to, false)]);
    assert_eq!(app.desk.open_tabs, [2, 1]);
    // And the dragged one itself takes the drag with it.
    let out = rest(&mut app, &ctx);
    let at = tab(&out, "Refunds");
    hold(&mut app, &ctx, at, vec2(-step, 0.));
    app.close_tab(&ctx, 1);
    let to = at - vec2(step, 0.);
    next(&mut app, &ctx, vec![primary(to, false)]);
    let out = rest(&mut app, &ctx);
    assert_eq!(app.desk.open_tabs, [2]);
    let at = tab(&out, "Guide");
    next(&mut app, &ctx, hover(at));
    let out = next(&mut app, &ctx, vec![primary(at, true)]);
    assert!(!app.on_tab && moves_window(&out));
    next(&mut app, &ctx, vec![primary(at, false)]);

    // The close mark still closes, and middle click does too.
    app.desk.open_tabs = vec![0, 1, 2];
    let out = rest(&mut app, &ctx);
    let close = "Close tab · Reopen from Sessions";
    let marks = chat_transcript::controls(&out, egui::accesskit::Role::Button, close);
    click(&mut app, &ctx, SIZE, marks[1]);
    assert_eq!(app.desk.open_tabs, [0, 2]);
    let out = rest(&mut app, &ctx);
    let at = tab(&out, "Cart");
    click_with(&mut app, &ctx, SIZE, at, egui::PointerButton::Middle);
    assert_eq!(app.desk.open_tabs, [2]);
    Ok(())
}

#[test]
fn the_tab_menu_moves_a_tab_by_mouse_and_by_keyboard() -> Result<()> {
    let (_dir, mut app, ctx) = tabs(3)?;
    let menu = |app: &mut App, title: &str| {
        let at = tab(&rest(app, &ctx), title);
        click_with(app, &ctx, SIZE, at, egui::PointerButton::Secondary)
    };
    let before = rest(&mut app, &ctx);
    let out = menu(&mut app, "Refunds");
    let at = label_pos(&out, "Move right");
    next(&mut app, &ctx, hover(at));
    next(&mut app, &ctx, vec![primary(at, true)]);
    next(&mut app, &ctx, vec![primary(at, false)]);
    assert_eq!(app.desk.open_tabs, [0, 2, 1]);
    assert!(app.save_at.is_some() && ctx.memory(|m| m.focused()).is_none());
    // It glides there.
    next(&mut app, &ctx, vec![]);
    let x = tab(&next(&mut app, &ctx, vec![]), "Refunds").x;
    assert!(x > tab(&before, "Refunds").x && x < tab(&before, "Guide").x);
    // At the ends one of the two is off.
    for (title, off) in [("Cart", "Move left"), ("Refunds", "Move right")] {
        let out = menu(&mut app, title);
        let tree = out.platform_output.accesskit_update.as_ref().unwrap();
        let disabled: Vec<_> = (tree.nodes.iter())
            .filter(|(_, n)| n.is_disabled())
            .filter_map(|(_, n)| n.label().filter(|l| l.starts_with("Move ")))
            .collect();
        assert_eq!(disabled, [off]);
        click(&mut app, &ctx, SIZE, label_pos(&out, off));
        assert_eq!(app.desk.open_tabs, [0, 2, 1]);
        next(&mut app, &ctx, vec![key(Key::Escape)]);
    }

    // The same without a mouse: open the menu on the tab, and go down to the row.
    let out = rest(&mut app, &ctx);
    let tree = out.platform_output.accesskit_update.as_ref().unwrap();
    let named = |n: &egui::accesskit::Node| n.label() == Some("Refunds");
    let focus = egui::accesskit::ActionRequest {
        action: egui::accesskit::Action::Focus,
        target: tree.nodes.iter().find(|(_, n)| named(n)).unwrap().0,
        data: None,
    };
    next(&mut app, &ctx, vec![Event::AccessKitActionRequest(focus)]);
    next(&mut app, &ctx, vec![]);
    let focused = ctx.memory(|m| m.focused());
    assert!(focused.is_some());
    for expected in [[0, 1, 2], [1, 0, 2]] {
        let t = ctx.input(|i| i.time) + 0.01;
        let shift = egui::Modifiers::SHIFT;
        let press = [true, false]
            .map(|down| key_with(Key::F10, down, shift))
            .to_vec();
        frame_at_scale(&mut app, &ctx, SIZE, t, press, 1., shift);
        rest(&mut app, &ctx);
        // Without folders the first row is Rename, and the next one Move left.
        for step in [Key::ArrowDown, Key::ArrowUp, Key::ArrowDown] {
            next(&mut app, &ctx, vec![key(step)]);
            next(&mut app, &ctx, vec![]);
        }
        next(&mut app, &ctx, vec![key(Key::Enter)]);
        assert_eq!(app.desk.open_tabs, expected);
        let out = rest(&mut app, &ctx);
        assert!(!shows(&out, "Move left"));
        // The tab has the focus again, for the next step.
        assert_eq!(ctx.memory(|m| m.focused()), focused);
    }
    // A single tab has nowhere to go.
    app.desk.open_tabs = vec![0];
    let out = menu(&mut app, "Cart");
    assert!(shows(&out, "Close tab") && !shows(&out, "Move left"));
    Ok(())
}

// The pointer for a still in the middle of a drag. The first pass lets go of
// the row of the still before, far from its list, or closes its menu.
pub(super) fn held(ctx: &Context, pass: usize) -> Vec<Event> {
    let away = pos2(620., 260.);
    let (at, by) = ctx
        .data(|d| d.get_temp::<(Pos2, egui::Vec2)>(egui::Id::new("still")))
        .unwrap_or_default();
    match pass {
        0 => vec![
            Event::PointerMoved(away),
            primary(away, false),
            key(Key::Escape),
        ],
        1 => hover(at),
        // One that goes nowhere shows the menu.
        2 | 3 if by == egui::Vec2::ZERO => {
            vec![pointer(at, egui::PointerButton::Secondary, pass == 2)]
        }
        2 => vec![primary(at, true)],
        3 => hover(at + by * 0.5),
        4 => hover(at + by),
        _ => vec![],
    }
}

pub(super) fn shots(
    ctx: &Context,
    draw: &mut impl FnMut(&mut App, &str, [u32; 2]) -> Result<()>,
) -> Result<()> {
    use crate::store::Scheme::{Dark, Light};
    let (_dir, mut app, _) = app()?;
    app.sidebar = false;
    app.desk.sessions.clear();
    for title in ["Free shipping", "Cart totals", "Refunds", "Release notes"] {
        let folders = vec![PathBuf::from("/Projects/storefront")];
        let mut s = model::Session::new(folders, Route::Single(Provider::Claude));
        s.title = title.into();
        app.desk.sessions.push(s);
    }
    app.desk.open_tabs = (0..4).collect();
    app.desk.active = 1;
    running(&mut app, ctx, Provider::Claude, working(), 12);
    let first = "Add a test for the coupon that drops below the threshold";
    let second = "Update the shipping guide";
    for text in [
        first,
        second,
        "Check the refund totals",
        "Write the release notes",
    ] {
        add(&mut app, text);
    }
    app.desk.sessions[2].label_color = Some([200, 120, 60]);
    let size = [990, 640];
    draw(&mut app, "reorder-rest", size)?;
    let still = |at: Pos2, by: egui::Vec2| {
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("still"), (at, by)));
    };
    let out = render(&mut app, ctx, size, ctx.input(|i| i.time) + 0.1);
    let row = label_pos(&out, first).y;
    let step = label_pos(&out, second).y - row;
    let text = texts(&out).find(|t| t.galley.text() == first).unwrap();
    let grip = text.pos.x - 36.;
    for (name, scheme) in [("dark", Dark), ("light", Light)] {
        app.desk.appearance.scheme = scheme;
        still(pos2(grip, row), vec2(0., 1.7 * step));
        draw(&mut app, &format!("reorder-queue-{name}"), size)?;
        for (tab, x) in [("tabs", 60.), ("tabs-active", 280.)] {
            still(pos2(x, 18.), vec2(270., 3.));
            draw(&mut app, &format!("reorder-{tab}-{name}"), size)?;
        }
        still(pos2(60., 18.), egui::Vec2::ZERO);
        draw(&mut app, &format!("reorder-menu-{name}"), size)?;
    }
    Ok(())
}
