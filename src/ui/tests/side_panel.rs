use super::*;

#[test]
fn shortcut_badges_launch_the_tools_they_label() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let press = |app: &mut App, time: f64, key: Key| {
        let event = key_with(key, true, command());
        frame_at_scale(app, &ctx, size, time, vec![event], 1., command())
    };
    press(&mut app, 0., Key::T);
    let held = frame_at_scale(&mut app, &ctx, size, 0.1, vec![], 1., command());
    for (number, name) in [("5", "Terminal"), ("6", "Browser"), ("7", "Notes")] {
        let pos = label_pos(&held, number);
        let title = label_pos(&held, name);
        assert!((pos.x - title.x).abs() < 15. && (26.0..36.0).contains(&(pos.y - title.y)));
    }
    for key in ["W", "T", "Shift+B"] {
        label_pos(&held, key);
    }
    let browser = press(&mut app, 0.2, Key::Num6);
    assert!(app.dock.browser_selected());
    label_pos(&browser, "Starting browser…");
    let address = frame_at_scale(&mut app, &ctx, size, 0.3, vec![], 1., command());
    assert!(label_pos(&address, "L").x > 380.);
    press(&mut app, 0.4, Key::W);
    assert!(!app.dock.open);
    let notes = press(&mut app, 0.5, Key::Num7);
    label_pos(&notes, "Temporary note");
    Ok(())
}

#[test]
fn launcher_and_split_work_at_minimum_width() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    app.dock.launch(dock::Launch::New);
    let out = settled(&mut app, &ctx, size, 0.);
    for name in ["Terminal", "Notes", "Browser"] {
        label_pos(&out, name);
    }
    let out = click(&mut app, &ctx, size, label_pos(&out, "Browser"));
    label_pos(&out, "Starting browser…");
    let tabs = label_pos(&out, "Browser");
    let out = click(
        &mut app,
        &ctx,
        size,
        egui::pos2(size[0] as f32 - 40. - 37., tabs.y),
    );
    let note = label_below(&out, "Notes", tabs.y + 100.);
    let out = click(&mut app, &ctx, size, note);
    label_pos(&out, "Starting browser…");
    label_pos(&out, "Temporary note");
    app.dock.launch(dock::Launch::Notes);
    let out = settled(&mut app, &ctx, size, 1.2);
    click(&mut app, &ctx, size, label_pos(&out, "Write a note…"));
    let out = frame(&mut app, &ctx, size, 1.8, typed("Keep this note"));
    // Merge from the lower pane. The tab in use there stays in use.
    let lower = label_below(&out, "Notes", tabs.y + 100.).y;
    let hide = format!("Hide side panel · {}", theme::shortcut("Shift+B"));
    let at = egui::pos2(button_pos(&out, &hide).x, lower);
    let out = click(&mut app, &ctx, size, at);
    label_pos(&out, "Keep this note");
    assert!(!shows(&out, "Starting browser…"));
    assert_eq!(label_pos(&out, "Notes").y, tabs.y);
    // So does the tab in use when one to its left closes.
    let empty = texts(&out)
        .find(|t| t.galley.text() == "Notes" && t.pos.y < 100.)
        .map(|t| t.pos + t.galley.size() * 0.5)
        .expect("the empty note's tab");
    let out = click(&mut app, &ctx, size, empty);
    let browser = label_pos(&out, "Browser");
    let out = click_with(&mut app, &ctx, size, browser, egui::PointerButton::Middle);
    label_pos(&out, "Write a note…");
    assert!(!shows(&out, "Browser"));
    app.show_tab(&ctx, Tab::Files);
    assert!(!app.dock.open);
    assert!(app.sidebar);
    let out = render(&mut app, &ctx, size, 4.);
    label_pos(&out, "Files");
    Ok(())
}

#[test]
fn launcher_clears_search_and_opens_all_actions() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    app.dock.launch(dock::Launch::New);
    settled(&mut app, &ctx, size, 0.);
    let out = frame(&mut app, &ctx, size, 0.2, typed("localhost:8100"));
    label_pos(&out, "http://localhost:8100/");
    let out = click(&mut app, &ctx, size, button_pos(&out, "Clear search"));
    label_pos(&out, "Terminal");
    frame(&mut app, &ctx, size, 0.6, typed("some text"));
    let out = frame(&mut app, &ctx, size, 0.7, vec![key(Key::Escape)]);
    label_pos(&out, "Browser");
    click(
        &mut app,
        &ctx,
        size,
        button_pos(&out, "Search all files and actions"),
    );
    assert!(app.dialog == Dialog::Palette);
    Ok(())
}

#[test]
fn launcher_opens_the_keyboard_selection_instead_of_the_first_match() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let root = model::normalise(dir.path())?;
    let second = root.join("tests/cart.rs");
    std::fs::create_dir(root.join("tests"))?;
    std::fs::write(root.join("cart.rs"), "first")?;
    std::fs::write(&second, "second")?;
    app.desk.session_mut().folders = vec![root.clone()];
    let ws = &mut app.explorer.get_mut(&0).unwrap().workspace;
    ws.roots = vec![root.clone()];
    ws.files = vec![root.join("cart.rs"), second.clone()];
    app.dock.launch(dock::Launch::New);
    settled(&mut app, &ctx, size, 0.);
    let out = frame(&mut app, &ctx, size, 0.2, typed("cart"));
    label_pos(&out, "tests");
    frame(&mut app, &ctx, size, 0.3, vec![key(Key::ArrowDown)]);
    frame(&mut app, &ctx, size, 0.4, vec![key(Key::Enter)]);
    assert!(!app.dock.open);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].docs.is_empty());
    assert_eq!(app.explorer[&0].docs[0].path, second);
    assert_eq!(app.explorer[&0].recent_files, [second]);
    app.dock.launch(dock::Launch::New);
    let out = settled(&mut app, &ctx, size, 1.);
    assert!(label_pos(&out, "Recent files").y < label_pos(&out, "cart.rs").y);
    Ok(())
}

