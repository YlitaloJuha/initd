//! Chats that start without a folder, and how their files get one.
use super::background::{idle, send, stand_in, until};
use super::*;
use crate::ui::loose::Moving;
use crate::workspace::loose as scratch;

const SIZE: [u32; 2] = [1100, 720];

fn began(app: &mut App, ctx: &Context) -> Result<PathBuf> {
    app.desk.session_mut().folders.clear();
    send(app, ctx, Provider::Claude, "Plan a small shop")?;
    until(app, ctx, idle);
    let s = app.desk.session();
    assert_eq!(s.folders.len(), 1, "{}", app.notice);
    Ok(s.folders[0].clone())
}

fn answer(app: &App) -> &Entry {
    let mut said = app.desk.session().history.iter().rev();
    said.find(|e| e.author == "Claude").expect("an answer")
}

fn moved(app: &mut App, ctx: &Context) {
    wait_while(app, ctx, |app| app.keeping.is_some());
}

#[test]
fn a_chat_without_a_folder_starts_at_once_and_its_files_move_when_asked() -> Result<()> {
    let (f, dir, mut app, ctx) = stand_in()?;
    ctx.enable_accesskit();
    let temporary = began(&mut app, &ctx)?;
    assert!(scratch::is(&temporary) && temporary.starts_with(model::normalise(&app.store.dir)?));
    assert!(!answer(&app).failed, "{}", answer(&app).body);
    assert!(app.desk.session().threads[0].id.is_some());
    // It is the chat that has a name, not its folder.
    assert_eq!(
        session_tabs::tab_name(app.desk.session()),
        "Plan a small shop"
    );

    std::fs::create_dir_all(temporary.join("src"))?;
    std::fs::write(temporary.join("src/cart.rs"), "cart")?;
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    let out = settled(&mut app, &ctx, SIZE, 1.);
    let files = app.explorer[&0].workspace.files.len();
    assert!(mentions(&out, "in a temporary folder"), "{files}");
    button_pos(&out, "Keep these files in a folder of your own");
    let later = button_pos(&out, "Later");
    let menu = click(&mut app, &ctx, SIZE, button_pos(&out, "Keep files…"));
    label_pos(&menu, "New folder…");
    label_pos(&menu, "Existing folder…");
    let out = click(&mut app, &ctx, SIZE, later);
    let out = match shows(&out, "Keep files…") {
        // The first click only closed the menu.
        true => click(&mut app, &ctx, SIZE, later),
        false => out,
    };
    assert!(!shows(&out, "Keep files…"));

    // Another chat on the same folder goes along.
    app.new_chat(&ctx, true);
    app.activate(&ctx, 0);
    let s = app.desk.session_mut();
    let file = temporary.join("src/cart.rs");
    s.draft.references = vec![("src/cart.rs".into(), file.clone())];
    let shop = model::normalise(dir.path())?.join("shop");
    app.keep_in(&ctx, shop.clone(), true)?;
    for i in [1, 0] {
        app.activate(&ctx, i);
        let error = send(&mut app, &ctx, Provider::Claude, "Go on").unwrap_err();
        assert!(error.to_string().contains("have moved"), "{error}");
        app.desk.session_mut().draft.text.clear();
    }
    moved(&mut app, &ctx);
    assert_eq!(app.notice, "");
    assert!(!temporary.exists());
    assert_eq!(std::fs::read_to_string(shop.join("src/cart.rs"))?, "cart");
    for s in &app.desk.sessions {
        assert_eq!(s.folders, std::slice::from_ref(&shop));
        assert!(!s.loose() && s.moved.as_ref() == Some(&(temporary.clone(), shop.clone())));
    }
    let s = app.desk.session();
    assert_eq!(s.draft.references[0].1, shop.join("src/cart.rs"));
    // A link in an earlier answer leads to the file where it is now.
    assert_eq!(app.session_file(file)?, shop.join("src/cart.rs"));

    // The new conversation learns what was said, and only once.
    assert!(s.threads[0].id.is_none());
    let order = app.desk.chat_order(s);
    let text = s.chat_draft(&order).carried.expect("the recent text");
    assert!(text.contains("Plan a small shop"));
    let codex = app.desk.order_on(s, Route::Single(Provider::Codex));
    assert!(s.chat_draft(&codex).carried.is_none(), "it was never asked");
    send(&mut app, &ctx, Provider::Claude, "Go on")?;
    until(&mut app, &ctx, idle);
    assert!(!answer(&app).failed, "{}", answer(&app).body);
    let s = app.desk.session();
    assert!(s.threads[0].id.is_some());
    assert!(s.chat_draft(&order).carried.is_none());

    // All of it is still known after a restart.
    app.save_now();
    let app = restart(app)?;
    assert_eq!(app.desk.sessions[0].moved, Some((temporary, shop)));
    drop(f);
    Ok(())
}

