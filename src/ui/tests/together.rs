//! Things that are open at the same time, or one after the other in the same place.
use super::*;
use egui::{Event, Popup};

const SIZE: [u32; 2] = [1240, 800];

fn next(app: &mut App, ctx: &Context, events: Vec<Event>) -> egui::FullOutput {
    let time = ctx.input(|i| i.time) + 0.01;
    frame(app, ctx, SIZE, time, events)
}
// The frames until everything has reached its place.
fn rest(app: &mut App, ctx: &Context) -> egui::FullOutput {
    for _ in 0..50 {
        next(app, ctx, vec![]);
    }
    next(app, ctx, vec![])
}
fn press(app: &mut App, ctx: &Context, key: Key, held: egui::Modifiers) {
    for down in [true, false] {
        let time = ctx.input(|i| i.time) + 0.01;
        let events = vec![key_with(key, down, held)];
        frame_at_scale(app, ctx, SIZE, time, events, 1., held);
    }
}

// As fast as a hand does it, with some frames in between.
fn double(app: &mut App, ctx: &Context, at: egui::Pos2) {
    next(app, ctx, hover(at));
    for _ in 0..2 {
        single(app, ctx, at);
    }
}
fn single(app: &mut App, ctx: &Context, at: egui::Pos2) {
    for down in [true, false] {
        for _ in 0..5 {
            next(app, ctx, vec![]);
        }
        next(app, ctx, vec![primary(at, down)]);
    }
}

#[test]
fn a_menu_does_not_stay_open_behind_a_dialog() -> Result<()> {
    let menus: [(&str, egui::PointerButton, &str); 2] = [
        ("Claude", egui::PointerButton::Primary, "Search models…"),
        ("New session", egui::PointerButton::Secondary, "Close tab"),
    ];
    for (n, (at, button, inside)) in menus.into_iter().enumerate() {
        let (_dir, mut app, ctx) = app()?;
        app.sidebar = false;
        app.desk.session_mut().order.route = Route::Single(Provider::Claude);
        let out = rest(&mut app, &ctx);
        let at = label_below(&out, at, [600., 0.][n]);
        // With a key, and by itself.
        for asked in [true, false] {
            let out = click_with(&mut app, &ctx, SIZE, at, button);
            assert!(Popup::is_any_open(&ctx) && shows(&out, inside));
            if asked {
                press(&mut app, &ctx, Key::K, command());
                assert!(app.dialog == Dialog::Palette);
            } else {
                app.dialog = Dialog::Terminal("/mcp".into());
            }
            let out = rest(&mut app, &ctx);
            assert!(
                !Popup::is_any_open(&ctx) && !shows(&out, inside),
                "{inside}"
            );
            // The way back is one Escape long.
            press(&mut app, &ctx, Key::Escape, egui::Modifiers::NONE);
            assert!(app.dialog == Dialog::None);
            rest(&mut app, &ctx);
        }
    }
    Ok(())
}

#[test]
fn a_double_click_removes_one_waiting_prompt() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    app.sidebar = false;
    let s = app.desk.session_mut();
    s.paused = true;
    for text in ["one", "two", "three", "four"] {
        s.queue.push_back(Pending::plain(s.order.clone(), text));
    }
    let left = |app: &App| {
        let texts = app.desk.session().queue.iter();
        texts.map(|p| &*p.draft.text).collect::<Vec<_>>().join(" ")
    };
    let out = rest(&mut app, &ctx);
    let role = egui::accesskit::Role::Button;
    let at = chat_transcript::controls(&out, role, "Remove from queue")[2];
    double(&mut app, &ctx, at);
    assert_eq!(left(&app), "one two four");
    // One click after the other still takes one after the other.
    rest(&mut app, &ctx);
    tap(&mut app, &ctx, SIZE, at, egui::PointerButton::Primary);
    assert_eq!(left(&app), "one four");
    Ok(())
}