#[test]
fn closing_a_note_keeps_the_first_edit_from_the_same_frame() -> Result<()> {
    for by_click in [false, true] {
        let (_dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        let size = [990, 650];
        app.dock.launch(dock::Launch::Notes);
        let out = settled(&mut app, &ctx, size, 0.);
        let out = click(&mut app, &ctx, size, label_pos(&out, "Write a note…"));
        let mut events = typed("first words");
        if by_click {
            let x = button_pos(&out, &format!("Close tab · {}", theme::shortcut("W")));
            events.extend([primary(x, true), primary(x, false)]);
            events.insert(0, egui::Event::PointerMoved(x));
            frame(&mut app, &ctx, size, 0.6, events);
        } else {
            events.push(key_with(Key::W, true, command()));
            frame_at_scale(&mut app, &ctx, size, 0.6, events, 1., command());
        }
        let out = settled(&mut app, &ctx, size, 1.);
        let Dialog::DiscardNote(id) = app.dialog else {
            panic!("The new note must wait for an explicit discard");
        };
        assert_eq!(app.dock.note(id), Some("first words"));
        click(&mut app, &ctx, size, label_pos(&out, "Keep editing"));
        assert_eq!(app.dock.note(id), Some("first words"));
    }
    Ok(())
}

#[test]
fn quitting_checks_temporary_notes_even_in_another_session() -> Result<()> {
    for parked in [false, true] {
        let (_dir, mut app, ctx) = app()?;
        let size = [990, 650];
        app.dock.launch(dock::Launch::Notes);
        let out = settled(&mut app, &ctx, size, 0.);
        click(&mut app, &ctx, size, label_pos(&out, "Write a note…"));
        let text = "A thought to review";
        frame(&mut app, &ctx, size, 0.6, typed(text));
        if parked {
            app.dock.launch(dock::Launch::New);
            settled(&mut app, &ctx, size, 1.);
            app.new_chat(&ctx, false);
            app.close_tab(&ctx, 0);
            settled(&mut app, &ctx, size, 1.5);
            assert_eq!(app.desk.active, 1);
        }
        let out = keys::close_with(&mut app, &ctx, vec![]);
        assert!(
            out.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&egui::ViewportCommand::CancelClose)
        );
        assert!(!app.ready_to_close && app.dialog == Dialog::Closing);
        let out = settled(&mut app, &ctx, size, 2.);
        label_pos(&out, "Discard unsaved edits and close");
        click(&mut app, &ctx, size, label_pos(&out, "Review note"));
        let out = settled(&mut app, &ctx, size, 3.);
        assert!(app.dialog == Dialog::None && app.desk.active == 0);
        label_pos(&out, text);
        frame(&mut app, &ctx, size, 3.6, typed("!"));
        assert!(app.dock.notes().any(|(_, words)| words.contains('!')));
        assert!(app.desk.session().draft.text.is_empty());
        keys::close_with(&mut app, &ctx, vec![]);
        let out = settled(&mut app, &ctx, size, 4.);
        click(
            &mut app,
            &ctx,
            size,
            label_pos(&out, "Discard unsaved edits and close"),
        );
        assert!(app.ready_to_close);
        assert!(!std::fs::read_to_string(app.store.dir.join("sessions.json"))?.contains(text));
    }
    let (_dir, mut app, ctx) = app()?;
    app.dock.launch(dock::Launch::Notes);
    settled(&mut app, &ctx, [990, 650], 0.);
    keys::close_with(&mut app, &ctx, vec![]);
    assert!(app.ready_to_close, "An empty note needs no confirmation");
    Ok(())
}

#[test]
fn closing_notes_requires_explicit_discard_only_for_nonempty_tabs() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    let close = |app: &mut App| {
        let t = ctx.input(|i| i.time);
        frame_at_scale(
            app,
            &ctx,
            size,
            t + 0.1,
            vec![key_with(Key::W, true, command())],
            1.,
            command(),
        );
        render(app, &ctx, size, t + 0.3)
    };
    app.dock.launch(dock::Launch::Notes);
    let out = settled(&mut app, &ctx, size, 0.);
    click(&mut app, &ctx, size, label_pos(&out, "Write a note…"));
    let out = frame(&mut app, &ctx, size, 0.6, typed("Keep this note"));
    let x = button_pos(&out, &format!("Close tab · {}", theme::shortcut("W")));
    let out = click(&mut app, &ctx, size, x);
    label_pos(&out, "Discard this note?");
    label_pos(&out, "1 line · 14 characters");
    frame(&mut app, &ctx, size, 1., vec![key(Key::Escape)]);
    assert!(app.dialog == Dialog::None);
    label_pos(&render(&mut app, &ctx, size, 1.1), "Keep this note");
    let out = close(&mut app);
    label_pos(&out, "Discard this note?");
    let out = click(&mut app, &ctx, size, label_pos(&out, "Keep editing"));
    label_pos(&out, "Keep this note");
    app.dock.launch(dock::Launch::New);
    let out = settled(&mut app, &ctx, size, 1.8);
    let tab = texts(&out)
        .find(|t| t.galley.text() == "Notes" && t.pos.y < 100.)
        .map(|t| t.pos + t.galley.size() * 0.5)
        .expect("inactive note tab");
    let out = click_with(&mut app, &ctx, size, tab, egui::PointerButton::Middle);
    label_pos(&out, "Discard this note?");
    let out = click(&mut app, &ctx, size, label_pos(&out, "Discard note"));
    assert!(app.dialog == Dialog::None && app.dock.open);
    label_pos(&out, "New tab");
    app.dock.launch(dock::Launch::Notes);
    render(&mut app, &ctx, size, 2.6);
    close(&mut app);
    assert!(!app.dock.open && app.dialog == Dialog::None);
    for text in ["First note", "Second note"] {
        app.dock.launch(dock::Launch::Notes);
        let out = settled(&mut app, &ctx, size, ctx.input(|i| i.time) + 0.1);
        click(&mut app, &ctx, size, label_pos(&out, "Write a note…"));
        let t = ctx.input(|i| i.time);
        frame(&mut app, &ctx, size, t + 0.1, typed(text));
    }
    let out = close(&mut app);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Discard note"));
    label_pos(&out, "First note");
    Ok(())
}

