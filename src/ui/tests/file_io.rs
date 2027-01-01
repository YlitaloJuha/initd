//! Deliberately deliver real background reads in the wrong order.
use super::*;
use std::fs;

fn reply(app: &App) -> Result<Message> {
    Ok(app.rx.recv_timeout(Duration::from_secs(10))?)
}

/// Intercept just this file read. The rest of the app can still be sending
/// workspace scans and other background replies to its regular channel.
pub(super) fn hold_open(
    app: &mut App,
    ctx: &Context,
    path: PathBuf,
    jump: Option<crate::locations::Location>,
) -> Result<Message> {
    let (tx, rx) = std::sync::mpsc::channel();
    let original = std::mem::replace(&mut app.tx, tx);
    app.open_at(ctx, path, jump);
    app.tx = original;
    Ok(rx.recv_timeout(Duration::from_secs(10))?)
}

#[test]
fn a_slow_open_does_not_take_focus_back_from_the_last_link() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let root = model::normalise(dir.path())?;
    app.desk.session_mut().folders = vec![root.clone()];
    let first = root.join("first.rs");
    let last = root.join("last.rs");
    fs::write(&first, "first")?;
    fs::write(&last, "first\nsecond\nthird")?;
    app.open_file(&ctx, first.clone());
    let slow = reply(&app)?;
    app.open_at(
        &ctx,
        last.clone(),
        Some(crate::locations::Location {
            path: last.clone(),
            line: 3,
            column: 2,
        }),
    );
    app.tx.send(reply(&app)?)?;
    app.tx.send(slow)?;
    app.messages(&ctx);
    let ex = &app.explorer[&0];
    assert_eq!(ex.docs.len(), 2);
    assert!(ex.docs.iter().any(|d| d.path == first));
    assert_eq!(ex.docs[ex.active.unwrap()].path, last);
    let jump = ex.jump.as_ref().unwrap();
    assert_eq!((&jump.path, jump.line, jump.column), (&last, 3, 2));
    assert_eq!(ex.recent_files[0], last);
    Ok(())
}

#[test]
fn asking_for_the_same_file_twice_opens_the_latest_read_in_either_order() -> Result<()> {
    for late in [false, true] {
        let (dir, mut app, ctx) = app()?;
        let root = model::normalise(dir.path())?;
        app.desk.session_mut().folders = vec![root.clone()];
        let file = root.join("file.rs");
        fs::write(&file, "old")?;
        app.open_file(&ctx, file.clone());
        let first = reply(&app)?;
        fs::write(&file, "new")?;
        app.open_file(&ctx, file.clone());
        let last = reply(&app)?;
        let mut reads = [first, last];
        if late {
            reads.reverse();
        }
        for read in reads {
            app.tx.send(read)?;
        }
        app.messages(&ctx);
        let ex = &app.explorer[&0];
        assert_eq!(ex.docs.len(), 1);
        assert_eq!(ex.docs[ex.active.unwrap()].text(), "new");
        assert_eq!(ex.recent_files, [file]);
    }
    Ok(())
}

#[test]
fn a_missing_second_file_does_not_leave_the_first_tab_inaccessible() -> Result<()> {
    for late in [false, true] {
        let (dir, mut app, ctx) = app()?;
        let root = model::normalise(dir.path())?;
        app.desk.session_mut().folders = vec![root.clone()];
        let file = root.join("file.rs");
        fs::write(&file, "valid")?;
        app.hide_editor = true;
        app.open_file(&ctx, file.clone());
        let first = reply(&app)?;
        app.open_file(&ctx, root.join("missing.rs"));
        let last = reply(&app)?;
        let mut reads = [first, last];
        if late {
            reads.reverse();
        }
        for read in reads {
            app.tx.send(read)?;
        }
        app.messages(&ctx);
        let ex = &app.explorer[&0];
        assert_eq!(ex.docs.len(), 1);
        assert_eq!(ex.active, Some(0));
        assert_eq!(ex.docs[0].path, file);
        assert!(!app.hide_editor);
        assert!(app.notice.contains("missing.rs"), "{}", app.notice);
    }
    Ok(())
}

