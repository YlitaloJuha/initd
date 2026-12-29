//! Whole windows driven from the keyboard alone.
use super::*;
use egui::Modifiers;

const SIZE: [u32; 2] = [1600, 800];

// The Control key as each system reports it.
fn control() -> Modifiers {
    Modifiers {
        ctrl: true,
        command: !cfg!(target_os = "macos"),
        ..Default::default()
    }
}

// Press a key, let go, and draw the frame after it.
pub(super) fn press(app: &mut App, ctx: &Context, k: Key, mods: Modifiers) -> egui::FullOutput {
    let t = ctx.input(|i| i.time);
    for (n, pressed) in [(1., true), (2., false)] {
        let event = vec![key_with(k, pressed, mods)];
        frame_at_scale(app, ctx, SIZE, t + 0.05 * n, event, 1., mods);
    }
    render(app, ctx, SIZE, t + 0.15)
}

pub(super) fn write(app: &mut App, ctx: &Context, text: &str) -> egui::FullOutput {
    let t = ctx.input(|i| i.time);
    frame(app, ctx, SIZE, t + 0.05, typed(text))
}

// The badges while the shortcut key is down.
fn held(app: &mut App, ctx: &Context) -> egui::FullOutput {
    let t = ctx.input(|i| i.time);
    frame_at_scale(app, ctx, SIZE, t + 0.1, vec![], 1., command());
    frame_at_scale(app, ctx, SIZE, t + 0.2, vec![], 1., command())
}

fn names(app: &App) -> Vec<String> {
    let docs = app.explorer[&app.desk.active].docs.iter();
    docs.map(|d| file_name(&d.path)).collect()
}

// Three sessions with a file each in the first two, and a draft in the first.
fn window() -> Result<(tempfile::TempDir, App, Context)> {
    let (dir, mut app, ctx) = app()?;
    let root = model::normalise(dir.path())?;
    for name in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(root.join(name), "old")?;
    }
    for i in 0..3 {
        if i > 0 {
            app.desk.new_session(false);
        }
        app.desk.session_mut().folders = vec![root.clone()];
        app.activate(&ctx, i);
    }
    for (i, name) in [(1, "c.txt"), (0, "a.txt"), (0, "b.txt")] {
        app.activate(&ctx, i);
        app.open_file(&ctx, root.join(name));
        wait_while(&mut app, &ctx, |app| !names(app).iter().any(|n| n == name));
    }
    settled(&mut app, &ctx, SIZE, 0.);
    write(&mut app, &ctx, "two words");
    Ok((dir, app, ctx))
}

#[test]
fn control_tab_goes_round_the_sessions_and_leaves_focus_alone() -> Result<()> {
    let (_dir, mut app, ctx) = window()?;
    let back = control() | Modifiers::SHIFT;
    for (mods, session) in [(control(), 1), (control(), 2), (control(), 0), (back, 2)] {
        press(&mut app, &ctx, Key::Tab, mods);
        assert_eq!(app.desk.active, session);
    }
    // The message box is ready, not whatever a Tab would have reached.
    write(&mut app, &ctx, "third");
    assert_eq!(app.desk.sessions[2].draft.text, "third");
    // A held key is one step.
    for t in 1..5 {
        let event = vec![key_with(Key::Tab, t < 4, control())];
        let now = 9. + 0.05 * f64::from(t);
        frame_at_scale(&mut app, &ctx, SIZE, now, event, 1., control());
    }
    assert_eq!(app.desk.active, 0);
    press(&mut app, &ctx, Key::Tab, back);
    // Neither the tabs nor the focus move behind a dialog, or in it.
    press(&mut app, &ctx, Key::K, command());
    press(&mut app, &ctx, Key::Tab, control());
    label_pos(&write(&mut app, &ctx, "rel"), "rel");
    assert_eq!(app.desk.active, 2);
    press(&mut app, &ctx, Key::Escape, Modifiers::NONE);
    // With one tab there is nowhere to go, and the message box keeps the focus.
    label_pos(&held(&mut app, &ctx), hints::NEXT_TAB);
    for _ in 0..2 {
        app.close_tab(&ctx, app.desk.open_tabs[0]);
    }
    assert!(!shows(&held(&mut app, &ctx), hints::NEXT_TAB));
    press(&mut app, &ctx, Key::Tab, control());
    write(&mut app, &ctx, " tab");
    assert_eq!(app.desk.sessions[2].draft.text, "third tab");
    Ok(())
}