#[test]
fn failed_terminal_command_appends_only_on_click() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let request = "What caused this?";
    app.desk.session_mut().draft.text = request.into();
    app.dock.failed_terminal();
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.3);
    label_pos(&out, "Exit 101");
    assert_eq!(app.desk.session().draft.text, request);
    click(&mut app, &ctx, size, label_pos(&out, "Add to chat"));
    let s = app.desk.session();
    assert!(
        s.draft
            .text
            .starts_with("What caused this?\n\nTerminal · Exit 101\n    $ cargo test")
    );
    assert!(s.draft.text.ends_with("expected 42, got 40"));
    assert!(s.queue.is_empty() && app.jobs.is_empty());
    Ok(())
}

#[test]
fn terminal_and_agents_use_outlined_icons_on_light_surfaces() {
    let ctx = Context::default();
    configure(&ctx);
    for scheme in [crate::store::Scheme::Dark, crate::store::Scheme::Light] {
        let prefs = crate::store::Appearance {
            scheme,
            ..Default::default()
        };
        theme::apply(&ctx, &prefs, &[]);
        let out = ctx.run(Default::default(), |ctx| {
            let paint = ctx.debug_painter();
            Icon::Tail.draw(&paint, egui::pos2(16., 16.), 16., colors().fg);
            Icon::Terminal.draw(&paint, egui::pos2(44., 16.), 16., colors().fg);
        });
        let sprite = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Mesh(m) => Some(m),
                _ => None,
            })
            .expect("Agents pixel icon");
        assert!(sprite.calc_bounds().width() <= 16.);
        assert_eq!(
            sprite
                .vertices
                .iter()
                .any(|v| v.color == Color32::from_gray(55)),
            scheme == crate::store::Scheme::Light
        );
        let icon = texts(&out).find(|t| t.pos.x > 30.).expect("terminal icon");
        assert_eq!(icon.fallback_color, colors().fg);
        assert_eq!(
            icon.galley.job.sections[0].format.font_id.family,
            art::icon_family()
        );
        assert!(icon.galley.size().x > 12.);
        assert!(!icon.galley.rows[0].visuals.mesh.indices.is_empty());
        assert!((icon.pos.x + icon.galley.size().x * 0.5 - 44.).abs() < 1.);
    }
}

#[test]
fn lined_notes_copy_and_append_keep_the_original_plain_text() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    let note = "A long line of notes should wrap to the next rule without inserting a newline.\n\n• Check discount totals.";
    app.dock.launch(dock::Launch::Notes);
    let out = settled(&mut app, &ctx, size, 0.);
    click(&mut app, &ctx, size, label_pos(&out, "Write a note…"));
    frame(&mut app, &ctx, size, 0.5, typed(note));
    let out = render(&mut app, &ctx, size, 0.6);
    let at = button_pos(&out, "Copy note");
    let out = tap(&mut app, &ctx, size, at, egui::PointerButton::Primary);
    assert_eq!(copied(&out), Some(note));
    assert!(app.desk.session().draft.text.is_empty());
    click(&mut app, &ctx, size, label_pos(&out, "Add to chat"));
    assert_eq!(app.desk.session().draft.text, note);
    assert!(app.jobs.is_empty());
    Ok(())
}

#[test]
fn browser_controls_fit_beside_the_address_and_copy_the_loaded_one() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    let url = "https://example.org/cart?code=demo#total";
    app.dock.loaded_browser(url);
    let out = settled(&mut app, &ctx, size, 0.);
    // One row, left to right, with the site between the controls.
    let site = label_pos(&out, "example.org");
    let names = ["Back", "Forward", "Reload", "Annotate"];
    let left = names.map(|name| button_pos(&out, name));
    let right = ["Copy link", "Browser settings"].map(|name| button_pos(&out, name));
    let row = [&left[..], &[site], &right[..]].concat();
    assert!(
        row.windows(2)
            .all(|p| p[0].x < p[1].x && (p[0].y - p[1].y).abs() < 2.)
    );
    assert!(left[0].x > 380. && right[1].x < 750.);
    assert!(!shows(&out, url));
    // A click selects the whole address, so typing replaces it.
    let out = click(&mut app, &ctx, size, site);
    assert!(shows(&out, url));
    frame(&mut app, &ctx, size, 0.5, typed("another"));
    let out = render(&mut app, &ctx, size, 0.6);
    assert!(shows(&out, "another") && !shows(&out, url));
    let go = button_pos(&out, "Go to address");
    let at = button_pos(&out, "Copy link");
    assert!(go.x < at.x);
    let out = tap(&mut app, &ctx, size, at, egui::PointerButton::Primary);
    assert_eq!(copied(&out), Some(url));
    button_pos(&render(&mut app, &ctx, size, 0.9), "Copied");
    let out = render(&mut app, &ctx, size, 2.1);
    button_pos(&out, "Copy link");
    // What was typed stays until it is sent.
    assert!(shows(&out, "another"));
    assert!(app.desk.session().draft.text.is_empty() && app.jobs.is_empty());
    Ok(())
}