#[test]
fn files_stay_in_the_temporary_folder_when_they_cannot_move() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let temporary = began(&mut app, &ctx)?;
    std::fs::write(temporary.join("notes.md"), "Notes")?;
    let taken = model::normalise(dir.path())?.join("taken");
    std::fs::create_dir(&taken)?;
    std::fs::write(taken.join("notes.md"), "Mine")?;
    let error = app.keep_in(&ctx, taken.clone(), true).unwrap_err();
    assert!(error.to_string().contains("there already"), "{error}");
    app.keep_in(&ctx, taken.clone(), false)?;
    moved(&mut app, &ctx);
    assert!(app.notice.contains("Nothing was moved"), "{}", app.notice);
    assert_eq!(app.desk.session().folders, std::slice::from_ref(&temporary));
    assert_eq!(std::fs::read_to_string(taken.join("notes.md"))?, "Mine");

    // Not while an agent works there, also from another chat.
    app.new_chat(&ctx, true);
    running(&mut app, &ctx, Provider::Codex, vec![], 5);
    app.activate(&ctx, 0);
    let shop = dir.path().join("shop");
    assert!(app.keep_in(&ctx, shop.clone(), true).is_err());
    assert!(!shop.exists() && temporary.join("notes.md").is_file());
    Ok(())
}

#[test]
fn edits_made_during_a_move_survive() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let t = began(&mut app, &ctx)?;
    std::fs::write(t.join("notes.md"), "Notes")?;
    let doc = Document::open(t.join("notes.md"), std::slice::from_ref(&t))?;
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.pages.insert(doc.path.clone(), Default::default());
    ex.recent_files.push(doc.path.clone());
    app.closed.push((0, Some(doc.path.clone())));
    ex.docs.push(doc);
    ex.active = Some(0);
    let shop = model::normalise(dir.path())?.join("shop");
    app.keep_in(&ctx, shop.clone(), true)?;
    app.explorer.get_mut(&0).unwrap().docs[0].edit(|s| s.push_str(" typed"));
    assert!(app.dirty());
    moved(&mut app, &ctx);
    assert!(app.dirty(), "the edit is gone without a word");
    let ex = &app.explorer[&0];
    assert_eq!(ex.active, Some(0));
    let path = shop.join("notes.md");
    assert!(ex.pages.contains_key(&path));
    assert_eq!(ex.recent_files, std::slice::from_ref(&path));
    assert_eq!(app.closed.last(), Some(&(0, Some(path.clone()))));
    assert_eq!(std::fs::read_to_string(path)?, "Notes");
    assert_eq!(app.explorer[&0].docs[0].path, shop.join("notes.md"));
    Ok(())
}

#[test]
fn no_chat_gets_overlapping_folders() -> Result<()> {
    for nested in [true, false] {
        let (_f, dir, mut app, ctx) = stand_in()?;
        let t = began(&mut app, &ctx)?;
        std::fs::write(t.join("notes.md"), "Notes")?;
        let web = model::normalise(dir.path())?.join("web");
        std::fs::create_dir(&web)?;
        app.new_chat(&ctx, true);
        app.desk.session_mut().folders.push(web.clone());
        send(&mut app, &ctx, Provider::Claude, "Hello")?;
        until(&mut app, &ctx, idle);
        app.activate(&ctx, 0);
        let to = if nested {
            web.join("prototype")
        } else {
            web.clone()
        };
        let kept = app.keep_in(&ctx, to, nested);
        moved(&mut app, &ctx);
        assert!(kept.is_err() || model::folders(&app.desk.sessions[1].folders).is_ok());
    }
    Ok(())
}

#[test]
fn a_worktree_never_hides_temporary_files() -> Result<()> {
    use super::commits::git;
    let (_f, _dir, mut app, ctx) = stand_in()?;
    let t = began(&mut app, &ctx)?;
    std::fs::write(t.join("notes.md"), "Notes")?;
    git(&t, 1, &["init", "-q", "-b", "main"])?;
    git(&t, 1, &["add", "."])?;
    git(&t, 1, &["commit", "-qm", "Begin"])?;
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    app.switch_to_worktree();
    let size = [1100, 900];
    let out = settled(&mut app, &ctx, size, 20.);
    let at = texts(&out)
        .rfind(|s| s.galley.text() == "Switch to worktree")
        .map(|s| s.pos);
    if let Some(at) = at {
        click(&mut app, &ctx, size, at + egui::vec2(6., 6.));
        wait_while(&mut app, &ctx, |app| app.trees.busy);
    }
    let hidden = app.desk.session().folders[0].starts_with(model::normalise(&app.store.dir)?);
    assert!(
        !hidden || app.desk.session().loose(),
        "in the app data with no way to keep it"
    );
    Ok(())
}

#[test]
fn an_unused_chat_with_the_same_folder_can_still_change_it() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let t = began(&mut app, &ctx)?;
    std::fs::write(t.join("notes.md"), "Notes")?;
    app.new_chat(&ctx, true);
    assert!(!app.folders_locked(1));
    app.keep_in(&ctx, model::normalise(dir.path())?.join("shop"), true)?;
    moved(&mut app, &ctx);
    assert!(!app.folders_locked(1));
    Ok(())
}