pub(super) fn close_with(
    app: &mut App,
    ctx: &Context,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let mut input = egui::RawInput {
        time: Some(ctx.input(|i| i.time) + 0.1),
        events,
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .events
        .push(egui::ViewportEvent::Close);
    eframe::App::raw_input_hook(app, ctx, &mut input);
    ctx.run(input, |ctx| app.render(ctx))
}

#[test]
fn closing_the_window_includes_the_last_input_in_the_saved_draft() -> Result<()> {
    for closing in [false, true] {
        let (dir, mut app, ctx) = app()?;
        let info = &mut app.setup.info[Provider::Claude as usize];
        info.exe = dir.path().join("unused");
        info.signed_in = true;
        let session = app.desk.session_mut();
        session.folders = vec![dir.path().to_owned()];
        session.order.route = Route::Single(Provider::Claude);
        settled(&mut app, &ctx, SIZE, 0.);
        press(&mut app, &ctx, Key::L, command());
        write(&mut app, &ctx, "earlier");
        assert!(app.save_now());
        let profile = app.store.dir.clone();
        let before = std::fs::read(profile.join("sessions.json"))?;
        app.save_at = Some(Instant::now());
        let events = vec![
            egui::Event::Paste(" and later".into()),
            key_with(Key::Enter, true, Modifiers::CTRL),
        ];
        if !closing {
            let t = ctx.input(|i| i.time);
            frame(&mut app, &ctx, SIZE, t + 0.1, events);
            assert_eq!(app.desk.session().queue[0].draft.text, "earlier and later");
            continue;
        }
        let out = close_with(&mut app, &ctx, events);
        assert!(
            !out.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&egui::ViewportCommand::CancelClose)
        );
        assert!(app.ready_to_close);
        drop(app);
        assert_eq!(
            std::fs::read(profile.join("sessions.previous.json"))?,
            before
        );
        let (_store, desk) = Store::open(profile)?;
        assert_eq!(desk.session().draft.text, "earlier and later");
        assert!(desk.session().queue.is_empty() && desk.session().history.is_empty());
    }
    Ok(())
}

#[test]
fn closing_the_window_in_the_same_frame_as_an_edit_leaves_it_for_review() -> Result<()> {
    let (dir, mut app, ctx) = super::find::opened(&[("a.txt", "old")])?;
    press(&mut app, &ctx, Key::F, command());
    press(&mut app, &ctx, Key::Escape, Modifiers::NONE);
    let out = close_with(&mut app, &ctx, typed("new "));
    assert_eq!(app.explorer[&0].docs[0].text(), "new old");
    assert!(
        out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::CancelClose)
    );
    assert!(!app.ready_to_close && app.dialog == Dialog::Closing);
    assert_eq!(std::fs::read_to_string(dir.path().join("a.txt"))?, "old");
    Ok(())
}