#[test]
fn a_late_open_cannot_reopen_a_closed_tab_or_redirect_another_tab() -> Result<()> {
    let (_dir, mut app, ctx) = find::opened(&[("a.rs", "one\ntwo"), ("b.rs", "alpha\nbeta")])?;
    let path = app.explorer[&0].docs[0].path.clone();
    let jump = crate::locations::Location {
        path: path.clone(),
        line: 2,
        column: 3,
    };
    let slow = hold_open(&mut app, &ctx, path.clone(), Some(jump))?;
    app.explorer.get_mut(&0).unwrap().select_tab(&ctx, 0, 1);
    app.tx.send(slow)?;
    app.messages(&ctx);
    assert_eq!(app.explorer[&0].active, Some(1));
    assert!(app.explorer[&0].jump.is_none());

    app.explorer.get_mut(&0).unwrap().select_tab(&ctx, 0, 0);
    let slow = hold_open(&mut app, &ctx, path.clone(), None)?;
    find::send(&mut app, &ctx, vec![key_with(Key::W, true, command())]);
    assert_eq!(app.explorer[&0].docs.len(), 1);
    app.tx.send(slow)?;
    app.messages(&ctx);
    assert_eq!(app.explorer[&0].docs.len(), 1);
    assert_ne!(app.explorer[&0].docs[0].path, path);
    Ok(())
}

#[test]
fn typing_during_a_refresh_keeps_the_edit_and_reports_a_real_conflict() -> Result<()> {
    let (_dir, mut app, ctx) = find::opened(&[("a.rs", "first")])?;
    let path = app.explorer[&0].docs[0].path.clone();
    fs::write(&path, "from disk")?;
    app.refresh_documents(&ctx, 0);
    let slow = reply(&app)?;
    app.explorer.get_mut(&0).unwrap().docs[0].edit(|text| text.push('!'));
    app.tx.send(slow)?;
    app.messages(&ctx);
    let ex = &app.explorer[&0];
    assert_eq!(ex.docs[0].text(), "first!");
    assert!(ex.docs[0].dirty() && ex.stale.contains(&path));
    assert_eq!(fs::read_to_string(path)?, "from disk");
    Ok(())
}

#[test]
fn a_read_started_before_a_tab_reopened_cannot_replace_the_newer_text() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let root = model::normalise(dir.path())?;
    app.desk.session_mut().folders = vec![root.clone()];
    let file = root.join("main.rs");
    fs::write(&file, "old revision")?;
    app.open_file(&ctx, file.clone());
    app.tx.send(reply(&app)?)?;
    app.messages(&ctx);
    app.refresh_documents(&ctx, 0);
    let slow = reply(&app)?;
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.docs.clear();
    ex.active = None;
    fs::write(&file, "new revision")?;
    app.open_file(&ctx, file.clone());
    app.tx.send(reply(&app)?)?;
    app.tx.send(slow)?;
    app.messages(&ctx);
    let ex = &app.explorer[&0];
    assert_eq!(ex.docs[0].text(), "new revision");
    assert!(!ex.stale.contains(&file));
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_refresh_never_retargets_a_tab_to_a_different_file() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let root = model::normalise(dir.path())?;
    app.desk.session_mut().folders = vec![root.clone()];
    let file = root.join("a");
    let other = root.join("b");
    fs::write(&file, "original")?;
    fs::write(&other, "different file")?;
    app.open_file(&ctx, file.clone());
    app.tx.send(reply(&app)?)?;
    app.messages(&ctx);
    fs::remove_file(&file)?;
    std::os::unix::fs::symlink(&other, &file)?;
    app.refresh_documents(&ctx, 0);
    app.tx.send(reply(&app)?)?;
    app.messages(&ctx);
    let ex = app.explorer.get_mut(&0).unwrap();
    assert_eq!(ex.docs[0].path, file);
    assert_eq!(ex.docs[0].text(), "original");
    assert!(ex.stale.contains(&file));
    ex.docs[0].edit(|text| text.push('!'));
    assert!(ex.docs[0].save().is_err());
    assert_eq!(fs::read_to_string(other)?, "different file");
    Ok(())
}