#[test]
fn a_finished_move_does_not_take_the_keyboard_from_another_chat() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let t = began(&mut app, &ctx)?;
    std::fs::write(t.join("notes.md"), "Notes")?;
    ctx.enable_accesskit();
    let base = model::normalise(dir.path())?;
    let (web, shop) = (base.join("web"), base.join("shop"));
    std::fs::create_dir(&web)?;
    std::fs::create_dir(&shop)?;
    std::fs::write(web.join("a.rs"), "let a = 1;\n")?;
    app.keeping = Some(Moving::new(&t, &shop));
    app.new_chat(&ctx, false);
    app.desk.session_mut().folders = vec![web.clone()];
    app.refresh(&ctx, 1);
    wait_while(&mut app, &ctx, |app| app.explorer[&1].loading);
    app.open_file(&ctx, web.join("a.rs"));
    wait_while(&mut app, &ctx, |app| app.explorer[&1].active.is_none());
    let size = [1400, 900];
    let out = settled(&mut app, &ctx, size, 10.);
    let line = texts(&out)
        .find(|s| s.galley.text().contains("let a"))
        .expect("the file")
        .pos;
    click(&mut app, &ctx, size, line + egui::vec2(20., 8.));
    frame(&mut app, &ctx, size, 12., typed("x"));
    assert!(
        app.explorer[&1].docs[0].dirty(),
        "the editor has the keyboard"
    );
    scratch::keep(&t, &shop)?;
    app.tx.send(Message::Kept(t, Ok((shop, Some(vec![])))))?;
    for n in 0..3 {
        frame(&mut app, &ctx, size, 13. + f64::from(n), vec![]);
    }
    frame(&mut app, &ctx, size, 17., typed("y"));
    assert_eq!(app.desk.session().draft.text, "");
    Ok(())
}

#[test]
fn a_chat_goes_on_in_its_new_folder_when_an_old_copy_has_to_stay() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let temporary = began(&mut app, &ctx)?;
    let shop = model::normalise(dir.path())?.join("shop");
    std::fs::create_dir(&shop)?;
    app.keeping = Some(Moving::new(&temporary, &shop));
    let left = ["a", "b", "c", "d"].map(Into::into).to_vec();
    app.kept(&ctx, &temporary, Ok((shop.clone(), Some(left))));
    let s = app.desk.session();
    assert_eq!(s.folders, [shop]);
    let place = format!("stay in {}: a, b, c and 1 more.", temporary.display());
    assert!(app.notice.starts_with("The files are in shop now.") && app.notice.ends_with(&place));
    assert!(s.history.last().unwrap().body.ends_with(&place));
    Ok(())
}

#[test]
fn a_chat_says_so_when_nobody_could_look_for_old_copies() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let temporary = began(&mut app, &ctx)?;
    let shop = model::normalise(dir.path())?.join("shop");
    std::fs::create_dir(&shop)?;
    app.keeping = Some(Moving::new(&temporary, &shop));
    app.kept(&ctx, &temporary, Ok((shop.clone(), None)));
    let s = app.desk.session();
    assert_eq!(s.folders, [shop]);
    let told = format!("could not look into {}", temporary.display());
    assert!(app.notice.contains(&told), "{}", app.notice);
    assert!(s.history.last().unwrap().body.contains(&told));
    Ok(())
}

#[test]
fn closing_waits_until_the_files_have_moved() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let temporary = began(&mut app, &ctx)?;
    std::fs::write(temporary.join("notes.md"), "Notes")?;
    app.save_now();
    let shop = model::normalise(dir.path())?.join("shop");
    app.keep_in(&ctx, shop.clone(), true)?;
    // `keeping` is set until the message of the worker is read.
    assert!(app.keeping.is_some() && !app.ready_to_exit());
    Ok(())
}

#[test]
fn keeping_the_files_in_a_folder_the_chat_has_leaves_it_usable() -> Result<()> {
    for inside in [false, true] {
        let (_f, dir, mut app, ctx) = stand_in()?;
        let temporary = began(&mut app, &ctx)?;
        std::fs::write(temporary.join("notes.md"), "Notes")?;
        let b = model::normalise(dir.path())?.join("project-b");
        std::fs::create_dir(&b)?;
        app.new_chat(&ctx, true);
        app.add_folders(vec![b.clone()], &ctx);
        assert_eq!(app.desk.session().folders, [temporary, b.clone()]);
        let quiet = |app: &App| app.jobs.is_empty() && app.background_jobs.is_empty();
        send(&mut app, &ctx, Provider::Claude, "Hello")?;
        until(&mut app, &ctx, |app| {
            quiet(app) && app.desk.sessions[1].queue.is_empty()
        });
        let to = if inside { b.join("shop") } else { b.clone() };
        let result = app.keep_in(&ctx, to.clone(), inside);
        if inside {
            let error = result.unwrap_err().to_string();
            assert!(error.contains("outside"), "{error}");
            assert!(!to.exists());
            assert!(app.desk.session().loose());
        } else {
            result?;
            moved(&mut app, &ctx);
            assert_eq!(app.desk.session().folders, std::slice::from_ref(&b));
            assert_eq!(std::fs::read_to_string(b.join("notes.md"))?, "Notes");
        }
        send(&mut app, &ctx, Provider::Claude, "Go on")?;
        until(&mut app, &ctx, quiet);
        let last = app.desk.session().history.last().unwrap();
        assert!(!last.failed, "{}", last.body);
    }
    Ok(())
}

#[test]
fn a_follow_up_after_the_move_reaches_the_running_process() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let temporary = began(&mut app, &ctx)?;
    std::fs::write(temporary.join("notes.md"), "Notes")?;
    app.keep_in(&ctx, model::normalise(dir.path())?.join("shop"), true)?;
    moved(&mut app, &ctx);
    send(&mut app, &ctx, Provider::Claude, "bg-reuse")?;
    until(&mut app, &ctx, |app| app.jobs.is_empty());
    send(&mut app, &ctx, Provider::Claude, "Follow up now.")?;
    let end = Instant::now() + Duration::from_secs(4);
    while Instant::now() < end && !idle(&app) {
        app.dispatch(&ctx);
        thread::sleep(Duration::from_millis(5));
    }
    let done = idle(&app);
    app.background_jobs.values().for_each(|j| j.stop());
    assert!(done, "the follow-up still waits");
    Ok(())
}

