use super::*;

#[test]
fn shortcut_badges_launch_the_tools_they_label() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let press = |app: &mut App, time: f64, key: Key| {
        let event = egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: command(),
        };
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
    label_pos(&browser, "Settings");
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
    let size = [790, 570];
    app.dock.launch(dock::Launch::New);
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    for name in ["Terminal", "Notes", "Browser"] {
        label_pos(&out, name);
    }
    let out = click(&mut app, &ctx, size, label_pos(&out, "Browser"));
    label_pos(&out, "Settings");
    let tabs = label_pos(&out, "Browser");
    let out = click(
        &mut app,
        &ctx,
        size,
        egui::pos2(size[0] as f32 - 40. - 37., tabs.y),
    );
    let note = label_below(&out, "Notes", tabs.y + 100.);
    let out = click(&mut app, &ctx, size, note);
    label_pos(&out, "Settings");
    label_pos(&out, "Temporary note");
    let out = click(
        &mut app,
        &ctx,
        size,
        egui::pos2(size[0] as f32 - 40. - 37., tabs.y),
    );
    label_pos(&out, "Notes");
    label_pos(&out, "Browser");
    app.show_tab(&ctx, Tab::Files);
    assert!(!app.dock.open);
    assert!(app.sidebar);
    let out = render(&mut app, &ctx, size, 1.8);
    label_pos(&out, "Files");
    Ok(())
}

#[test]
fn launcher_clears_search_and_opens_all_actions() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    app.dock.launch(dock::Launch::New);
    render(&mut app, &ctx, size, 0.);
    render(&mut app, &ctx, size, 0.1);
    let out = frame(
        &mut app,
        &ctx,
        size,
        0.2,
        vec![egui::Event::Text("localhost:8100".into())],
    );
    label_pos(&out, "http://localhost:8100/");
    let out = click(&mut app, &ctx, size, button_pos(&out, "Clear search"));
    label_pos(&out, "Terminal");
    frame(
        &mut app,
        &ctx,
        size,
        0.6,
        vec![egui::Event::Text("some text".into())],
    );
    let out = frame(&mut app, &ctx, size, 0.7, vec![launcher_key(Key::Escape)]);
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

fn launcher_key(key: Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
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
    render(&mut app, &ctx, size, 0.);
    render(&mut app, &ctx, size, 0.1);
    let out = frame(
        &mut app,
        &ctx,
        size,
        0.2,
        vec![egui::Event::Text("cart".into())],
    );
    label_pos(&out, "tests");
    frame(
        &mut app,
        &ctx,
        size,
        0.3,
        vec![launcher_key(Key::ArrowDown)],
    );
    frame(&mut app, &ctx, size, 0.4, vec![launcher_key(Key::Enter)]);
    assert!(!app.dock.open);
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.explorer[&0].docs.is_empty() {
        app.messages(&ctx);
        assert!(Instant::now() < deadline, "{}", app.notice);
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(app.explorer[&0].docs[0].path, second);
    assert_eq!(app.explorer[&0].recent_files, [second]);
    app.dock.launch(dock::Launch::New);
    render(&mut app, &ctx, size, 1.);
    let out = render(&mut app, &ctx, size, 1.1);
    assert!(label_pos(&out, "Recent files").y < label_pos(&out, "cart.rs").y);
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
            vec![egui::Event::Key {
                key: Key::W,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: command(),
            }],
            1.,
            command(),
        );
        render(app, &ctx, size, t + 0.3)
    };
    app.dock.launch(dock::Launch::Notes);
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    click(&mut app, &ctx, size, label_pos(&out, "Write a note…"));
    let out = frame(
        &mut app,
        &ctx,
        size,
        0.6,
        vec![egui::Event::Text("Keep this note".into())],
    );
    let x = button_pos(&out, &format!("Close tab · {}", theme::shortcut("W")));
    let out = click(&mut app, &ctx, size, x);
    label_pos(&out, "Discard this note?");
    label_pos(&out, "1 line · 14 characters");
    frame(
        &mut app,
        &ctx,
        size,
        1.,
        vec![egui::Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(app.dialog == Dialog::None);
    label_pos(&render(&mut app, &ctx, size, 1.1), "Keep this note");
    let out = close(&mut app);
    label_pos(&out, "Discard this note?");
    let out = click(&mut app, &ctx, size, label_pos(&out, "Keep editing"));
    label_pos(&out, "Keep this note");
    app.dock.launch(dock::Launch::New);
    render(&mut app, &ctx, size, 1.8);
    let out = render(&mut app, &ctx, size, 1.9);
    let tab = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "Notes" && t.pos.y < 100. => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            _ => None,
        })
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
            .starts_with("What caused this?\nTerminal · Exit 101\n    $ cargo test")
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
        let icon = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.pos.x > 30. => Some(t),
                _ => None,
            })
            .expect("terminal icon");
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
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    click(&mut app, &ctx, size, label_pos(&out, "Write a note…"));
    frame(
        &mut app,
        &ctx,
        size,
        0.5,
        vec![egui::Event::Text(note.into())],
    );
    let out = render(&mut app, &ctx, size, 0.6);
    let at = button_pos(&out, "Copy note");
    let press = |pressed| {
        vec![
            egui::Event::PointerMoved(at),
            egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]
    };
    frame(&mut app, &ctx, size, 0.7, press(true));
    let out = frame(&mut app, &ctx, size, 0.8, press(false));
    assert!(
        out.platform_output
            .commands
            .iter()
            .any(|cmd| matches!(cmd,egui::OutputCommand::CopyText(t) if t==note))
    );
    assert!(app.desk.session().draft.text.is_empty());
    click(&mut app, &ctx, size, label_pos(&out, "Add to chat"));
    assert_eq!(app.desk.session().draft.text, note);
    assert!(app.jobs.is_empty());
    Ok(())
}

