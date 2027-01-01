//! Moving files from a temporary chat, without starting either provider.
use super::*;
use crate::ui::loose::Moving;
use crate::workspace::loose as scratch;
use std::fs;

const SIZE: [u32; 2] = [1100, 720];

#[test]
fn opening_a_push_waits_until_its_folder_has_moved() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    app.begin_loose()?;
    let from = app.desk.session().folders[0].clone();
    let to = model::normalise(dir.path())?.join("destination");
    app.keeping = Some(Moving::new(&from, &to));
    for repo in [from.join("shop"), to.join("shop")] {
        app.notice.clear();
        app.open_push(&ctx, repo.clone());
        assert!(app.pushing.is_none() && !app.pushes.contains_key(&repo));
        assert!(app.notice.contains("moved"));
    }
    Ok(())
}

#[test]
fn a_commit_at_the_destination_must_finish_before_a_move() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    app.begin_loose()?;
    let from = app.desk.session().folders[0].clone();
    fs::write(from.join("new.txt"), "new")?;
    let to = model::normalise(dir.path())?.join("existing");
    fs::create_dir(&to)?;
    app.drafts.insert(to.clone(), history::Draft::begun());
    let result = app.keep_in(&ctx, to.clone(), false);
    wait_while(&mut app, &ctx, |app| app.keeping.is_some());
    assert!(result.unwrap_err().to_string().contains("commit"));
    assert!(from.join("new.txt").is_file() && !to.join("new.txt").exists());
    app.drafts.remove(&to);
    app.keep_in(&ctx, to.clone(), false)?;
    assert_eq!(app.git_work(std::slice::from_ref(&to)), Some("move"));
    wait_while(&mut app, &ctx, |app| app.keeping.is_some());
    assert_eq!(app.git_work(std::slice::from_ref(&to)), None);
    assert_eq!(fs::read_to_string(to.join("new.txt"))?, "new");
    Ok(())
}

#[test]
fn a_chat_using_a_subfolder_keeps_its_open_file_after_the_move() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    app.begin_loose()?;
    let from = app.desk.session().folders[0].clone();
    let sub = from.join("src");
    fs::create_dir(&sub)?;
    fs::write(sub.join("lib.rs"), "one")?;
    app.new_chat(&ctx, false);
    app.add_folders(vec![sub.clone()], &ctx);
    app.open_file(&ctx, sub.join("lib.rs"));
    wait_while(&mut app, &ctx, |app| app.explorer[&1].docs.is_empty());
    app.activate(&ctx, 0);
    let to = model::normalise(dir.path())?.join("shop");
    app.keep_in(&ctx, to.clone(), true)?;
    let held = app.moving(1);
    wait_while(&mut app, &ctx, |app| app.keeping.is_some());
    let new = to.join("src");
    assert_eq!(app.desk.sessions[1].folders, std::slice::from_ref(&new));
    assert!(held && !app.moving(1));
    let doc = &mut app.explorer.get_mut(&1).unwrap().docs[0];
    assert_eq!(doc.path, new.join("lib.rs"));
    doc.edit(|body| body.push_str(" two"));
    doc.save()?;
    assert_eq!(fs::read_to_string(new.join("lib.rs"))?, "one two");
    assert!(!sub.exists());
    Ok(())
}

#[test]
fn a_message_that_cannot_be_sent_leaves_no_folder_behind() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.desk.session_mut().draft.text = "Hello".into();
    assert!(app.submit(&ctx, false).is_err());
    let s = app.desk.session();
    assert!(s.folders.is_empty() && s.draft.text == "Hello");
    let left = fs::read_dir(app.store.dir.join("initd-scratch"))?;
    assert_eq!(left.count(), 0);
    Ok(())
}

#[test]
fn a_failed_move_does_not_remove_an_existing_empty_folder() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.begin_loose()?;
    let temporary = app.desk.session().folders[0].clone();
    let inside = temporary.join("existing");
    fs::create_dir(&inside)?;
    let reason = app.keep_in(&ctx, inside.clone(), true).unwrap_err();
    assert!(reason.to_string().contains("outside"), "{reason}");
    assert!(inside.is_dir());
    Ok(())
}

#[test]
fn saving_waits_for_the_destination_instead_of_writing_to_the_old_folder() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let from = scratch::create(&app.store.dir)?;
    let path = from.join("draft.txt");
    fs::write(&path, "original")?;
    app.desk.session_mut().folders = vec![from.clone()];
    let mut doc = Document::open(path.clone(), &app.desk.session().folders)?;
    doc.edit(|body| body.push_str(" edit"));
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.docs.push(doc);
    ex.active = Some(0);
    let to = model::normalise(_dir.path())?.join("shop");
    app.keeping = Some(Moving::new(&from, &to));
    settled(&mut app, &ctx, SIZE, 0.);
    keys::press(&mut app, &ctx, Key::S, command());
    assert!(app.explorer[&0].saving.is_empty());
    assert!(app.explorer[&0].docs[0].dirty());
    assert_eq!(fs::read_to_string(&path)?, "original");

    fs::create_dir(&to)?;
    scratch::keep(&from, &to)?;
    app.kept(&ctx, &from, Ok((to.clone(), Some(vec![]))));
    keys::press(&mut app, &ctx, Key::S, command());
    wait_while(&mut app, &ctx, |app| !app.explorer[&0].saving.is_empty());
    assert_eq!(fs::read_to_string(to.join("draft.txt"))?, "original edit");
    assert!(!path.exists() && !app.explorer[&0].docs[0].dirty());
    Ok(())
}

#[test]
fn quitting_waits_for_the_move_and_its_new_session_paths() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let temporary = scratch::create(&app.store.dir)?;
    app.desk.session_mut().folders = vec![temporary.clone()];
    let to = model::normalise(_dir.path())?.join("shop");
    app.keeping = Some(Moving::new(&temporary, &to));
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