#[test]
fn pictures_from_before_the_move_still_show() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let logo = began(&mut app, &ctx)?.join("logo.png");
    std::fs::copy("assets/initd.iconset/icon_32x32.png", &logo)?;
    let s = app.desk.session_mut();
    let mut ask = Entry::output("You  ·  Claude", "Look at `logo.png`");
    ask.input = true;
    ask.files.push(logo.clone());
    let mut reply = Entry::output("Claude", "Here is the logo.");
    reply.files.push(logo);
    s.history.extend([ask, reply]);
    app.keep_in(&ctx, model::normalise(dir.path())?.join("shop"), true)?;
    moved(&mut app, &ctx);
    let end = Instant::now() + Duration::from_secs(20);
    let mut out = settled(&mut app, &ctx, SIZE, ctx.input(|i| i.time) + 0.1);
    while shows(&out, "Loading…") && Instant::now() < end {
        app.messages(&ctx);
        out = render(&mut app, &ctx, SIZE, ctx.input(|i| i.time) + 0.1);
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(count(&out, "Unavailable"), 0);
    app.show_stack(&ctx, stacks::Kind::Files);
    let out = settled(&mut app, &ctx, SIZE, ctx.input(|i| i.time) + 0.5);
    assert!(!shows(&out, "Preview unavailable"));
    Ok(())
}

#[test]
fn a_reply_from_before_the_move_can_be_undone() -> Result<()> {
    use crate::workspace::turns;
    let (_f, dir, mut app, ctx) = stand_in()?;
    app.desk.session_mut().folders.clear();
    for script in [
        "sh git init -q . && echo a > old.txt && git add . && git -c user.name=a -c user.email=a@b.c commit -qm x",
        "sh echo b >> old.txt; echo n > new.txt",
    ] {
        send(&mut app, &ctx, Provider::Claude, script)?;
        until(&mut app, &ctx, idle);
    }
    let id = app
        .desk
        .session()
        .history
        .last()
        .unwrap()
        .changes
        .clone()
        .context("changes")?
        .id;
    assert_eq!(
        turns::restore(&app.changes_dir(), &id, false, &[], None)?
            .done
            .len(),
        2
    );
    app.keep_in(&ctx, model::normalise(dir.path())?.join("shop"), true)?;
    moved(&mut app, &ctx);
    // Now 0 done, 2 left: "Its folder was moved or removed."
    assert_eq!(
        turns::restore(&app.changes_dir(), &id, false, &[], None)?
            .done
            .len(),
        2
    );
    Ok(())
}

#[test]
fn commands_and_templates_follow_kept_files() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let t = began(&mut app, &ctx)?;
    std::fs::write(t.join("notes.md"), "Notes")?;
    app.desk.commands.push(crate::store::ProjectCommand {
        folder: t.clone(),
        command: "npm run dev".into(),
        ..Default::default()
    });
    app.desk
        .session_templates
        .push(crate::store::SessionTemplate {
            name: "Shop".into(),
            folders: vec![t.clone()],
            ..Default::default()
        });
    let shop = model::normalise(dir.path())?.join("shop");
    app.keep_in(&ctx, shop.clone(), true)?;
    moved(&mut app, &ctx);
    #[cfg(target_os = "macos")]
    assert_eq!(app.project_commands().len(), 1);
    // Read the snapshot from the move without another save in Drop.
    app.ready_to_close = true;
    let desk = saved(app)?;
    assert_eq!(desk.commands[0].folder, shop);
    assert_eq!(desk.session_templates[0].folders, [shop]);
    Ok(())
}

#[test]
fn clear_after_a_move_keeps_the_old_text_back() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let t = began(&mut app, &ctx)?;
    std::fs::write(t.join("notes.md"), "Notes")?;
    app.keep_in(&ctx, model::normalise(dir.path())?.join("shop"), true)?;
    moved(&mut app, &ctx);
    app.desk.session_mut().draft.text = "/clear".into();
    app.submit(&ctx, false)?;
    app.dispatch(&ctx);
    until(&mut app, &ctx, idle);
    let s = app.desk.session();
    let group = s.chat_draft(&app.desk.chat_order(s)).carried;
    assert!(group.is_none(), "{group:?}");
    Ok(())
}

#[test]
fn a_command_after_the_move_stays_a_command() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let temporary = began(&mut app, &ctx)?;
    std::fs::write(temporary.join("notes.md"), "Notes")?;
    app.keep_in(&ctx, model::normalise(dir.path())?.join("shop"), true)?;
    moved(&mut app, &ctx);
    app.desk.session_mut().draft.text = "/review the cart".into();
    let s = app.desk.session();
    let order = app.desk.chat_order(s);
    let task = Pending {
        draft: s.chat_draft(&order),
        order,
    };
    assert_eq!(task.for_provider(Provider::Claude).text, "/review the cart");
    Ok(())
}