#[test]
fn a_double_click_refuses_one_request() -> Result<()> {
    use provider::interaction::{Question, Request};
    let asks = serde_json::json!([{
        "id": "zone",
        "question": "Which zone?",
        "options": [{ "label": "Zone 1", "description": "" }, { "label": "Zone 2", "description": "" }]
    }]);
    for button in ["Deny", "Skip"] {
        let (_dir, mut app, ctx) = app()?;
        app.sidebar = false;
        let p = Provider::Claude;
        let asked = (1..=3).map(|id| match button {
            "Deny" => keys::approval(id),
            _ => {
                let mut ask = Request::questionnaire(Question::parse(p, &asks).unwrap());
                ask.id = id;
                Signal::Ask(ask)
            }
        });
        running(&mut app, &ctx, p, asked.collect(), 0);
        let left = |app: &App| app.jobs[&0].sides[p as usize].requests.len();
        let at = label_pos(&rest(&mut app, &ctx), button);
        double(&mut app, &ctx, at);
        assert_eq!(left(&app), 2, "{button}");
        let at = label_pos(&rest(&mut app, &ctx), button);
        tap(&mut app, &ctx, SIZE, at, egui::PointerButton::Primary);
        assert_eq!(left(&app), 1, "{button}");
    }
    Ok(())
}

#[test]
fn a_double_click_removes_one_attached_image() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let images = ["a.png", "b.png", "c.png"].map(|name| dir.path().join(name));
    app.desk.session_mut().draft.images = images.to_vec();
    let out = rest(&mut app, &ctx);
    let role = egui::accesskit::Role::Button;
    let at = chat_transcript::controls(&out, role, "Remove image")[0];
    double(&mut app, &ctx, at);
    assert_eq!(app.desk.session().draft.images, images[1..]);
    Ok(())
}

// The round button beside the message box.
#[cfg(unix)]
fn round_button(out: &egui::FullOutput, name: &str) -> egui::Pos2 {
    let tree = out.platform_output.accesskit_update.as_ref().unwrap();
    let mut nodes = tree.nodes.iter().filter_map(|(_, node)| {
        let there = node.label().is_some_and(|label| label.starts_with(name));
        node.bounds().filter(|_| there)
    });
    let r = nodes.next().unwrap();
    egui::pos2((r.x0 + r.x1) as f32 / 2., (r.y0 + r.y1) as f32 / 2.)
}

#[cfg(unix)]
#[test]
fn a_double_click_on_send_does_not_stop_the_turn() -> Result<()> {
    let (_fixture, _dir, mut app, ctx) = background::stand_in()?;
    ctx.enable_accesskit();
    let session = app.desk.session_mut();
    session.order.route = Route::Single(Provider::Claude);
    session.draft.text = "native-stop".into();
    // It has been there for longer than a double-click lasts.
    for _ in 0..3 {
        rest(&mut app, &ctx);
    }
    let out = rest(&mut app, &ctx);
    let at = round_button(&out, "Send");
    // Nor does the third click.
    double(&mut app, &ctx, at);
    single(&mut app, &ctx, at);
    let stopping = |app: &App| app.jobs.get(&0).is_none_or(Job::stopping);
    let going = !stopping(&app);
    // Somebody who goes on clicking means it.
    let mut clicks = 0;
    while !stopping(&app) && clicks < 20 {
        single(&mut app, &ctx, at);
        clicks += 1;
    }
    let stopped = stopping(&app);
    for job in app.jobs.values() {
        job.stop();
    }
    background::until(&mut app, &ctx, background::idle);
    assert_eq!((going, stopped), (true, true));
    Ok(())
}