#[test]
fn closing_in_the_same_frame_as_the_first_edit_keeps_that_edit() -> Result<()> {
    let (dir, mut app, ctx) = super::find::opened(&[("a.txt", "old")])?;
    // Closing Find puts the caret at the start of the document.
    press(&mut app, &ctx, Key::F, command());
    press(&mut app, &ctx, Key::Escape, Modifiers::NONE);
    let t = ctx.input(|i| i.time);
    let mut events = typed("new ");
    events.push(key_with(Key::W, true, command()));
    frame_at_scale(&mut app, &ctx, SIZE, t + 0.1, events, 1., command());
    let out = render(&mut app, &ctx, SIZE, t + 0.2);
    assert_eq!(names(&app), ["a.txt"]);
    assert_eq!(app.explorer[&0].docs[0].text(), "new old");
    assert_eq!(std::fs::read_to_string(dir.path().join("a.txt"))?, "old");
    click(&mut app, &ctx, SIZE, label_pos(&out, "Keep editing"));
    assert!(app.explorer[&0].docs[0].dirty());
    assert_eq!(app.explorer[&0].close_dirty, None);
    Ok(())
}

#[test]
fn an_undone_edit_leaves_nothing_to_ask_about_before_closing() -> Result<()> {
    let (_dir, mut app, ctx) = super::find::opened(&[("a.txt", "old")])?;
    let edit = |app: &mut App, to: &str| {
        let to = to.to_owned();
        app.explorer.get_mut(&0).unwrap().docs[0].edit(|s| *s = to);
    };
    edit(&mut app, "new");
    press(&mut app, &ctx, Key::W, command());
    let t = ctx.input(|i| i.time);
    assert!(shows(
        &render(&mut app, &ctx, SIZE, t + 0.1),
        "Unsaved changes"
    ));
    edit(&mut app, "old");
    assert!(!app.explorer[&0].docs[0].dirty());
    let out = render(&mut app, &ctx, SIZE, t + 0.2);
    assert!(!shows(&out, "Unsaved changes") && names(&app) == ["a.txt"]);
    // The same goes for the frame in which the file is closed again.
    app.explorer.get_mut(&0).unwrap().close_dirty = Some(0);
    press(&mut app, &ctx, Key::W, command());
    assert!(names(&app).is_empty());
    Ok(())
}

#[test]
fn closed_files_and_tabs_come_back_and_unsaved_edits_are_asked_about() -> Result<()> {
    let (dir, mut app, ctx) = window()?;
    let reopen = command() | Modifiers::SHIFT;
    let draft = |app: &App| app.desk.sessions[0].draft.text.clone();
    press(&mut app, &ctx, Key::K, command());
    press(&mut app, &ctx, Key::W, command());
    press(&mut app, &ctx, Key::Escape, Modifiers::NONE);
    assert_eq!(names(&app), ["a.txt", "b.txt"]);
    app.explorer.get_mut(&0).unwrap().docs[1].edit(|s| s.push_str(" new"));
    for _ in 0..2 {
        let out = press(&mut app, &ctx, Key::W, command());
        label_pos(&out, "Discard");
        assert_eq!(names(&app), ["a.txt", "b.txt"]);
    }
    let out = press(&mut app, &ctx, Key::W, command());
    click(&mut app, &ctx, SIZE, label_pos(&out, "Discard"));
    app.open_file(&ctx, model::normalise(dir.path())?.join("b.txt"));
    wait_while(&mut app, &ctx, |app| names(app).len() < 2);
    // Held down, it closes one file.
    let t = ctx.input(|i| i.time);
    for n in 1..5 {
        let event = vec![key_with(Key::W, n < 4, command())];
        let now = t + 0.05 * f64::from(n);
        frame_at_scale(&mut app, &ctx, SIZE, now, event, 1., command());
    }
    assert_eq!(names(&app), ["a.txt"]);
    press(&mut app, &ctx, Key::W, command());
    assert!(names(&app).is_empty());
    // With no file left it closes nothing else, and the draft lost no word.
    let tabs = app.desk.open_tabs.clone();
    press(&mut app, &ctx, Key::L, command());
    if cfg!(target_os = "macos") {
        press(&mut app, &ctx, Key::W, command());
    }
    assert_eq!(
        (app.desk.open_tabs.clone(), draft(&app)),
        (tabs, "two words".into())
    );

    // Newest first. The second tab closed is open again, so the first comes back.
    app.close_tab(&ctx, 1);
    app.close_tab(&ctx, 2);
    app.activate(&ctx, 2);
    press(&mut app, &ctx, Key::T, reopen);
    assert_eq!(app.desk.active, 1);
    // The same for c.txt, then a.txt in its own session. b.txt is gone.
    std::fs::remove_file(dir.path().join("b.txt"))?;
    press(&mut app, &ctx, Key::W, command());
    app.open_file(&ctx, model::normalise(dir.path())?.join("c.txt"));
    wait_while(&mut app, &ctx, |app| names(app).is_empty());
    press(&mut app, &ctx, Key::T, reopen);
    wait_while(&mut app, &ctx, |app| names(app).is_empty());
    assert_eq!(app.desk.active, 0);
    assert_eq!(names(&app), ["a.txt"]);
    // Nothing is left to reopen. The side panel does not mistake it for a new tab.
    app.activate(&ctx, 2);
    press(&mut app, &ctx, Key::T, reopen);
    assert_eq!(app.desk.active, 2);
    #[cfg(any(windows, target_os = "macos"))]
    assert!(!app.dock.open);
    Ok(())
}

