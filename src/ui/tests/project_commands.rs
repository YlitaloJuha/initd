//! Commands saved for a project, run in terminals of the side panel.
use super::commit_files::{now, place, press};
use super::commits::{SIZE, project, wait_for};
use super::*;
use crate::store::{NewWorktrees, ProjectCommand};
use std::fs;

/// Click the text that is lowest on the screen, for words that a header shows too.
fn choose(app: &mut App, ctx: &Context, text: &str) {
    let out = now(app, ctx, SIZE);
    let at = texts(&out).filter(|t| t.galley.text() == text);
    let at = at.max_by(|a, b| a.pos.y.total_cmp(&b.pos.y)).expect(text);
    click(app, ctx, SIZE, at.pos + egui::vec2(6., 6.));
}

fn setup(folder: &Path, command: &str) -> ProjectCommand {
    ProjectCommand {
        folder: folder.into(),
        command: command.into(),
        new_worktrees: NewWorktrees::Ask,
        ..Default::default()
    }
}

/// Make a worktree of the first folder for this chat, or for a new one.
fn isolate(app: &mut App, ctx: &Context, switch: bool) -> PathBuf {
    if switch {
        app.switch_to_worktree();
        choose(app, ctx, "Switch to worktree");
    } else {
        app.open_trees();
        press(app, ctx, SIZE, "Isolate in Git");
        choose(app, ctx, "Start new chat");
    }
    wait_while(app, ctx, |app| app.trees.busy);
    app.desk.session().folders[0].clone()
}

fn wait_for_file(app: &mut App, ctx: &Context, path: &Path) -> String {
    let read = || fs::read_to_string(path).unwrap_or_default();
    let deadline = Instant::now() + Duration::from_secs(120);
    while !read().ends_with('\n') {
        assert!(Instant::now() < deadline, "nothing in {}", path.display());
        now(app, ctx, SIZE);
        thread::sleep(Duration::from_millis(10));
    }
    read()
}

#[test]
fn a_saved_command_runs_in_its_folder_and_only_when_chosen() -> Result<()> {
    let (_dir, mut app, ctx, source) = project()?;
    ctx.enable_accesskit();
    fs::write(source.join("server.js"), "")?;
    app.dock.launch(dock::Launch::New);
    press(&mut app, &ctx, SIZE, "Save a command for this project");
    // The field is ready to type in.
    now(&mut app, &ctx, SIZE);
    let t = ctx.input(|i| i.time) + 0.1;
    frame(
        &mut app,
        &ctx,
        SIZE,
        t,
        typed("pwd > ran;\u{1b} exec sleep 60"),
    );
    press(&mut app, &ctx, SIZE, "Name");
    frame(&mut app, &ctx, SIZE, t + 2., typed("Dev server"));
    press(&mut app, &ctx, SIZE, "Close");
    assert!(app.save_now());

    let mut app = restart(app)?;
    app.dock.launch(dock::Launch::New);
    let out = now(&mut app, &ctx, SIZE);
    label_pos(&out, "pwd > ran; exec sleep 60");
    assert!(!app.dock.has_shell() && !source.join("ran").exists());
    press(
        &mut app,
        &ctx,
        SIZE,
        "Dev server · pwd > ran; exec sleep 60",
    );
    let ran = wait_for_file(&mut app, &ctx, &source.join("ran"));
    assert_eq!(Path::new(ran.trim_end()), source);
    // The second half of a double-click does not start it again.
    fs::remove_file(source.join("ran"))?;
    let at = place(&mut app, &ctx, SIZE, "Interrupt running command · Ctrl+C");
    tap(&mut app, &ctx, SIZE, at, egui::PointerButton::Primary);
    let t = ctx.input(|i| i.time);
    let deadline = Instant::now() + Duration::from_secs(120);
    while !shows(&render(&mut app, &ctx, SIZE, t + 0.01), "Run again") {
        assert!(Instant::now() < deadline, "it was not stopped");
        thread::sleep(Duration::from_millis(5));
    }
    tap(&mut app, &ctx, SIZE, at, egui::PointerButton::Primary);
    label_pos(&now(&mut app, &ctx, SIZE), "Run again");
    assert!(!source.join("ran").exists());
    press(&mut app, &ctx, SIZE, "Run again");
    wait_for_file(&mut app, &ctx, &source.join("ran"));

    // Search finds it too, after a file of that name, and starts it only when it is chosen.
    fs::remove_file(source.join("ran"))?;
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    app.open_palette();
    now(&mut app, &ctx, SIZE);
    let t = ctx.input(|i| i.time) + 0.1;
    frame(&mut app, &ctx, SIZE, t, typed("server"));
    let out = now(&mut app, &ctx, SIZE);
    let found = label_pos(&out, "Run   /   Dev server · pwd > ran; exec sleep 60");
    assert!(found.y > label_pos(&out, "demo project/server.js").y);
    assert!(!source.join("ran").exists());
    click(&mut app, &ctx, SIZE, found);
    wait_for_file(&mut app, &ctx, &source.join("ran"));

    app.open_commands(&ctx);
    press(&mut app, &ctx, SIZE, "Remove");
    press(&mut app, &ctx, SIZE, "Close");
    app.dock.launch(dock::Launch::New);
    let out = now(&mut app, &ctx, SIZE);
    label_pos(&out, "Commands");
    assert_eq!(count(&out, "pwd > ran; exec sleep 60"), 0);
    assert!(app.save_now() && saved(app)?.commands.is_empty());
    Ok(())
}