#[test]
fn browser_agent_switch_shares_the_tabs_until_the_last_one_or_the_session_closes() -> Result<()> {
    use crate::browser_tools::Grant;
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    let session = app.desk.session().id.clone();
    app.dock.loaded_browser("https://example.org/");
    let out = settled(&mut app, &ctx, size, 0.);
    let settings = button_pos(&out, "Browser settings");
    let out = click(&mut app, &ctx, size, settings);
    let agent = label_pos(&out, "Agent");
    assert!(Grant::for_turn(&session).is_none());
    let out = click(&mut app, &ctx, size, agent);
    assert!(Grant::for_turn(&session).is_some());
    label_pos(&out, "Shared with the main chat · Questions appear there");
    let reopened = click(&mut app, &ctx, size, settings);
    assert_eq!(agent, label_pos(&reopened, "Agent"));
    let place = || crate::shared::access::Place::of("https://example.org/").unwrap();
    crate::shared::access::allow(&session, Provider::Claude, place());
    click(&mut app, &ctx, size, agent);
    assert!(Grant::for_turn(&session).is_none());
    assert!(crate::shared::access::given(&session).is_empty());
    click(&mut app, &ctx, size, settings);
    click(&mut app, &ctx, size, agent);
    assert!(Grant::for_turn(&session).is_some());
    // Another tab or session in front, or no panel, only makes the page wait.
    app.dock.toggle();
    render(&mut app, &ctx, size, 2.2);
    assert!(Grant::for_turn(&session).is_some());
    app.dock.toggle();
    render(&mut app, &ctx, size, 2.3);
    app.dock.launch(dock::Launch::Notes);
    render(&mut app, &ctx, size, 2.5);
    assert!(Grant::for_turn(&session).is_some());
    app.new_chat(&ctx, false);
    settled(&mut app, &ctx, size, 2.6);
    assert!(Grant::for_turn(&session).is_some());
    crate::shared::access::allow(&session, Provider::Claude, place());
    app.close_tab(&ctx, 0);
    assert!(Grant::for_turn(&session).is_none());
    assert!(crate::shared::access::given(&session).is_empty());

    let session = app.desk.session().id.clone();
    app.dock.loaded_browser("https://example.org/");
    let out = settled(&mut app, &ctx, size, 3.);
    let out = click(&mut app, &ctx, size, button_pos(&out, "Browser settings"));
    click(&mut app, &ctx, size, label_pos(&out, "Agent"));
    assert!(Grant::for_turn(&session).is_some());
    crate::shared::access::allow(&session, Provider::Claude, place());
    frame_at_scale(
        &mut app,
        &ctx,
        size,
        5.,
        vec![key_with(Key::W, true, command())],
        1.,
        command(),
    );
    settled(&mut app, &ctx, size, 5.1);
    assert!(Grant::for_turn(&session).is_none());
    assert!(crate::shared::access::given(&session).is_empty());
    Ok(())
}