#[test]
fn the_last_twenty_closed_tabs_reopen_newest_first() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    for _ in 0..22 {
        app.new_chat(&ctx, false);
    }
    for i in 1..=22 {
        app.close_tab(&ctx, i);
    }
    for i in (3..=22).rev().chain([3]) {
        press(&mut app, &ctx, Key::T, command() | Modifiers::SHIFT);
        assert_eq!(app.desk.active, i);
    }
    assert_eq!(app.desk.open_tabs.len(), 21);
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn a_terminal_and_the_side_panel_keep_their_own_keys() -> Result<()> {
    let (_dir, mut app, ctx) = window()?;
    let sent = app.dock.failed_terminal();
    let out = settled(&mut app, &ctx, SIZE, 5.);
    let screen = label_pos(&out, "Exit 101") + egui::vec2(0., 200.);
    click(&mut app, &ctx, SIZE, screen);
    press(&mut app, &ctx, Key::Tab, control());
    assert_eq!(sent.try_recv()?, b"\t");
    assert_eq!(app.desk.active, 0);
    press(&mut app, &ctx, Key::W, command());
    // On Windows this is the shell's key.
    assert_eq!(app.dock.open, cfg!(windows));
    assert_eq!(sent.try_recv().is_ok(), cfg!(windows));

    // An open side panel closes its own tab first, as its badge says.
    drop(app.dock.failed_terminal());
    app.focus_prompt = true;
    let out = held(&mut app, &ctx);
    assert_eq!(count(&out, "W"), 1);
    let panel = label_pos(&out, "W");
    while app.dock.open {
        press(&mut app, &ctx, Key::W, command());
        assert_eq!(names(&app).len(), 2);
    }
    assert!(label_pos(&held(&mut app, &ctx), "W").x < panel.x);
    press(&mut app, &ctx, Key::W, command());
    assert_eq!(names(&app), ["a.txt"]);
    Ok(())
}

// Press a key and read which control has the focus after it.
pub(super) fn focus(app: &mut App, ctx: &Context, k: Key, mods: Modifiers) -> String {
    let out = press(app, ctx, k, mods);
    let tree = out.platform_output.accesskit_update.unwrap();
    let node = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
    node.and_then(|(_, n)| n.label())
        .unwrap_or_default()
        .to_owned()
}

pub(super) fn approval(id: u64) -> Signal {
    let mut ask = provider::interaction::Request::questionnaire(vec![]);
    ask.id = id;
    ask.detail = format!("Command {id}");
    ask.action = "Allow once";
    ask.covers = Some("Bash(cargo test:*)".into());
    Signal::Ask(ask)
}

fn requests(app: &mut App) -> &mut std::collections::VecDeque<provider::interaction::Request> {
    &mut app.jobs.get_mut(&0).unwrap().sides[0].requests
}