#[test]
fn a_new_worktree_is_set_up_only_after_a_yes() -> Result<()> {
    let (_dir, mut app, ctx, source) = project()?;
    ctx.enable_accesskit();
    fs::write(source.join(".env"), "KEY=1\n")?;
    let line = r#"cp "$INITD_SOURCE/.env" . && until [ -e go ]; do sleep 0.1; done"#;
    app.desk.commands = vec![setup(&source, line)];

    let tree = isolate(&mut app, &ctx, true);
    let out = now(&mut app, &ctx, SIZE);
    label_pos(&out, line);
    press(&mut app, &ctx, SIZE, "Not now");
    assert!(app.dialog == Dialog::None && !app.dock.has_shell());
    // Another chat for the same worktree does not ask again.
    app.open_trees();
    choose(&mut app, &ctx, "Open in new chat");
    wait_while(&mut app, &ctx, |app| app.trees.busy);
    assert!(app.dialog == Dialog::None && !app.dock.has_shell());
    assert!(!tree.join(".env").exists());

    app.activate(&ctx, 0);
    app.desk.session_mut().folders = vec![source.clone()];
    let tree = isolate(&mut app, &ctx, false);
    press(
        &mut app,
        &ctx,
        SIZE,
        "Always run this command in new worktrees",
    );
    press(&mut app, &ctx, SIZE, "Run");
    let status = format!("Setting up this worktree · {line}");
    label_pos(&now(&mut app, &ctx, SIZE), &status);
    // The keyboard stays in the new chat.
    let t = ctx.input(|i| i.time) + 0.1;
    frame(&mut app, &ctx, SIZE, t, typed("Add gift cards"));
    assert_eq!(app.desk.session().draft.text, "Add gift cards");
    assert_eq!(wait_for_file(&mut app, &ctx, &tree.join(".env")), "KEY=1\n");
    // It is about this chat only, and ends with the command.
    let index = app.desk.active;
    app.activate(&ctx, 0);
    assert!(!shows(&now(&mut app, &ctx, SIZE), &status));
    app.activate(&ctx, index);
    fs::write(tree.join("go"), "")?;
    wait_for(&mut app, &ctx, "Finished");
    assert!(!shows(&now(&mut app, &ctx, SIZE), &status));

    // The yes was for this text and for worktrees that the person makes.
    let changed = "echo no such tool; (exit 3)";
    app.activate(&ctx, 0);
    let schedule = schedule_for(app.desk.session(), &Local::now());
    let route = Route::Single(Provider::Claude);
    app.prepare_automation(
        &ctx,
        automation::Change {
            index: None,
            schedule,
            target: model::Session::new(vec![source.clone()], route),
            isolated: vec![source.clone()],
        },
    );
    wait_while(&mut app, &ctx, |app| app.trees.busy);
    assert_eq!(app.desk.schedules.len(), 1, "{}", app.schedule.error);
    assert!(app.dialog == Dialog::None && !app.dock.has_shell());
    app.open_commands(&ctx);
    label_pos(&now(&mut app, &ctx, SIZE), "Runs without asking");
    let t = ctx.input(|i| i.time);
    press(&mut app, &ctx, SIZE, "Command");
    let all = key_with(Key::A, true, command());
    frame(&mut app, &ctx, SIZE, t + 2., vec![all]);
    frame(&mut app, &ctx, SIZE, t + 2.1, typed(changed));
    press(&mut app, &ctx, SIZE, "Close");
    isolate(&mut app, &ctx, false);
    assert!(!app.dock.has_shell());
    press(&mut app, &ctx, SIZE, "Run");
    let failed = format!("Setting up this worktree failed · Exit 3 · {changed}");
    wait_for(&mut app, &ctx, &failed);
    press(&mut app, &ctx, SIZE, "Add to chat");
    let report = "Terminal · Exit 3\n    $ echo no such tool; (exit 3)\n    no such tool";
    assert_eq!(app.desk.session().draft.text, report);
    Ok(())
}