#[test]
fn browser_actions_wait_for_an_answer_about_the_page_they_were_asked_on() -> Result<()> {
    use crate::browser_tools::{Action, Grant, Host};
    use std::io::{BufRead, Read, Write};
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    app.dock.loaded_browser("https://example.org/");
    let out = settled(&mut app, &ctx, size, 0.);
    let out = click(&mut app, &ctx, size, button_pos(&out, "Browser settings"));
    click(&mut app, &ctx, size, label_pos(&out, "Agent"));
    let grant = Grant::for_turn(&app.desk.session().id).context("Not shared")?;
    let host = Host::start(&grant, Provider::Claude, "manual")?;
    let address = host.config["env"]["INITD_BROWSER_CONNECTION"]
        .as_str()
        .unwrap();
    let [port, id, _] = address.split(':').collect::<Vec<_>>()[..] else {
        bail!("{address}");
    };
    // What the provider's tool process does with one action.
    let ask = |action: Action| -> Result<_> {
        let mut socket = std::net::TcpStream::connect(format!("127.0.0.1:{port}"))?;
        socket.set_read_timeout(Some(Duration::from_secs(25)))?;
        socket.write_all(uuid::Uuid::parse_str(id)?.as_bytes())?;
        socket.read_exact(&mut [0; 16])?;
        serde_json::to_writer(&socket, &action)?;
        socket.write_all(b"\n")?;
        Ok(socket)
    };
    let pay = || Action::Click {
        selector: "#pay".into(),
    };
    let shown = |app: &mut App, button: &str| {
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            app.dock.browser_answers(&ctx);
            let out = render(app, &ctx, size, ctx.input(|i| i.time) + 0.1);
            if shows(&out, button) {
                // Long enough to read it.
                return settled(app, &ctx, size, ctx.input(|i| i.time) + 0.4);
            }
            assert!(Instant::now() < deadline, "The request never appeared");
            thread::sleep(Duration::from_millis(5));
        }
    };
    let answer = |socket| -> Result<Result<String, String>> {
        let mut line = String::new();
        std::io::BufReader::new(socket).read_line(&mut line)?;
        Ok(serde_json::from_str(&line)?)
    };
    // Nobody can be asked without a turn.
    let socket = ask(pay())?;
    let deadline = Instant::now() + Duration::from_secs(120);
    socket.set_nonblocking(true)?;
    while socket.peek(&mut [0]).is_err() {
        app.dock.browser_answers(&ctx);
        render(&mut app, &ctx, size, ctx.input(|i| i.time) + 0.1);
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(5));
    }
    socket.set_nonblocking(false)?;
    assert!(answer(socket)?.unwrap_err().contains("turn has ended"));

    running(&mut app, &ctx, Provider::Claude, vec![], 0);
    // The page is still hidden behind a dialog that leaves, so nobody could see what happens.
    app.dialog = Dialog::Help;
    let t = ctx.input(|i| i.time);
    settled(&mut app, &ctx, size, t + 0.1);
    let socket = ask(pay())?;
    app.dialog = Dialog::None;
    for n in 0..40 {
        app.dock.browser_answers(&ctx);
        let out = render(&mut app, &ctx, size, t + 0.21 + 0.0005 * f64::from(n));
        assert!(!shows(&out, "Claude · Waiting for your answer") && !app.dock.page_on_screen());
        thread::sleep(Duration::from_millis(5));
    }
    let out = shown(&mut app, "Claude · Waiting for your answer");
    label_pos(&out, "Claude requests permission");
    label_pos(
        &out,
        "Click on https://example.org\nButton, in the page's words: \"Pay now\"\nSelector: #pay\nPage: https://example.org/",
    );
    label_pos(&out, "Allow once");
    assert!(!shows(&out, "Allow for this session"));
    app.hide_chat = true;
    let t = ctx.input(|i| i.time);
    let out = settled(&mut app, &ctx, size, t + 0.1);
    click(&mut app, &ctx, size, label_pos(&out, "Show question"));
    assert!(!app.hide_chat);
    let out = shown(&mut app, "Deny");
    click(&mut app, &ctx, size, label_pos(&out, "Deny"));
    render(&mut app, &ctx, size, ctx.input(|i| i.time) + 0.1);
    assert!(answer(socket)?.unwrap_err().contains("The user declined."));

    // An answer for the session is listed, and can be taken back.
    let socket = ask(Action::Navigate {
        url: "https://docs.example.org/".into(),
    })?;
    let out = shown(&mut app, "Allow for this session");
    click(
        &mut app,
        &ctx,
        size,
        label_pos(&out, "Allow for this session"),
    );
    render(&mut app, &ctx, size, ctx.input(|i| i.time) + 0.1);
    assert!(answer(socket)?.is_ok());
    let session = app.desk.session().id.clone();
    assert_eq!(crate::shared::access::given(&session).len(), 1);
    let t = ctx.input(|i| i.time);
    let out = settled(&mut app, &ctx, size, t + 0.1);
    let settings = button_pos(&out, "Browser settings");
    let out = click(&mut app, &ctx, size, settings);
    let remove = "Remove Claude · Read https://docs.example.org";
    click(&mut app, &ctx, size, button_pos(&out, remove));
    assert!(crate::shared::access::given(&session).is_empty());
    click(&mut app, &ctx, size, settings);

    // Browser settings cover the page, so nothing starts behind them.
    let covered = |app: &mut App| {
        for _ in 0..40 {
            app.dock.browser_answers(&ctx);
            let out = render(app, &ctx, size, ctx.input(|i| i.time) + 0.01);
            assert!(!shows(&out, "Allow once"));
            thread::sleep(Duration::from_millis(5));
        }
    };
    click(&mut app, &ctx, size, settings);
    let socket = ask(pay())?;
    covered(&mut app);
    click(&mut app, &ctx, size, settings);
    let out = shown(&mut app, "Deny");
    click(&mut app, &ctx, size, label_pos(&out, "Deny"));
    render(&mut app, &ctx, size, ctx.input(|i| i.time) + 0.1);
    assert!(answer(socket)?.unwrap_err().contains("The user declined."));
    // Another tab in front of the shared one hides the page.
    app.dock.launch(dock::Launch::Notes);
    render(&mut app, &ctx, size, ctx.input(|i| i.time) + 0.1);
    let socket = ask(pay())?;
    covered(&mut app);
    assert!(answer(socket)?.unwrap_err().contains("does not see"));
    let close = key_with(Key::W, true, command());
    let t = ctx.input(|i| i.time);
    frame_at_scale(&mut app, &ctx, size, t + 0.1, vec![close], 1., command());
    settled(&mut app, &ctx, size, t + 0.2);

    let socket = ask(pay())?;
    shown(&mut app, "Allow once");
    let focus = key_with(Key::L, true, command());
    let t = ctx.input(|i| i.time);
    frame_at_scale(&mut app, &ctx, size, t + 0.1, vec![focus], 1., command());
    let out = frame(&mut app, &ctx, size, t + 0.2, typed("example.net"));
    label_pos(&out, "Allow once");
    frame(&mut app, &ctx, size, t + 0.3, vec![key(Key::Enter)]);
    let out = render(&mut app, &ctx, size, t + 0.4);
    assert!(!shows(&out, "Allow once"));
    assert!(answer(socket)?.unwrap_err().contains("taken over"));
    // Another session in front hides it as well.
    app.new_chat(&ctx, false);
    let socket = ask(pay())?;
    for n in 0..40 {
        render(&mut app, &ctx, size, t + 0.5 + 0.01 * f64::from(n));
        thread::sleep(Duration::from_millis(5));
    }
    assert!(answer(socket)?.unwrap_err().contains("does not see"));
    Ok(())
}