#[cfg(unix)]
#[test]
fn questions_and_approvals_are_answered_without_the_mouse() -> Result<()> {
    use background::until;
    let f = crate::engine::tests::Fixture::new()?;
    let none = Modifiers::NONE;
    for p in BOTH {
        let (_dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        let s = app.desk.session_mut();
        s.folders = vec![f.root.clone()];
        s.order.route = Route::Single(p);
        s.draft.text = "Later".into();
        // The stand-in checks what each answer sends.
        for (prompt, answers) in [
            ("question", &["Send answers"][..]),
            (
                "run-grant",
                &["Allow once", "Allow for this run", "Allow once"][..],
            ),
        ] {
            let s = app.desk.session_mut();
            let job = f.launch(s, Route::Single(p), prompt, &ctx)?;
            app.jobs.insert(0, job);
            for (n, button) in answers.iter().enumerate() {
                let asked = |app: &App| app.jobs.get(&0).is_some_and(Job::waiting_on_user);
                until(&mut app, &ctx, asked);
                // Read before it is allowed.
                let t = ctx.input(|i| i.time);
                settled(&mut app, &ctx, SIZE, t + 0.4);
                let first = focus(&mut app, &ctx, Key::J, command());
                if prompt == "question" {
                    // Claude lets you choose several.
                    assert_eq!(first, "Src Only the source folder");
                    if p == Provider::Claude {
                        press(&mut app, &ctx, Key::Num1, none);
                    }
                    assert_ne!(focus(&mut app, &ctx, Key::Num2, none), first);
                } else {
                    assert_eq!(first, "Deny");
                }
                // Claude names the button of its plan.
                let button = match (p, prompt, n) {
                    (Provider::Claude, "run-grant", 2) => "Approve plan and exit plan mode",
                    _ => button,
                };
                for _ in 0..4 {
                    if focus(&mut app, &ctx, Key::Tab, none) == button {
                        break;
                    }
                }
                let key = [Key::Enter, Key::Space][n % 2];
                assert_eq!(focus(&mut app, &ctx, key, none), "Message");
            }
            until(&mut app, &ctx, |app| app.jobs.is_empty());
            let s = app.desk.session();
            assert!(s.history.last().unwrap().body.ends_with(prompt));
            assert_eq!(s.draft.text, "Later");
            assert!(s.queue.is_empty());
        }
    }
    Ok(())
}

#[test]
fn digits_choose_options_and_still_type_in_the_answer_field() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let none = Modifiers::NONE;
    app.focus_prompt = true;
    settled(&mut app, &ctx, SIZE, 0.);
    write(&mut app, &ctx, "Later");
    // Asked for too early, nothing happens and nothing is kept for later.
    app.hide_chat = true;
    press(&mut app, &ctx, Key::J, command());
    assert!(app.hide_chat);
    app.focus_prompt = true;
    questionnaire(&mut app, &ctx, Provider::Claude);
    settled(&mut app, &ctx, SIZE, 1.);
    requests(&mut app)[0].questions[0].multiple = true;
    assert_eq!(focus(&mut app, &ctx, Key::Num1, none), "Message");

    app.hide_chat = true;
    assert!(focus(&mut app, &ctx, Key::J, command()).starts_with("Zone 1"));
    // Held down, it is still one press.
    for t in 1..5 {
        let event = vec![key_with(Key::Num3, true, none)];
        frame(&mut app, &ctx, SIZE, 2. + 0.05 * f64::from(t), event);
    }
    let chosen = |app: &mut App| {
        let options = requests(app)[0].questions[0].options.iter();
        options.map(|o| o.selected).collect::<Vec<_>>()
    };
    let third: Vec<_> = (1..=12).map(|n| n == 3).collect();
    assert_eq!(chosen(&mut app), third);
    // From the third option to the field after the twelfth.
    for _ in 0..10 {
        press(&mut app, &ctx, Key::Tab, none);
    }
    let t = ctx.input(|i| i.time) + 0.05;
    let two = [vec![key(Key::Num2)], typed("2 days")].concat();
    frame(&mut app, &ctx, SIZE, t, two);
    press(&mut app, &ctx, Key::Enter, none);
    write(&mut app, &ctx, "!");
    assert_eq!(requests(&mut app)[0].questions[0].other, "2 days!");
    assert_eq!(chosen(&mut app), third);
    // The focused control is in view.
    for (key, mods, zone) in [
        (Key::Tab, Modifiers::SHIFT, "Zone 12"),
        (Key::Num1, none, "Zone 1"),
    ] {
        press(&mut app, &ctx, key, mods);
        let t = ctx.input(|i| i.time);
        label_pos(&settled(&mut app, &ctx, SIZE, t + 0.5), zone);
    }
    assert_eq!(focus(&mut app, &ctx, Key::Escape, none), "Message");
    write(&mut app, &ctx, "!");
    assert_eq!(app.desk.session().draft.text, "Later!");
    assert_eq!(requests(&mut app)[0].questions[0].other, "2 days!");
    // With the chat hidden, Escape does not bring it back.
    press(&mut app, &ctx, Key::J, command());
    app.hide_chat = true;
    press(&mut app, &ctx, Key::Escape, none);
    assert!(app.hide_chat);
    Ok(())
}