#[test]
fn every_repository_of_a_new_chat_is_set_up() -> Result<()> {
    let (_dir, mut app, ctx, first) = project()?;
    let (_other, _, second) = workspace::trees::tests::fixture()?;
    ctx.enable_accesskit();
    app.desk.commands = vec![
        setup(&first, "echo 1 > ran"),
        setup(&second, "echo 2 > ran"),
    ];
    app.desk.commands[1].new_worktrees = NewWorktrees::Always;
    let both = crate::store::SessionTemplate {
        folders: vec![first.clone(), second.clone()],
        worktrees: vec![first.clone(), second.clone()],
        ..Default::default()
    };
    let isolate = |app: &mut App| {
        app.create_worktrees(&ctx, both.clone(), String::new());
        wait_while(app, &ctx, |app| app.trees.busy);
        app.desk.session().folders.clone()
    };
    let trees = isolate(&mut app);
    label_pos(&now(&mut app, &ctx, SIZE), "echo 1 > ran");
    press(&mut app, &ctx, SIZE, "Run");
    for (tree, said) in trees.iter().zip(["1\n", "2\n"]) {
        assert_eq!(wait_for_file(&mut app, &ctx, &tree.join("ran")), said);
    }
    assert!(!first.join("ran").exists() && !second.join("ran").exists());

    // Closing the first question is a no to that one only.
    let trees = isolate(&mut app);
    label_pos(&now(&mut app, &ctx, SIZE), "echo 1 > ran");
    let t = ctx.input(|i| i.time) + 0.1;
    frame(&mut app, &ctx, SIZE, t, vec![key(Key::Escape)]);
    assert!(app.dialog == Dialog::None);
    assert_eq!(wait_for_file(&mut app, &ctx, &trees[1].join("ran")), "2\n");
    assert!(!trees[0].join("ran").exists());
    Ok(())
}

#[test]
fn missing_folders_and_older_sessions_do_no_harm() -> Result<()> {
    let (dir, mut app, ctx, _source) = project()?;
    ctx.enable_accesskit();
    let gone = dir.path().join("gone");
    app.desk.commands = vec![setup(&gone, "touch ran"), setup(dir.path(), "touch ran")];
    app.desk.session_mut().folders = vec![gone.clone()];
    app.dock.launch(dock::Launch::New);
    press(&mut app, &ctx, SIZE, "touch ran · gone");
    wait_for(&mut app, &ctx, "Working folder is unavailable");
    app.open_commands(&ctx);
    label_pos(&now(&mut app, &ctx, SIZE), "gone");
    assert!(!gone.exists() && !dir.path().join("ran").exists());

    let mut older = serde_json::to_value(&app.desk)?;
    older.as_object_mut().unwrap().remove("commands");
    assert!(serde_json::from_value::<Desk>(older)?.commands.is_empty());
    Ok(())
}

pub(super) fn shots(draw: provider_messages::Draw) -> Result<()> {
    use crate::store::Scheme::{Dark, Light};
    let named = |folder: &Path, name: &str, command: &str| ProjectCommand {
        name: name.into(),
        new_worktrees: NewWorktrees::Ignore,
        ..setup(folder, command)
    };
    for (theme, scheme) in [("dark", Dark), ("light", Light)] {
        for (kind, size) in [("", [1250, 800]), ("-small", [790, 570])] {
            let (_dir, mut app, ctx, source) = project()?;
            ctx.enable_accesskit();
            let mut draw = |app: &mut App, name: &str| {
                wait_while(app, &ctx, |app| app.explorer.values().any(|ex| ex.loading));
                draw(app, &format!("commands-{name}{theme}{kind}"), size)
            };
            app.desk.appearance.scheme = scheme;
            app.dock.launch(dock::Launch::New);
            draw(&mut app, "none-")?;
            let long = "npm ci --prefer-offline --no-audit && cp \"$INITD_SOURCE/.env\" . && npm run build:packages -- --filter=storefront --concurrency=4";
            app.desk.commands = vec![
                named(&source, "Dev server", "npm run dev"),
                named(&source, "", "cargo test --workspace"),
                named(&source, "Prepare", long),
            ];
            app.desk.commands[2].new_worktrees = NewWorktrees::Always;
            let recent = &mut app.explorer.get_mut(&0).unwrap().recent_files;
            recent.push(source.join("src/cart.ts"));
            draw(&mut app, "tab-")?;
            app.open_commands(&ctx);
            draw(&mut app, "edit-")?;
            app.dialog = Dialog::SetUp(vec![source.clone()], false);
            draw(&mut app, "ask-")?;
            app.open_palette();
            now(&mut app, &ctx, size);
            let t = ctx.input(|i| i.time) + 0.1;
            frame(&mut app, &ctx, size, t, typed("npm"));
            draw(&mut app, "search-")?;
            app.dialog = Dialog::None;
            for (name, line, text) in [
                (
                    "running-",
                    "echo Installing 214 packages; sleep 20",
                    "Installing",
                ),
                (
                    "failed-",
                    "echo 'cp: /shop/.env: No such file or directory'; (exit 1)",
                    "Exit 1",
                ),
            ] {
                app.dock = dock::Dock::for_session(0);
                app.desk.commands = vec![setup(&source, line)];
                app.desk.commands[0].new_worktrees = NewWorktrees::Always;
                app.set_up(&ctx, vec![source.clone()]);
                let deadline = Instant::now() + Duration::from_secs(120);
                while !mentions(&now(&mut app, &ctx, size), text) && Instant::now() < deadline {
                    thread::sleep(Duration::from_millis(20));
                }
                thread::sleep(Duration::from_millis(300));
                draw(&mut app, name)?;
            }
        }
    }
    Ok(())
}