// To egui two clicks that are 0.35 seconds apart are no double-click.
#[cfg(unix)]
#[test]
fn a_slow_double_click_on_send_does_not_stop_the_turn_either() -> Result<()> {
    let mut stopped = vec![];
    for wait in [0.29, 0.45] {
        let (_fixture, _dir, mut app, ctx) = background::stand_in()?;
        ctx.enable_accesskit();
        let session = app.desk.session_mut();
        session.order.route = Route::Single(Provider::Claude);
        session.draft.text = "native-stop".into();
        let out = rest(&mut app, &ctx);
        let at = round_button(&out, "Send");
        for (wait, down) in [(0.5, true), (0.06, false), (wait, true), (0.06, false)] {
            let time = ctx.input(|i| i.time) + wait;
            frame(&mut app, &ctx, SIZE, time, vec![primary(at, down)]);
            next(&mut app, &ctx, vec![]);
        }
        stopped.push(app.jobs.get(&0).is_none_or(Job::stopping));
        for job in app.jobs.values() {
            job.stop();
        }
        background::until(&mut app, &ctx, background::idle);
    }
    assert_eq!(stopped, [false, true]);
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_double_click_on_stop_does_not_send_the_draft() -> Result<()> {
    let (_fixture, _dir, mut app, ctx) = background::stand_in()?;
    ctx.enable_accesskit();
    running(&mut app, &ctx, Provider::Claude, vec![], 0);
    app.desk.session_mut().draft.text = "Not yet".into();
    let out = rest(&mut app, &ctx);
    let at = round_button(&out, "Stop ");
    next(&mut app, &ctx, hover(at));
    single(&mut app, &ctx, at);
    assert!(app.jobs[&0].stopping());
    // The turn ends between the two clicks.
    app.jobs.clear();
    next(&mut app, &ctx, vec![]);
    let out = next(&mut app, &ctx, vec![]);
    assert!(round_button(&out, "Send").distance(at) < 2.);
    single(&mut app, &ctx, at);
    assert_eq!(app.desk.session().draft.text, "Not yet");
    assert!(app.jobs.is_empty());
    Ok(())
}

/// Each chat has a button of its own.
#[cfg(unix)]
#[test]
fn send_works_at_once_after_a_chat_whose_turn_runs() -> Result<()> {
    let (_fixture, _dir, mut app, ctx) = background::stand_in()?;
    ctx.enable_accesskit();
    let folders = app.desk.session().folders.clone();
    app.desk.new_session(false);
    app.activate(&ctx, 1);
    let session = app.desk.session_mut();
    (session.folders, session.draft.text) = (folders, "First".into());
    rest(&mut app, &ctx);
    app.activate(&ctx, 0);
    running(&mut app, &ctx, Provider::Claude, vec![], 0);
    rest(&mut app, &ctx);
    app.activate(&ctx, 1);
    let out = next(&mut app, &ctx, vec![]);
    single(&mut app, &ctx, round_button(&out, "Send"));
    // It starts in the next frame, which never comes.
    assert_eq!(app.desk.session().draft.text, "", "{}", app.notice);
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_double_click_sends_one_waiting_prompt() -> Result<()> {
    let (_fixture, _dir, mut app, ctx) = background::stand_in()?;
    let session = app.desk.session_mut();
    session.order.route = Route::Single(Provider::Claude);
    session.paused = true;
    for text in ["First", "Second", "steer-read"] {
        let prompt = Pending::plain(session.order.clone(), text);
        session.queue.push_back(prompt);
    }
    let out = rest(&mut app, &ctx);
    // The last one, for the others come down.
    let at = label_pos(&out, "Send now");
    single(&mut app, &ctx, at);
    // Until the turn can take the next one, for the clock of the window no time at all.
    let end = Instant::now() + Duration::from_secs(60);
    let mut there = false;
    while !there && Instant::now() < end {
        let time = ctx.input(|i| i.time) + 0.0001;
        let out = frame(&mut app, &ctx, SIZE, time, vec![]);
        let ready = app.jobs.get(&0);
        let ready = ready.is_some_and(|job| job.steer_input(app.desk.session(), Some(0)).is_ok());
        there = ready && shows(&out, "Steer") && label_pos(&out, "Steer").distance(at) < 20.;
        thread::sleep(Duration::from_millis(5));
    }
    assert!(there, "the next prompt is not where the first one was");
    single(&mut app, &ctx, at);
    let steers = app.desk.session().steering.is_some();
    let left = app.desk.session().queue.len();
    for job in app.jobs.values() {
        job.stop();
    }
    assert_eq!((steers, left), (false, 2));
    Ok(())
}