/// A page that goes out of sight gives up the keyboard, and the user may be
/// typing a password in it.
#[test]
fn nothing_an_agent_does_takes_the_page_out_of_sight() -> Result<()> {
    use webview::Event;
    let mut low = 0;
    for height in (60..400).step_by(4) {
        let (_dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        app.dock.loaded_browser("https://out-of-sight.test/");
        let size = [790, 570];
        let out = settled(&mut app, &ctx, size, 0.);
        let settings = button_pos(&out, "Browser settings");
        let out = click(&mut app, &ctx, size, settings);
        click(&mut app, &ctx, size, label_pos(&out, "Agent"));
        let size = [790, height];
        let t = ctx.input(|i| i.time);
        settled(&mut app, &ctx, size, t + 0.1);
        if !app.dock.page_on_screen() {
            low += 1;
            continue;
        }
        let elsewhere = "https://out-of-sight-elsewhere.test/".into();
        app.dock.browser_event(&ctx, Event::Stopped(elsewhere));
        settled(&mut app, &ctx, size, t + 0.2);
        assert!(app.dock.page_on_screen(), "{height}");
        let event = Event::Dialog(webview::Dialog {
            id: 1,
            ask: webview::Ask::Confirm,
            text: "many words ".repeat(180),
            from: "https://out-of-sight.test".into(),
            again: true,
        });
        app.dock.browser_event(&ctx, event);
        settled(&mut app, &ctx, size, t + 0.4);
        assert!(app.dock.page_on_screen(), "{height} with a question");
    }
    assert!((1..80).contains(&low), "{low} heights without a page");
    Ok(())
}

#[test]
fn a_password_ends_agent_access_until_the_user_lets_agents_in_again() -> Result<()> {
    use crate::browser_tools::Grant;
    use webview::Event;
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    let open = |app: &mut App, path: &str| {
        let address = format!("https://panel-lock.test/{path}");
        app.dock.browser_event(&ctx, Event::Opened(address));
        app.dock
            .browser_event(&ctx, Event::Watch { password: false });
    };
    let again = "Let agents in again";
    app.dock.loaded_browser("https://login.panel-lock.test/");
    let out = settled(&mut app, &ctx, size, 0.);
    let settings = button_pos(&out, "Browser settings");
    let out = click(&mut app, &ctx, size, settings);
    assert!(!shows(&out, again));
    let agent = label_pos(&out, "Agent");
    click(&mut app, &ctx, size, agent);
    let session = app.desk.session().id.clone();
    assert!(Grant::for_turn(&session).is_some());

    // The page the user types a password into.
    let t = ctx.input(|i| i.time);
    let out = settled(&mut app, &ctx, size, t + 0.1);
    assert!(!off(&out, "Annotate"));
    app.dock
        .browser_event(&ctx, Event::Watch { password: true });
    crate::shared::lock(
        crate::shared::Site::of("https://panel-lock.test/").unwrap(),
        true,
    );
    let t = ctx.input(|i| i.time);
    let ended = "Agent access to panel-lock.test has ended";
    let out = settled(&mut app, &ctx, size, t + 0.1);
    // Only the site is closed. Agents can go on in the other tabs.
    assert!(Grant::for_turn(&session).is_some() && mentions(&out, ended));
    assert!(off(&out, "Annotate"));
    let closed = || {
        let site = crate::shared::Site::of("https://panel-lock.test/");
        crate::shared::may_touch(site.as_ref(), crate::shared::Page::Clean).is_err()
    };
    let out = click(&mut app, &ctx, size, settings);
    assert!(mentions(&out, "This page still holds the password"));
    click(&mut app, &ctx, size, label_pos(&out, again));
    assert!(closed());

    // Neither the next page nor another session opens the site.
    open(&mut app, "home");
    app.new_chat(&ctx, false);
    app.dock.loaded_browser("https://app.panel-lock.test/");
    let t = ctx.input(|i| i.time);
    let out = settled(&mut app, &ctx, size, t + 0.1);
    let out = click(&mut app, &ctx, size, button_pos(&out, "Browser settings"));
    click(&mut app, &ctx, size, label_pos(&out, "Agent"));
    let t = ctx.input(|i| i.time);
    let out = settled(&mut app, &ctx, size, t + 0.1);
    // Nobody had access here, so nothing has ended.
    assert!(closed() && !mentions(&out, ended));
    let out = click(&mut app, &ctx, size, button_pos(&out, "Browser settings"));
    let out = click(&mut app, &ctx, size, label_pos(&out, again));
    assert!(!closed() && !shows(&out, again));
    Ok(())
}

#[test]
fn recent_files_are_bounded_and_move_reopened_files_to_the_top() {
    let mut files = Vec::new();
    for name in ["one", "two", "three", "four", "two"] {
        remember_file(&mut files, Path::new(name));
    }
    assert_eq!(files, ["two", "four", "three"].map(PathBuf::from));
}

#[cfg(target_os = "macos")]
#[test]
fn the_key_button_is_there_only_while_a_login_field_is_selected() -> Result<()> {
    use crate::ui::webview::Event;
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    const KEY: &str = "Choose a login";
    app.dock
        .loaded_browser("https://login.shop.example/sign-in");
    app.dock.offer_logins();
    let mut time = 0.;
    let mut seen = |app: &mut App, event| {
        app.dock.browser_event(&ctx, event);
        time += 1.;
        let out = settled(app, &ctx, size, time);
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        let there = update.nodes.iter().any(|(_, n)| n.label() == Some(KEY));
        // Beside the address, before the other buttons.
        assert!(!there || button_pos(&out, KEY).x < button_pos(&out, "Copy link").x);
        there
    };
    assert!(!seen(&mut app, Event::Watch { password: false }));
    assert!(seen(&mut app, Event::Login(true)));
    assert!(!seen(&mut app, Event::Loading(true)));
    assert!(seen(&mut app, Event::Loading(false)));
    // A quick tap comes in one frame, and the list opens for the page.
    let out = settled(&mut app, &ctx, size, 10.);
    let at = button_pos(&out, KEY);
    let tap = vec![primary(at, true), primary(at, false)];
    frame(&mut app, &ctx, size, 11., tap);
    assert!(!app.dock.away_from_page());
    app.dock.browser_event(&ctx, Event::Login(false));
    let out = settled(&mut app, &ctx, size, 12.);
    let update = out.platform_output.accesskit_update.as_ref().unwrap();
    assert!(!update.nodes.iter().any(|(_, n)| n.label() == Some(KEY)));
    Ok(())
}

#[test]
fn ads_are_blocked_until_the_user_says_otherwise_for_a_site_or_for_all() -> Result<()> {
    use crate::{blocklist::Cover, store::Blocking};
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 720];
    let page = "https://www.news.co.uk/today";
    assert_eq!(app.desk.blocking.cover(page), Cover::Blocked);
    // A local page has no switch of its own.
    app.dock.loaded_browser("http://localhost:5173/");
    let out = settled(&mut app, &ctx, size, 0.);
    let settings = button_pos(&out, "Browser settings");
    let out = click(&mut app, &ctx, size, settings);
    label_pos(&out, "Block ads and trackers");
    assert!(!shows(&out, "On this site"));

    app.dock.loaded_browser(page);
    let t = ctx.input(|i| i.time);
    let out = settled(&mut app, &ctx, size, t + 0.1);
    let out = click(&mut app, &ctx, size, button_pos(&out, "Browser settings"));
    let here = label_pos(&out, "On this site");
    let all = label_pos(&out, "Block ads and trackers");
    click(&mut app, &ctx, size, here);
    assert_eq!(app.desk.blocking.cover(page), Cover::Allowed);
    assert_eq!(
        app.desk.blocking.cover("https://bank.co.uk/"),
        Cover::Blocked
    );
    assert!(app.save_at.is_some());
    click(&mut app, &ctx, size, here);
    assert_eq!(app.desk.blocking, Blocking::default());
    click(&mut app, &ctx, size, here);
    let out = click(&mut app, &ctx, size, all);
    assert_eq!(app.desk.blocking.cover(page), Cover::Off);
    assert!(!shows(&out, "On this site"));

    // Saved, and on for a profile from before the switch.
    assert!(app.save_now());
    let dir = app.store.dir.clone();
    let desk = saved(app)?;
    assert!(!desk.blocking.on && desk.blocking.allowed.contains("news.co.uk"));
    let mut old = serde_json::to_value(crate::store::Desk::default())?;
    old.as_object_mut().unwrap().remove("blocking").unwrap();
    let old: crate::store::Desk = serde_json::from_value(old)?;
    assert!(old.blocking.on && dir.is_dir());
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn browser_settings_end_with_the_button_that_clears_its_data() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [1100, 900];
    app.dock.loaded_browser("https://example.org/");
    let out = settled(&mut app, &ctx, size, 0.);
    let out = click(&mut app, &ctx, size, button_pos(&out, "Browser settings"));
    let clear = label_pos(&out, "Clear browser data…");
    assert!(clear.y > label_pos(&out, "Brave").y);
    Ok(())
}