#[test]
fn only_the_first_waiting_message_carries_the_old_text() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let temporary = began(&mut app, &ctx)?;
    std::fs::write(temporary.join("notes.md"), "Notes")?;
    app.keep_in(&ctx, model::normalise(dir.path())?.join("shop"), true)?;
    moved(&mut app, &ctx);
    for text in ["First", "Second"] {
        app.desk.session_mut().draft.text = text.into();
        app.submit(&ctx, true)?;
    }
    let s = app.desk.session_mut();
    s.release();
    let first = s.take_turn().context("First")?;
    assert!(first.draft.carried.is_some());
    // Its conversation has begun.
    s.threads[0].id = Some("claude-thread".into());
    s.threads[0].before = 0;
    s.finish(true);
    let second = s.take_turn().context("Second")?;
    assert!(second.draft.carried.is_none());
    Ok(())
}
#[test]
fn a_temporary_repository_makes_no_worktrees() -> Result<()> {
    use super::commits::git;
    let (_f, dir, mut app, ctx) = stand_in()?;
    let t = began(&mut app, &ctx)?;
    std::fs::write(t.join("notes.md"), "Notes")?;
    git(&t, 1, &["init", "-q", "-b", "main"])?;
    git(&t, 1, &["add", "."])?;
    git(&t, 1, &["commit", "-qm", "Begin"])?;
    let error = workspace::trees::Tree::create(&app.store.dir, &t, "task").unwrap_err();
    assert!(error.to_string().contains("folder of your own"), "{error}");
    // One that an earlier version made.
    let old = serde_json::json!({"source": t, "path": t.with_file_name("temporary-initd"),
        "branch": "initd/task", "target": "main", "id": "0"});
    app.trees.owned.push(serde_json::from_value(old)?);
    let shop = model::normalise(dir.path())?.join("shop");
    assert!(app.keep_in(&ctx, shop.clone(), true).is_err());
    assert!(!shop.exists() && t.join("notes.md").is_file());
    Ok(())
}

#[test]
fn nothing_is_saved_into_a_folder_that_is_on_its_way() -> Result<()> {
    let (_f, _dir, mut app, ctx) = stand_in()?;
    let notes = began(&mut app, &ctx)?.join("notes.md");
    std::fs::write(&notes, "Notes")?;
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    app.open_file(&ctx, notes.clone());
    wait_while(&mut app, &ctx, |app| app.explorer[&0].docs.is_empty());
    settled(&mut app, &ctx, SIZE, 1.);
    app.explorer.get_mut(&0).unwrap().docs[0].edit(|s| s.push_str(" more"));
    let save = |app: &mut App, time| {
        let press = vec![key_with(Key::S, true, command())];
        frame_at_scale(app, &ctx, SIZE, time, press, 1., command());
        wait_while(app, &ctx, |app| !app.explorer[&0].saving.is_empty());
    };
    app.keeping = notes
        .parent()
        .map(|p| Moving::new(p, &p.with_file_name("shop")));
    assert_eq!(app.git_work(&app.desk.session().folders), Some("move"));
    save(&mut app, 2.);
    assert!(app.notice.contains("Your text stays"), "{}", app.notice);
    assert_eq!(std::fs::read_to_string(&notes)?, "Notes");
    app.keeping = None;
    save(&mut app, 3.);
    assert_eq!(std::fs::read_to_string(&notes)?, "Notes more");
    Ok(())
}

fn git_turns(app: &mut App, ctx: &Context) -> Result<PathBuf> {
    app.desk.session_mut().folders.clear();
    for script in [
        "sh git init -q . && echo a > old.txt && git add . && git -c user.name=a -c user.email=a@b.c commit -qm x",
        "sh echo b >> old.txt",
    ] {
        send(app, ctx, Provider::Claude, script)?;
        until(app, ctx, idle);
    }
    app.refresh(ctx, 0);
    wait_while(app, ctx, |app| app.explorer[&0].loading);
    Ok(app.desk.session().folders[0].clone())
}

#[test]
fn comments_on_a_reply_follow_kept_files() -> Result<()> {
    use super::commit_files::now;
    use super::commits::{SIZE, wait_for};
    let (_f, dir, mut app, ctx) = stand_in()?;
    ctx.enable_accesskit();
    git_turns(&mut app, &ctx)?;
    let id = app
        .desk
        .session()
        .history
        .last()
        .unwrap()
        .changes
        .clone()
        .unwrap()
        .id;
    app.show_reply(&ctx, &id);
    wait_for(&mut app, &ctx, "+b");
    super::diff_comments::comment(&mut app, &ctx, "+b", "Why b?");
    assert!(mentions(&now(&mut app, &ctx, SIZE), "Send 1 comment"));
    app.dialog = Dialog::None;
    app.past = None;
    now(&mut app, &ctx, SIZE);
    app.keep_in(&ctx, model::normalise(dir.path())?.join("shop"), true)?;
    moved(&mut app, &ctx);
    app.show_reply(&ctx, &id);
    wait_for(&mut app, &ctx, "+b");
    let out = now(&mut app, &ctx, SIZE);
    assert!(mentions(&out, "Send 1 comment") && mentions(&out, "Why b?"));
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn no_command_starts_in_a_folder_that_is_on_its_way() -> Result<()> {
    use super::commit_files::{now, press};
    let (_f, _dir, mut app, ctx) = stand_in()?;
    ctx.enable_accesskit();
    let t = began(&mut app, &ctx)?;
    std::fs::write(t.join("notes.md"), "Notes")?;
    app.desk.commands.push(crate::store::ProjectCommand {
        folder: t.clone(),
        command: "echo late > late.txt".into(),
        name: "Late".into(),
        ..Default::default()
    });
    app.keeping = Some(Moving::new(&t, &t.with_file_name("shop")));
    app.dock.launch(dock::Launch::New);
    now(&mut app, &ctx, [1400, 900]);
    press(&mut app, &ctx, [1400, 900], "Late · echo late > late.txt");
    assert!(app.notice.contains("have moved"), "{}", app.notice);
    assert!(!app.dock.has_shell() && !t.join("late.txt").exists());
    app.keeping = None;
    press(&mut app, &ctx, [1400, 900], "Late · echo late > late.txt");
    assert!(app.dock.has_shell());
    wait_while(&mut app, &ctx, |_| !t.join("late.txt").exists());
    Ok(())
}

#[test]
fn project_rules_follow_kept_files() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let t = began(&mut app, &ctx)?;
    std::fs::write(t.join("notes.md"), "Notes")?;
    app.desk.skills.enabled = true;
    let shared = &mut app.desk.skills.project_mut(std::slice::from_ref(&t)).shared;
    shared.propose("Use tabs".into(), "You", "");
    shared.accept();
    app.keep_in(&ctx, model::normalise(dir.path())?.join("shop"), true)?;
    moved(&mut app, &ctx);
    let p = app.desk.skills.project(&app.desk.session().folders);
    assert_eq!(p.map(|p| p.shared.text.as_str()), Some("Use tabs"));
    Ok(())
}

