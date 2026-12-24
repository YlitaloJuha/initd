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
fn press(app: &mut App, ctx: &Context, k: Key, mods: Modifiers) -> egui::FullOutput {
    let t = ctx.input(|i| i.time);
    for (n, pressed) in [(1., true), (2., false)] {
        let event = vec![key_with(k, pressed, mods)];
        frame_at_scale(app, ctx, SIZE, t + 0.05 * n, event, 1., mods);
    }
    render(app, ctx, SIZE, t + 0.15)
}

fn write(app: &mut App, ctx: &Context, text: &str) -> egui::FullOutput {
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