#[test]
fn no_key_answers_a_request_by_accident() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let none = Modifiers::NONE;
    let asked = (1..=6).map(approval).collect();
    running(&mut app, &ctx, Provider::Claude, asked, 0);
    app.focus_prompt = true;
    settled(&mut app, &ctx, SIZE, 0.);
    let ids = |app: &mut App| requests(app).iter().map(|r| r.id).collect::<Vec<_>>();
    // The message box keeps what is typed in it.
    for key in [Key::Num1, Key::Space, Key::Enter] {
        assert_eq!(focus(&mut app, &ctx, key, none), "Message");
    }
    write(&mut app, &ctx, "1 y");
    assert_eq!(app.desk.session().draft.text, "1 y");
    assert_eq!(ids(&mut app).len(), 6);
    // Going back from it does not arrive on a button that allows.
    let mut back = (0..9).map(|_| focus(&mut app, &ctx, Key::Tab, Modifiers::SHIFT));
    let reached = back.find(|name| name == "Deny" || name.starts_with("Allow"));
    assert_eq!(reached.as_deref(), Some("Deny"));
    assert_eq!(focus(&mut app, &ctx, Key::Escape, none), "Message");

    // A key held down since before counts for nothing.
    let hold = |app: &mut App, key, pressed| {
        let mut events = vec![key_with(key, pressed, none)];
        if key == Key::Space && pressed {
            events.extend(typed(" "));
        }
        let t = ctx.input(|i| i.time) + 0.05;
        frame(app, &ctx, SIZE, t, events);
    };
    app.desk.session_mut().draft.text.clear();
    hold(&mut app, Key::Enter, true);
    press(&mut app, &ctx, Key::J, command());
    for _ in 0..3 {
        hold(&mut app, Key::Enter, true);
    }
    hold(&mut app, Key::Enter, false);
    // Nor does the key that queues a prompt.
    press(&mut app, &ctx, Key::Enter, command());
    assert_eq!(ids(&mut app).len(), 6);
    // Held on, it answers one request and does not reach the message box either.
    app.desk.session_mut().draft.text = "Later".into();
    for _ in 0..5 {
        hold(&mut app, Key::Space, true);
    }
    assert_eq!(ids(&mut app), [2, 3, 4, 5, 6]);
    hold(&mut app, Key::Space, false);
    write(&mut app, &ctx, "!");
    assert!(["!Later", "Later!"].contains(&app.desk.session().draft.text.as_str()));
    assert!(app.desk.session().queue.is_empty());

    // A dialog over the request keeps its own keys.
    for profile in &mut app.desk.session_mut().order.profiles {
        profile.model = "chosen".into();
    }
    press(&mut app, &ctx, Key::J, command());
    app.open_macro(Provider::Claude);
    let t = ctx.input(|i| i.time);
    let field = label_pos(
        &settled(&mut app, &ctx, SIZE, t + 0.1),
        "Write your own guidance for this model…",
    );
    click(&mut app, &ctx, SIZE, field);
    for _ in 0..3 {
        hold(&mut app, Key::Enter, true);
    }
    hold(&mut app, Key::Enter, false);
    assert_eq!(app.macro_form.text, "\n\n\n");
    press(&mut app, &ctx, Key::Escape, none);

    // The provider takes back what the keyboard was in, also behind a dialog.
    for (dialog, left) in [(false, 5), (true, 4)] {
        press(&mut app, &ctx, Key::J, command());
        assert_eq!(focus(&mut app, &ctx, Key::Tab, none), "Allow once");
        if dialog {
            press(&mut app, &ctx, Key::K, command());
        }
        requests(&mut app).pop_front();
        if dialog {
            press(&mut app, &ctx, Key::Escape, none);
        }
        render(&mut app, &ctx, SIZE, ctx.input(|i| i.time) + 0.05);
        assert_eq!(focus(&mut app, &ctx, Key::Space, none), "Message");
        assert_eq!(ids(&mut app).len(), left - 1);
    }
    Ok(())
}

