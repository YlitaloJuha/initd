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
    for (number, name) in [
        ("4", "Side chat"),
        ("5", "Terminal"),
        ("6", "Browser"),
        ("7", "Notes"),
    ] {
        let pos = label_pos(&held, number);
        let title = label_pos(&held, name);
        assert!(pos.x > title.x && pos.x - title.x < 70. && pos.y < title.y);
    }
    for key in ["W", "T", "Shift+B"] {
        label_pos(&held, key);
    }
    let browser = press(&mut app, 0.2, Key::Num6);
    assert!(app.dock.browser_selected());
    label_pos(&browser, "Agent off");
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
    for name in ["Side chat", "Terminal", "Notes", "Browser"] {
        label_pos(&out, name);
    }
    let out = click(&mut app, &ctx, size, label_pos(&out, "Browser"));
    label_pos(&out, "Agent off");
    let tabs = label_pos(&out, "Browser");
    let out = click(
        &mut app,
        &ctx,
        size,
        egui::pos2(size[0] as f32 - 40. - 37., tabs.y),
    );
    let note = label_below(&out, "Notes", tabs.y + 100.);
    let out = click(&mut app, &ctx, size, note);
    label_pos(&out, "Agent off");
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
    label_pos(&out, "FILES");
    Ok(())
}

#[test]
fn side_chat_enter_never_queues_behind_a_workflow() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    app.setup.info = crate::workflow::tests::fixtures();
    // Keep dispatch from starting a process after the successful Enter.
    app.setup.checking = [true; 2];
    app.desk.session_mut().folders = model::folders(&[dir.path().to_owned()])?;
    app.dock.launch(dock::Launch::Chat);
    let size = [1170, 730];
    render(&mut app, &ctx, size, 0.);
    let controller = attach_workflow(&mut app, 1)?;
    controller.flow.paused = "Waiting for review".into();
    app.desk.sessions[1].draft.text = "Keep this draft".into();
    let enter = |app: &mut App, time: f64| {
        let out = render(app, &ctx, size, time);
        click(app, &ctx, size, label_pos(&out, "Keep this draft"));
        frame(
            app,
            &ctx,
            size,
            time + 0.4,
            vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
    };
    enter(&mut app, 0.1);
    assert!(app.desk.sessions[1].queue.is_empty());
    assert_eq!(app.desk.sessions[1].draft.text, "Keep this draft");
    assert!(app.notice.contains("workflow"));
    app.workflows.remove(&1);
    enter(&mut app, 0.6);
    assert_eq!(app.desk.sessions[1].queue.len(), 1);
    assert_eq!(app.desk.sessions[1].queue[0].draft.text, "Keep this draft");
    assert!(app.desk.sessions[1].draft.text.is_empty());
    assert!(app.desk.session().queue.is_empty());
    Ok(())
}

#[test]
fn side_chat_preserves_the_main_session() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    app.desk.session_mut().folders = vec![dir.path().to_owned()];
    app.desk.session_mut().draft.text = "Unsaved draft".into();
    app.dock.launch(dock::Launch::Chat);
    let out = render(&mut app, &ctx, [1170, 730], 0.);
    label_pos(&out, "Open in main chat");
    assert_eq!(app.desk.active, 0);
    assert_eq!(app.desk.sessions.len(), 2);
    assert_eq!(app.desk.session().draft.text, "Unsaved draft");
    assert!(app.desk.sessions[1].draft.text.is_empty());
    assert_eq!(app.desk.sessions[1].folders, app.desk.session().folders);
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