#[test]
fn browser_settings_say_whether_a_click_can_go_without_a_question() -> Result<()> {
    use crate::shared::access::Rights;
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [1100, 900];
    app.dock.loaded_browser("https://example.org/");
    let out = settled(&mut app, &ctx, size, 0.);
    let out = click(&mut app, &ctx, size, button_pos(&out, "Browser settings"));
    let bypass = Rights::of(Provider::Claude, "bypassPermissions");
    let always = !bypass.uses_freely(cfg!(windows));
    assert_eq!(mentions(&out, "Clicks and entries always ask"), always);
    let except = "clicks or types, except in Bypass and Full access";
    assert_eq!(mentions(&out, except), !always);
    Ok(())
}

#[test]
fn browser_settings_persist_and_plain_text_searches_only_on_submit() -> Result<()> {
    use crate::store::SearchEngine;
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    assert_eq!(app.desk.search_engine, SearchEngine::System);
    app.dock.loaded_browser("");
    let out = settled(&mut app, &ctx, size, 0.);
    let out = click(&mut app, &ctx, size, button_pos(&out, "Browser settings"));
    label_pos(&out, "Browser settings");
    label_pos(&out, "Agent");
    assert!(!app.desk.session_cookies);
    let out = click(
        &mut app,
        &ctx,
        size,
        label_pos(&out, "Session-only cookies"),
    );
    assert!(app.desk.session_cookies && !app.desk.local_pages);
    let local = label_pos(&out, "Local pages without asking");
    let out = click(&mut app, &ctx, size, local);
    assert!(app.desk.local_pages);
    click(&mut app, &ctx, size, label_pos(&out, "DuckDuckGo"));
    assert_eq!(app.desk.search_engine, SearchEngine::DuckDuckGo);
    let focus = key_with(Key::L, true, command());
    frame_at_scale(&mut app, &ctx, size, 3., vec![focus], 1., command());
    frame(&mut app, &ctx, size, 3.1, typed("asdasdasd"));
    let out = frame_at_scale(&mut app, &ctx, size, 3.2, vec![], 1., command());
    label_pos(&out, "asdasdasd");
    let go = button_pos(&out, "Go to address");
    let badge = label_pos(&out, "Shift+B");
    assert!(badge.y - go.y >= 20. && go.x + 13. < 750.);
    assert!(label_pos(&out, "L").x + 20. < go.x);
    // A quick tap comes in one frame. The page that opens may have the keyboard.
    frame(
        &mut app,
        &ctx,
        size,
        3.3,
        vec![primary(go, true), primary(go, false)],
    );
    assert!(!app.dock.away_from_page());
    let out = frame(&mut app, &ctx, size, 3.4, vec![]);
    label_pos(&out, "https://duckduckgo.com/?q=asdasdasd");
    assert!(app.save_now());
    let desk = saved(app)?;
    assert_eq!(desk.search_engine, SearchEngine::DuckDuckGo);
    assert!(desk.session_cookies && desk.local_pages);
    Ok(())
}