#[test]
fn enter_for_a_request_that_just_went_away_does_not_send_the_draft() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    running(&mut app, &ctx, Provider::Claude, vec![approval(1)], 0);
    app.desk.session_mut().draft.text = "Half a thought".into();
    settled(&mut app, &ctx, SIZE, 0.);
    press(&mut app, &ctx, Key::J, command());
    app.jobs.clear();
    render(&mut app, &ctx, SIZE, ctx.input(|i| i.time) + 0.05);
    press(&mut app, &ctx, Key::Enter, Modifiers::NONE);
    assert_eq!(app.notice, "");
    app.returned = app
        .returned
        .and_then(|t| t.checked_sub(Duration::from_secs(1)));
    press(&mut app, &ctx, Key::Enter, Modifiers::NONE);
    assert_ne!(app.notice, "", "sending needs a provider that is set up");
    Ok(())
}

#[test]
fn tab_has_no_hidden_stop_in_a_long_question() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let none = Modifiers::NONE;
    questionnaire(&mut app, &ctx, Provider::Claude);
    settled(&mut app, &ctx, SIZE, 0.);
    press(&mut app, &ctx, Key::J, command());
    // Past twelve options, too many to fit, to the field below them.
    for _ in 0..12 {
        press(&mut app, &ctx, Key::Tab, none);
    }
    write(&mut app, &ctx, "Zone");
    assert_eq!(focus(&mut app, &ctx, Key::Tab, none), "Skip");
    press(&mut app, &ctx, Key::Tab, Modifiers::SHIFT);
    write(&mut app, &ctx, " 13");
    assert_eq!(requests(&mut app)[0].questions[0].other, "Zone 13");
    assert_eq!(focus(&mut app, &ctx, Key::Escape, none), "Message");
    Ok(())
}

