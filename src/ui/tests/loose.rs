//! Chats that start without a folder, and how their files get one.
use super::background::{idle, send, stand_in, until};
use super::*;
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
fn a_message_that_cannot_be_sent_leaves_no_folder_behind() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.desk.session_mut().draft.text = "Hello".into();
    assert!(app.submit(&ctx, false).is_err());
    let s = app.desk.session();
    assert!(s.folders.is_empty() && s.draft.text == "Hello");
    let left = std::fs::read_dir(app.store.dir.join("initd-scratch"))?;
    assert_eq!(left.count(), 0);
    Ok(())
}

#[test]
fn a_failed_move_does_not_remove_an_existing_empty_folder() -> Result<()> {
    let (_f, _dir, mut app, ctx) = stand_in()?;
    let temporary = began(&mut app, &ctx)?;
    let inside = temporary.join("existing");
    std::fs::create_dir(&inside)?;
    let reason = app.keep_in(&ctx, inside.clone(), true).unwrap_err();
    assert!(reason.to_string().contains("outside"), "{reason}");
    assert!(inside.is_dir());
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
    app.keeping = Some(t.clone());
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
    app.tx.send(Message::Kept(t, Ok(shop)))?;
    for n in 0..3 {
        frame(&mut app, &ctx, size, 13. + f64::from(n), vec![]);
    }
    frame(&mut app, &ctx, size, 17., typed("y"));
    assert_eq!(app.desk.session().draft.text, "");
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
        if app.keep_in(&ctx, to, inside).is_ok() {
            moved(&mut app, &ctx);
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
    app.keep_in(&ctx, model::normalise(dir.path())?.join("shop"), true)?;
    moved(&mut app, &ctx);
    assert_eq!(app.project_commands().len(), 1);
    assert!(model::folders(&app.desk.session_templates[0].folders).is_ok());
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
    app.keeping = notes.parent().map(Path::to_owned);
    assert_eq!(app.git_work(&app.desk.session().folders), Some("move"));
    save(&mut app, 2.);
    assert!(app.notice.contains("Your text stays"), "{}", app.notice);
    assert_eq!(std::fs::read_to_string(&notes)?, "Notes");
    app.keeping = None;
    save(&mut app, 3.);
    assert_eq!(std::fs::read_to_string(&notes)?, "Notes more");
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

#[test]
fn saving_waits_for_the_destination_instead_of_writing_to_the_old_folder() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let from = scratch::create(&app.store.dir)?;
    let path = from.join("draft.txt");
    std::fs::write(&path, "original")?;
    app.desk.session_mut().folders = vec![from.clone()];
    let mut doc = Document::open(path.clone(), &app.desk.session().folders)?;
    doc.edit(|body| body.push_str(" edit"));
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.docs.push(doc);
    ex.active = Some(0);
    app.keeping = Some(from.clone());
    settled(&mut app, &ctx, SIZE, 0.);
    keys::press(&mut app, &ctx, Key::S, command());
    assert!(app.explorer[&0].saving.is_empty());
    assert!(app.explorer[&0].docs[0].dirty());
    assert_eq!(std::fs::read_to_string(&path)?, "original");

    let to = model::normalise(_dir.path())?.join("shop");
    std::fs::create_dir(&to)?;
    scratch::keep(&from, &to)?;
    app.kept(&ctx, &from, Ok(to.clone()));
    keys::press(&mut app, &ctx, Key::S, command());
    wait_while(&mut app, &ctx, |app| !app.explorer[&0].saving.is_empty());
    assert_eq!(
        std::fs::read_to_string(to.join("draft.txt"))?,
        "original edit"
    );
    assert!(!path.exists() && !app.explorer[&0].docs[0].dirty());
    Ok(())
}

#[test]
fn quitting_waits_for_the_move_and_its_new_session_paths() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let temporary = scratch::create(&app.store.dir)?;
    app.desk.session_mut().folders = vec![temporary.clone()];
    app.keeping = Some(temporary.clone());
    let mut input = egui::RawInput::default();
    let root = egui::ViewportId::ROOT;
    input
        .viewports
        .get_mut(&root)
        .unwrap()
        .events
        .push(egui::ViewportEvent::Close);
    let out = ctx.run(input, |ctx| app.render(ctx));
    assert!(
        out.viewport_output[&root]
            .commands
            .contains(&egui::ViewportCommand::CancelClose)
    );
    assert!(app.dialog == Dialog::Closing && !app.ready_to_exit() && !app.ready_to_close);
    app.kept(&ctx, &temporary, Err("Could not move".into()));
    assert!(app.ready_to_exit());
    Ok(())
}