/// The user has entered an address and waits for its page.
fn waits_for_a_page(size: [u32; 2]) -> Result<(tempfile::TempDir, App, Context)> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    app.dock.loaded_browser("https://example.org/");
    settled(&mut app, &ctx, size, 0.);
    let focus = key_with(Key::L, true, command());
    frame_at_scale(&mut app, &ctx, size, 3., vec![focus], 1., command());
    frame(&mut app, &ctx, size, 3.1, typed("example.net"));
    frame(&mut app, &ctx, size, 3.2, vec![key(Key::Enter)]);
    for time in [3.3, 3.4] {
        assert!(!app.dock.away_from_page(), "after Enter");
        render(&mut app, &ctx, size, time);
    }
    Ok((dir, app, ctx))
}

#[test]
fn a_press_where_the_page_will_be_does_not_lead_away_from_it() -> Result<()> {
    let size = [1100, 700];
    let (_dir, mut app, ctx) = waits_for_a_page(size)?;
    let out = settled(&mut app, &ctx, size, 3.5);
    let page = button_pos(&out, "Browser settings") + egui::vec2(-40., 200.);
    frame(&mut app, &ctx, size, 4.5, vec![primary(page, true)]);
    assert!(!app.dock.away_from_page(), "a press on the page");
    frame(&mut app, &ctx, size, 4.6, vec![primary(page, false)]);
    let chat = egui::pos2(200., 200.);
    frame(&mut app, &ctx, size, 4.7, vec![primary(chat, true)]);
    assert!(app.dock.away_from_page(), "a press in the chat");
    Ok(())
}

#[test]
fn a_shortcut_leads_away_from_the_page_like_a_press() -> Result<()> {
    let size = [1100, 700];
    let (_dir, mut app, ctx) = waits_for_a_page(size)?;
    app.focus_prompt = true;
    render(&mut app, &ctx, size, 3.5);
    render(&mut app, &ctx, size, 3.6);
    assert!(app.dock.away_from_page(), "in the chat");
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn tab_goes_from_the_toolbar_into_the_page() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    app.dock.loaded_browser("https://example.org/");
    let out = settled(&mut app, &ctx, size, 0.);
    let at = label_pos(&out, "example.org");
    click(&mut app, &ctx, size, at);
    let mut time = 1.;
    for _ in 0..12 {
        if app.dock.entered_page() > 0 {
            break;
        }
        for down in [true, false] {
            time += 0.1;
            let mods = egui::Modifiers::NONE;
            frame(
                &mut app,
                &ctx,
                size,
                time,
                vec![key_with(Key::Tab, down, mods)],
            );
        }
    }
    assert_eq!(app.dock.entered_page(), 1);
    assert!(!app.dock.away_from_page());
    Ok(())
}

/// The page before is still there, and the user can correct what they typed.
#[test]
fn an_address_that_does_not_open_stays_in_the_field_unless_the_user_stops_it() -> Result<()> {
    use webview::Event;
    let size = [1100, 720];
    let site = "https://stays-there.test/";
    for stops in [false, true] {
        let (_dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        app.dock.loaded_browser(site);
        let out = settled(&mut app, &ctx, size, 0.);
        click(&mut app, &ctx, size, field_pos(&out, "Address"));
        for events in [vec![], typed("exmaple.test"), vec![key(Key::Enter)]] {
            let t = ctx.input(|i| i.time);
            frame(&mut app, &ctx, size, t + 0.1, events);
        }
        let on_the_way = "https://exmaple.test/";
        app.dock
            .browser_event(&ctx, Event::Source(on_the_way.into()));
        app.dock.browser_event(&ctx, Event::Loading(true));
        let t = ctx.input(|i| i.time);
        let out = settled(&mut app, &ctx, size, t + 0.1);
        assert!(!shows(&out, "stays-there.test"));
        if stops {
            click(&mut app, &ctx, size, button_pos(&out, "Stop loading"));
        }
        app.dock.browser_event(&ctx, Event::Source(site.into()));
        app.dock.browser_event(&ctx, Event::Loading(false));
        app.dock
            .browser_event(&ctx, Event::Error("No such host".into()));
        let t = ctx.input(|i| i.time);
        let out = settled(&mut app, &ctx, size, t + 0.1);
        assert_eq!(shows(&out, "exmaple.test"), !stops);
        assert_eq!(shows(&out, "stays-there.test"), stops);
    }
    Ok(())
}

/// There is something to load again as soon as there was an address, and to stop
/// also before that.
#[test]
fn reload_is_there_for_an_address_that_never_opened() -> Result<()> {
    let size = [1100, 720];
    for (source, loading, name, nothing) in [
        ("", false, "Reload", true),
        ("", true, "Stop loading", false),
        ("https://never-there.test/", false, "Reload", false),
        ("https://never-there.test/", true, "Stop loading", false),
    ] {
        let (_dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        app.dock.loaded_browser(source);
        app.dock
            .browser_event(&ctx, webview::Event::Loading(loading));
        let out = render(&mut app, &ctx, size, 0.);
        assert_eq!(off(&out, name), nothing, "{name} of {source:?}");
    }
    Ok(())
}