#[test]
fn a_commit_message_follows_kept_files() -> Result<()> {
    use super::commit_files::{now, write};
    use super::commits::{SIZE, wait_for};
    let (_f, dir, mut app, ctx) = stand_in()?;
    ctx.enable_accesskit();
    let t = git_turns(&mut app, &ctx)?;
    app.commit_file(&t.join("old.txt"));
    wait_for(&mut app, &ctx, "+b");
    write(&mut app, &ctx, SIZE, "Add b to old");
    assert!(mentions(&now(&mut app, &ctx, SIZE), "Add b to old"));
    app.dialog = Dialog::None;
    app.review = None;
    now(&mut app, &ctx, SIZE);
    let shop = model::normalise(dir.path())?.join("shop");
    app.keep_in(&ctx, shop.clone(), true)?;
    moved(&mut app, &ctx);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    app.review_file(&shop.join("old.txt"));
    wait_for(&mut app, &ctx, "+b");
    assert!(mentions(&now(&mut app, &ctx, SIZE), "Add b to old"));
    Ok(())
}

#[test]
fn back_leads_to_kept_files() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    ctx.enable_accesskit();
    let t = began(&mut app, &ctx)?;
    let names = ["a.rs", "b.rs", "c.rs"];
    for n in names {
        std::fs::write(t.join(n), "let a = 1;\n")?;
    }
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    for n in names {
        let path = t.join(n);
        app.open_file(&ctx, path.clone());
        wait_while(&mut app, &ctx, |app| {
            let ex = &app.explorer[&0];
            ex.active.is_none_or(|i| ex.docs[i].path != path)
        });
        settled(&mut app, &ctx, SIZE, ctx.input(|i| i.time) + 1.);
    }
    app.keep_in(&ctx, model::normalise(dir.path())?.join("shop"), true)?;
    moved(&mut app, &ctx);
    app.travel(&ctx, true);
    let ex = &app.explorer[&0];
    assert_eq!(file_name(&ex.docs[ex.active.unwrap()].path), "b.rs");
    Ok(())
}

#[test]
fn a_closed_file_opens_again_after_the_move() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let t = began(&mut app, &ctx)?;
    std::fs::write(t.join("a.rs"), "let a = 1;\n")?;
    app.remember_closed(0, Some(t.join("a.rs")));
    let shop = model::normalise(dir.path())?.join("shop");
    app.keep_in(&ctx, shop.clone(), true)?;
    moved(&mut app, &ctx);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    let m = egui::Modifiers {
        command: true,
        mac_cmd: true,
        shift: true,
        ..Default::default()
    };
    frame_at_scale(
        &mut app,
        &ctx,
        SIZE,
        5.,
        vec![key_with(Key::T, true, m)],
        1.,
        m,
    );
    for n in 0..100 {
        frame(&mut app, &ctx, SIZE, 6. + f64::from(n), vec![]);
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(app.explorer[&0].docs.len(), 1);
    assert_eq!(app.explorer[&0].docs[0].path, shop.join("a.rs"));
    Ok(())
}

fn kept_chat() -> Result<(
    crate::engine::tests::Fixture,
    tempfile::TempDir,
    App,
    Context,
)> {
    let (f, dir, mut app, ctx) = stand_in()?;
    let t = began(&mut app, &ctx)?;
    std::fs::write(t.join("notes.md"), "Notes")?;
    app.keep_in(&ctx, model::normalise(dir.path())?.join("shop"), true)?;
    moved(&mut app, &ctx);
    Ok((f, dir, app, ctx))
}

#[test]
fn the_old_text_comes_once_after_a_command() -> Result<()> {
    let (_f, _dir, mut app, ctx) = kept_chat()?;
    send(&mut app, &ctx, Provider::Claude, "/review the cart")?;
    until(&mut app, &ctx, idle);
    let carried = |app: &App| {
        let s = app.desk.session();
        let mut d = s.draft.clone();
        d.text = "Now do the second point from before".into();
        s.addressed_draft(d, &app.desk.chat_order(s)).carried
    };
    assert!(carried(&app).is_some());
    send(&mut app, &ctx, Provider::Claude, "Go on")?;
    until(&mut app, &ctx, idle);
    assert!(carried(&app).is_none());
    Ok(())
}