#[test]
fn leaving_the_window_does_not_leave_the_keyboard_in_a_request() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let none = Modifiers::NONE;
    let asked = (1..=2).map(approval).collect();
    running(&mut app, &ctx, Provider::Claude, asked, 0);
    settled(&mut app, &ctx, SIZE, 0.);
    let other_window = |app: &mut App| {
        let input = egui::RawInput {
            screen_rect: Some(ctx.content_rect()),
            time: Some(ctx.input(|i| i.time) + 0.05),
            events: vec![egui::Event::WindowFocused(false)],
            focused: false,
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.render(ctx));
    };
    // Back from another window, a key held there must not allow anything.
    press(&mut app, &ctx, Key::J, command());
    assert_eq!(focus(&mut app, &ctx, Key::Tab, none), "Allow once");
    other_window(&mut app);
    assert_eq!(focus(&mut app, &ctx, Key::F20, none), "Deny");
    // A sentence that was being typed goes on.
    requests(&mut app)[0].reason = Some(String::new());
    for _ in 0..3 {
        press(&mut app, &ctx, Key::Tab, none);
    }
    write(&mut app, &ctx, "Not ");
    other_window(&mut app);
    write(&mut app, &ctx, "yet");
    assert_eq!(requests(&mut app)[0].reason.as_deref(), Some("Not yet"));
    // Withdrawn while the user was there.
    other_window(&mut app);
    requests(&mut app).pop_front();
    other_window(&mut app);
    write(&mut app, &ctx, "Later");
    assert_eq!(app.desk.session().draft.text, "Later");
    assert_eq!(requests(&mut app).len(), 1);
    Ok(())
}

#[test]
fn digits_choose_only_where_they_are_offered() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let question = |text: &str, labels: &[&str]| {
        let options: Vec<_> = labels
            .iter()
            .map(|l| serde_json::json!({"label": l}))
            .collect();
        serde_json::json!({"question": text, "options": options})
    };
    let questions = serde_json::json!([
        question("Which size?", &["Small", "Medium", "Large"]),
        question("Which color?", &["Red", "Blue"]),
    ]);
    let questions = provider::interaction::Question::parse(Provider::Claude, &questions).unwrap();
    let ask = Signal::Ask(provider::interaction::Request::questionnaire(questions));
    running(&mut app, &ctx, Provider::Claude, vec![ask], 0);
    app.focus_prompt = true;
    settled(&mut app, &ctx, SIZE, 0.);
    // A digit for the message box, drawn together with the shortcut.
    let t = ctx.input(|i| i.time);
    let events = [
        vec![key(Key::Num2)],
        typed("2"),
        vec![key_with(Key::J, true, command())],
    ]
    .concat();
    frame(&mut app, &ctx, SIZE, t + 0.1, events);
    assert!(requests(&mut app)[0].questions[0].answers().is_none());
    for hint in ["1–3", "1–3", "1–3", "", "1–2", "1–2", "", ""] {
        let t = ctx.input(|i| i.time);
        let out = settled(&mut app, &ctx, SIZE, t + 0.05);
        let shown = texts(&out).find_map(|t| t.galley.text().strip_suffix(" to choose"));
        assert_eq!(shown.unwrap_or_default(), hint);
        press(&mut app, &ctx, Key::Tab, Modifiers::NONE);
    }
    Ok(())
}

#[test]
fn requests_from_both_providers_are_told_apart() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let none = Modifiers::NONE;
    let codex = (0, Provider::Codex);
    running(&mut app, &ctx, Provider::Codex, vec![approval(1)], 0);
    settled(&mut app, &ctx, SIZE, 0.);
    let job = app.jobs.remove(&0).unwrap();
    app.background_jobs.insert(codex, job);
    running(&mut app, &ctx, Provider::Claude, vec![approval(1)], 0);
    settled(&mut app, &ctx, SIZE, 1.);
    // The first request, then on to the other, which starts on Deny both ways.
    let back = Modifiers::SHIFT;
    for (key, mods, button) in [
        (Key::J, command(), "Deny"),
        (Key::Tab, none, "Allow once"),
        (Key::Tab, none, "Allow for this run"),
        (Key::Tab, none, "Deny"),
        (Key::Tab, back, "Deny"),
        (Key::Tab, none, "Allow once"),
        (Key::Enter, none, "Message"),
    ] {
        assert_eq!(focus(&mut app, &ctx, key, mods), button);
    }
    assert!(requests(&mut app).is_empty());
    assert_eq!(app.background_jobs[&codex].sides[1].requests.len(), 1);
    Ok(())
}