#[test]
fn browser_actions_fit_and_copy_the_loaded_address() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    let url = "https://example.org/cart?code=demo#total";
    app.dock.loaded_browser(url);
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    let at = label_pos(&out, "Copy link");
    let annotate = label_pos(&out, "Annotate");
    let settings = label_pos(&out, "Settings");
    assert!(
        (annotate.y - at.y).abs() < 2. && (settings.y - at.y).abs() < 2.,
        "{annotate:?} {at:?} {settings:?}"
    );
    assert!(annotate.x < at.x && at.x < settings.x && settings.x < 750.);
    let location = label_pos(&out, url);
    assert!(at.y > location.y + 300.);
    click(&mut app, &ctx, size, location);
    frame(
        &mut app,
        &ctx,
        size,
        0.5,
        vec![egui::Event::Text("another".into())],
    );
    let out = render(&mut app, &ctx, size, 0.6);
    let go = button_pos(&out, "Go to address");
    assert!(go.y < at.y && go.x < 750.);
    let press = |pressed| {
        vec![
            egui::Event::PointerMoved(at),
            egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]
    };
    frame(&mut app, &ctx, size, 0.7, press(true));
    let out = frame(&mut app, &ctx, size, 0.8, press(false));
    assert!(
        out.platform_output
            .commands
            .iter()
            .any(|cmd| matches!(cmd,egui::OutputCommand::CopyText(t) if t==url))
    );
    label_pos(&render(&mut app, &ctx, size, 0.9), "Copied");
    label_pos(&render(&mut app, &ctx, size, 2.1), "Copy link");
    assert!(app.desk.session().draft.text.is_empty() && app.jobs.is_empty());
    Ok(())
}

#[test]
fn browser_agent_switch_only_shares_the_visible_tab() -> Result<()> {
    use crate::browser_tools::Grant;
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let session = app.desk.session().id.clone();
    app.dock.loaded_browser("https://example.org/");
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    let settings = label_pos(&out, "Settings");
    let out = click(&mut app, &ctx, size, settings);
    let agent = label_pos(&out, "Agent");
    assert!(Grant::for_turn(&session).is_none());
    let out = click(&mut app, &ctx, size, agent);
    assert!(Grant::for_turn(&session).is_some());
    label_pos(&out, "Main chat · approval required for each action");
    let reopened = click(&mut app, &ctx, size, settings);
    assert_eq!(agent, label_pos(&reopened, "Agent"));
    click(&mut app, &ctx, size, agent);
    assert!(Grant::for_turn(&session).is_none());
    click(&mut app, &ctx, size, settings);
    click(&mut app, &ctx, size, agent);
    assert!(Grant::for_turn(&session).is_some());
    app.dock.launch(dock::Launch::Notes);
    render(&mut app, &ctx, size, 2.5);
    assert!(Grant::for_turn(&session).is_none());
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

#[test]
fn browser_settings_persist_and_plain_text_searches_only_on_submit() -> Result<()> {
    use crate::store::SearchEngine;
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    assert_eq!(app.desk.search_engine, SearchEngine::System);
    app.dock.loaded_browser("");
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Settings"));
    label_pos(&out, "Browser settings");
    label_pos(&out, "Agent");
    assert!(!app.desk.session_cookies);
    let out = click(
        &mut app,
        &ctx,
        size,
        label_pos(&out, "Session-only cookies"),
    );
    assert!(app.desk.session_cookies);
    click(&mut app, &ctx, size, label_pos(&out, "DuckDuckGo"));
    assert_eq!(app.desk.search_engine, SearchEngine::DuckDuckGo);
    let focus = egui::Event::Key {
        key: Key::L,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: command(),
    };
    frame_at_scale(&mut app, &ctx, size, 1., vec![focus], 1., command());
    frame(
        &mut app,
        &ctx,
        size,
        1.1,
        vec![egui::Event::Text("asdasdasd".into())],
    );
    let out = frame_at_scale(&mut app, &ctx, size, 1.2, vec![], 1., command());
    label_pos(&out, "asdasdasd");
    let go = button_pos(&out, "Go to address");
    let badge = label_pos(&out, "Shift+B");
    assert!(badge.y - go.y >= 20. && go.x + 13. < 750.);
    assert!(label_pos(&out, "L").x + 20. < go.x);
    let out = click(&mut app, &ctx, size, go);
    label_pos(&out, "https://duckduckgo.com/?q=asdasdasd");
    assert!(app.save_now());
    drop(app);
    let (_, desk) = Store::open(dir.path().join("store"))?;
    assert_eq!(desk.search_engine, SearchEngine::DuckDuckGo);
    assert!(desk.session_cookies);
    Ok(())
}