#[test]
fn a_path_at_the_start_is_a_message() -> Result<()> {
    let (_f, _dir, app, _ctx) = kept_chat()?;
    let s = app.desk.session();
    let order = app.desk.chat_order(s);
    let text = "/Users/me/shop/cart.rs still has the bug";
    assert_eq!(model::command(text, order.route), model::Command::Prompt);
    assert!(s.carried(&order, text).is_some());
    Ok(())
}

#[test]
fn only_the_reply_that_ended_lights_up() -> Result<()> {
    let (_f, _dir, mut app, ctx) = stand_in()?;
    std::fs::write(app.desk.session().folders[0].join("app.txt"), "one")?;
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    send(&mut app, &ctx, Provider::Claude, "tools")?; // writes app.txt
    until(&mut app, &ctx, idle);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    let s = app.desk.session();
    let file = s.folders[0].join(&s.history.last().unwrap().files[0]);
    assert!(app.explorer[&0].flash.light(&ctx, &file, false) > 0.);
    let t = ctx.input(|i| i.time);
    render(&mut app, &ctx, SIZE, t + 10.);
    assert_eq!(app.explorer[&0].flash.light(&ctx, &file, false), 0.);
    send(&mut app, &ctx, Provider::Claude, "What does it do?")?;
    until(&mut app, &ctx, idle);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    assert_eq!(app.explorer[&0].flash.light(&ctx, &file, false), 0.);
    Ok(())
}

#[test]
fn file_links_name_the_file_after_a_move() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let t = began(&mut app, &ctx)?;
    std::fs::create_dir_all(t.join("src"))?;
    std::fs::write(t.join("src/cart.rs"), "a\nb\nc\n")?;
    let mut reply = Entry::output("Claude", "Fixed.");
    reply.locations.push(crate::locations::Location {
        path: t.join("src/cart.rs"),
        line: 2,
        column: 1,
    });
    app.desk.session_mut().history.push(reply);
    let out = settled(&mut app, &ctx, SIZE, 1.);
    let at = texts(&out)
        .find(|s| s.galley.text().starts_with("File links"))
        .unwrap()
        .pos;
    click(&mut app, &ctx, SIZE, at + egui::vec2(6., 6.));
    app.keep_in(&ctx, model::normalise(dir.path())?.join("shop"), true)?;
    moved(&mut app, &ctx);
    let now = ctx.input(|i| i.time);
    let out = settled(&mut app, &ctx, SIZE, now + 1.);
    assert!(texts(&out).any(|s| s.galley.text() == "src/cart.rs"));
    Ok(())
}

#[test]
fn a_check_after_a_move_has_the_text_once() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let t = began(&mut app, &ctx)?;
    std::fs::write(t.join("notes.md"), "Notes")?;
    send(&mut app, &ctx, Provider::Codex, "And you?")?;
    until(&mut app, &ctx, idle);
    app.keep_in(&ctx, model::normalise(dir.path())?.join("shop"), true)?;
    moved(&mut app, &ctx);
    let s = app.desk.session();
    let make = |text: &str, p| {
        let order = app.desk.order_on(s, Route::Single(p));
        let draft = model::Draft {
            text: text.into(),
            ..Default::default()
        };
        Pending {
            draft: s.addressed_draft(draft, &order),
            order,
        }
    };
    let first = make("Fix it", Provider::Claude);
    let mut check = make("Check it", Provider::Codex);
    check.draft.check = true;
    let s = app.desk.session_mut();
    s.push_checked(first, check, true)?;
    s.take_turn().context("first")?;
    s.threads[0].id = Some("claude-thread".into());
    s.history.push(Entry::output("Claude", "Fixed."));
    s.finish(true);
    let check = s.take_turn().context("check")?;
    let text = check.for_provider(Provider::Codex).text;
    assert_eq!(
        text.matches("Claude · Plan a small shop").count(),
        1,
        "{text}"
    );
    Ok(())
}

#[test]
fn a_file_that_a_shell_command_changed_again_lights_up() -> Result<()> {
    use super::commits::git;
    let (_f, _dir, mut app, ctx) = stand_in()?;
    let root = app.desk.session().folders[0].clone();
    let file = root.join("cart.rs");
    std::fs::write(&file, "one\n")?;
    git(&root, 1, &["init", "-q", "-b", "main"])?;
    git(&root, 1, &["add", "."])?;
    git(&root, 1, &["commit", "-qm", "Begin"])?;
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    for text in ["sh echo two >> cart.rs", "sh echo three >> cart.rs"] {
        let t = ctx.input(|i| i.time);
        render(&mut app, &ctx, SIZE, t + 10.);
        send(&mut app, &ctx, Provider::Claude, text)?;
        until(&mut app, &ctx, idle);
        wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
        assert!(
            app.explorer[&0].flash.light(&ctx, &file, false) > 0.,
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn files_kept_in_a_folder_of_the_chat_are_indexed_once() -> Result<()> {
    let (_f, dir, mut app, ctx) = stand_in()?;
    let temporary = began(&mut app, &ctx)?;
    std::fs::write(temporary.join("notes.md"), "Notes")?;
    let b = model::normalise(dir.path())?.join("project-b");
    std::fs::create_dir_all(b.join("src"))?;
    std::fs::write(b.join("src/cart.rs"), "let duty = 1;\n")?;
    app.new_chat(&ctx, true);
    app.add_folders(vec![b.clone()], &ctx);
    wait_while(&mut app, &ctx, |app| app.explorer[&1].loading);
    app.keep_in(&ctx, b.clone(), false)?;
    moved(&mut app, &ctx);
    wait_while(&mut app, &ctx, |app| app.explorer[&1].loading);
    assert_eq!(app.desk.session().folders, std::slice::from_ref(&b));
    app.find_in_files();
    let mut t = ctx.input(|i| i.time) + 1.;
    render(&mut app, &ctx, SIZE, t);
    frame(&mut app, &ctx, SIZE, t + 0.1, typed("duty"));
    let end = Instant::now() + Duration::from_secs(5);
    let mut out = render(&mut app, &ctx, SIZE, t + 0.2);
    while Instant::now() < end && mentions(&out, "Searching") {
        thread::sleep(Duration::from_millis(20));
        t += 0.05;
        out = render(&mut app, &ctx, SIZE, t + 0.2);
    }
    assert!(!mentions(&out, "Searching"));
    assert_eq!(app.explorer[&1].workspace.roots, app.desk.session().folders);
    assert_eq!(
        app.session_file(PathBuf::from("cart.rs"))?,
        b.join("src/cart.rs")
    );
    Ok(())
}

#[test]
fn long_replies_and_more_commands_leave_room_for_the_old_text() -> Result<()> {
    let mut bad = vec![];
    for (name, commands, long) in [
        ("short", vec!["/review the cart"], 0),
        ("long", vec!["/review the cart"], 7000),
        ("two", vec!["/review the cart", "/fix the first one"], 0),
        (
            "two medium",
            vec!["/review the cart", "/fix the first one"],
            2500,
        ),
    ] {
        let (_f, _dir, mut app, ctx) = kept_chat()?;
        for c in &commands {
            send(&mut app, &ctx, Provider::Claude, c)?;
            until(&mut app, &ctx, idle);
            if long > 0 {
                let e = app.desk.session_mut().history.last_mut().unwrap();
                assert_eq!(e.author, "Claude");
                e.body = "Finding in the cart. ".repeat(long / 21 + 1);
            }
        }
        let s = app.desk.session();
        let order = app.desk.chat_order(s);
        let mut d = s.draft.clone();
        d.text = "Now do the second point from before".into();
        let draft = s.addressed_draft(d, &order);
        let sent = Pending { draft, order }.for_provider(Provider::Claude).text;
        if !sent.contains("Plan a small shop") {
            bad.push(name);
        }
        send(
            &mut app,
            &ctx,
            Provider::Claude,
            "Now do the second point from before",
        )?;
        until(&mut app, &ctx, idle);
        assert_eq!(app.desk.session().threads[0].before, 0);
    }
    assert!(bad.is_empty(), "no old text after: {bad:?}");
    Ok(())
}

/// What was said before the move is known after it, with the real CLIs.
#[test]
#[ignore = "Uses two real turns of the CLI in INITD_LIVE_CHAT and a signed-in subscription"]
fn signed_in_chat_goes_on_in_its_new_folder() -> Result<()> {
    let cli = std::env::var("INITD_LIVE_CHAT").context("Set INITD_LIVE_CHAT to opt in")?;
    let p = BOTH.into_iter().find(|p| p.cli() == cli);
    let p = p.context("No such CLI")?;
    let (dir, mut app, ctx) = app()?;
    live_chat::setup(&mut app, p)?;
    let code = uuid::Uuid::new_v4().simple().to_string()[..10].to_owned();
    let first = format!("Remember the code {code}. Reply only with OK. Do not use any tools.");
    send(&mut app, &ctx, p, &first)?;
    until(&mut app, &ctx, idle);
    let last = |app: &App| app.desk.session().history.last().unwrap().body.clone();
    println!("{} · {}", p.name(), last(&app));
    std::fs::write(app.desk.session().folders[0].join("notes.md"), "Notes")?;
    let shop = model::normalise(dir.path())?.join("shop");
    app.keep_in(&ctx, shop.clone(), true)?;
    moved(&mut app, &ctx);
    assert_eq!(app.desk.session().folders, std::slice::from_ref(&shop));
    let second = "Reply only with the code from my earlier message. Do not use any tools.";
    send(&mut app, &ctx, p, second)?;
    until(&mut app, &ctx, idle);
    println!("{} · {}", p.name(), last(&app));
    assert!(last(&app).contains(&code), "{}", last(&app));
    Ok(())
}

pub(super) fn shots(
    ctx: &Context,
    draw: &mut impl FnMut(&mut App, &str, [u32; 2]) -> Result<()>,
) -> Result<()> {
    let (_f, _dir, mut app, _) = stand_in()?;
    app.desk.session_mut().folders.clear();
    app.desk.session_mut().draft.text = "Plan a small shop".into();
    draw(&mut app, "loose-start", SIZE)?;
    let temporary = began(&mut app, ctx)?;
    for (name, text) in [
        ("cart.rs", "cart"),
        ("notes.md", "Notes"),
        ("shop.toml", ""),
    ] {
        std::fs::write(temporary.join(name), text)?;
    }
    app.desk.session_mut().history.pop();
    let text = "I made a small shop with a cart, its settings and some notes.";
    app.desk
        .session_mut()
        .history
        .push(Entry::output("Claude", text));
    app.refresh(ctx, 0);
    wait_while(&mut app, ctx, |app| app.explorer[&0].loading);
    draw(&mut app, "loose-files", SIZE)?;
    std::fs::write(temporary.join("total.rs"), "total")?;
    app.refresh(ctx, 0);
    wait_while(&mut app, ctx, |app| app.explorer[&0].loading);
    draw(&mut app, "loose-refresh", SIZE)
}
