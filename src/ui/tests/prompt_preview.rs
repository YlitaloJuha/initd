use super::*;

#[cfg(unix)]
#[test]
fn preview_matches_the_selected_cli_and_the_queue_keeps_its_snapshot() -> Result<()> {
    use crate::engine::tests::Fixture;

    let f = Fixture::new()?;
    for p in BOTH {
        let (_dir, mut app, ctx) = app()?;
        app.setup.info = f.providers.clone();
        let i = p as usize;
        let other = crate::model::other(p);
        app.desk.freehand_models[i].insert("sample".into());
        app.setup.info[i].models.push(model::Model {
            id: "sample".into(),
            ..Default::default()
        });
        let s = app.desk.session_mut();
        s.folders = vec![f.root.clone()];
        s.order.route = Route::Single(p);
        s.order.profiles[i].model = "sample".into();
        s.order.profiles[i].steering = "Check edge cases.".into();
        s.order.profiles[other as usize].steering = "For another provider.".into();
        s.draft.text = "Add tests.".into();

        let size = [790, 570];
        render(&mut app, &ctx, size, 0.);
        let out = render(&mut app, &ctx, size, 0.1);
        let out = click(&mut app, &ctx, size, label_pos(&out, "Preview prompt"));
        assert!(app.dialog == Dialog::PromptPreview);
        let expected = "Check edge cases.\n\nAdd tests.";
        label_pos(&out, expected);
        label_pos(&out, "FreeHand instructions");
        assert!(!out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("For another provider."))));
        click(&mut app, &ctx, size, label_pos(&out, "Close"));
        assert!(app.jobs.is_empty());

        app.submit(&ctx, true)?;
        app.desk.freehand_models[i].clear();
        let s = app.desk.session_mut();
        s.order.route = Route::Single(other);
        s.order.profiles[i].steering.clear();
        let queued = &s.queue[0];
        assert!(queued.order.profiles[i].freehand);
        assert_eq!(queued.order.route, Route::Single(p));
        s.staged = false;
        background::until(&mut app, &ctx, |app| {
            app.jobs.is_empty() && app.desk.session().queue.is_empty()
        });
        let s = app.desk.session();
        assert_eq!(s.history[0].body, "Add tests.");
        assert_eq!(s.history.last().unwrap().body, expected);
        assert_eq!(s.ledger.records.len(), 1);
        assert_eq!(s.ledger.records[0].provider, p);
        assert!(s.ledger.records[0].freehand);
    }
    Ok(())
}

#[test]
fn prompt_preview_identifies_local_commands() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.desk.session_mut().draft.text = "/clear".into();
    app.dialog = Dialog::PromptPreview;
    let size = [790, 570];
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.2);
    label_pos(
        &out,
        "This is a command. Enter a message to preview the outgoing prompt.",
    );
    assert!(app.jobs.is_empty());
    Ok(())
}

#[cfg(unix)]
#[test]
fn markitdown_only_for_attached_documents_and_preview_matches_queued_prompt() -> Result<()> {
    use crate::engine::tests::Fixture;
    use std::{fs, os::unix::fs::PermissionsExt};

    let f = Fixture::new()?;
    let file = f.root.join("Sales.xlsx");
    let size = [790, 570];
    let visible = |out: &egui::FullOutput, name: &str| {
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text()==name))
    };
    for provider in BOTH {
        let (_dir, mut app, ctx) = app()?;
        app.setup.info = f.providers.clone();
        let python = app.store.dir.join("markitdown-0.1.10/bin/python");
        fs::create_dir_all(python.parent().unwrap())?;
        fs::write(&python, "#!/bin/sh\nprintf '# Sales\\n'\ncat\n")?;
        fs::set_permissions(&python, fs::Permissions::from_mode(0o700))?;
        fs::write(python.with_extension("ready"), "")?;
        fs::write(&file, "Coats 17\n")?;
        let s = app.desk.session_mut();
        s.folders = vec![f.root.clone()];
        s.order.route = Route::Single(provider);
        s.draft.text = "Check the totals in".into();
        render(&mut app, &ctx, size, 0.);
        assert!(!visible(&render(&mut app, &ctx, size, 0.1), "MarkItDown"));
        let s = app.desk.session_mut();
        s.draft.attach_document(&file, &s.folders)?;
        let plain = s.draft.text.clone();
        for n in 0..2 {
            let frame = render(&mut app, &ctx, size, 1. + n as f64);
            let at = label_pos(&frame, "MarkItDown");
            click(&mut app, &ctx, size, at);
            let until = Instant::now() + Duration::from_secs(5);
            while app.documents.pending(app.desk.session()) {
                assert!(Instant::now() < until, "Document conversion stalled");
                thread::sleep(Duration::from_millis(10));
                app.documents.poll(app.desk.session_mut());
            }
            assert_eq!(app.desk.session().draft.text, plain);
            let frame = render(&mut app, &ctx, size, 1.5 + n as f64);
            let on = label_pos(&frame, "MarkItDown on");
            if n == 0 {
                click(&mut app, &ctx, size, on);
                assert!(app.desk.session().draft.markdown.is_empty());
            } else {
                click(&mut app, &ctx, size, label_pos(&frame, "Preview prompt"));
            }
        }
        let expected = format!(
            "{plain}\n\nAttachment · Sales.xlsx (MarkItDown)\n\x60\x60\x60markdown\n# Sales\nCoats 17\n\x60\x60\x60"
        );
        let preview = render(&mut app, &ctx, size, 3.);
        label_pos(&preview, &expected);
        click(&mut app, &ctx, size, label_pos(&preview, "Close"));
        app.submit(&ctx, true)?;
        assert!(app.desk.session().draft.markdown.is_empty());
        fs::write(&file, "changed after queuing")?;
        assert!(app.save_now());
        let dir = app.store.dir.clone();
        drop(app);
        let (store, disk) = Store::open(dir)?;
        assert_eq!(
            disk.session().queue[0].for_provider(provider).text,
            expected
        );
        let mut app = App::new(store, disk);
        app.setup.info = f.providers.clone();
        assert!(app.desk.session().paused);
        app.desk.session_mut().paused = false;
        app.desk.session_mut().staged = false;
        background::until(&mut app, &ctx, |a| {
            a.jobs.is_empty() && a.desk.session().queue.is_empty()
        });
        let history = &app.desk.session().history;
        assert_eq!(history.last().unwrap().body, expected);
    }
    Ok(())
}

#[test]
fn preview_shows_the_ordered_folder_note_separately() -> Result<()> {
    for p in BOTH {
        let (_dir, mut app, ctx) = app()?;
        let s = app.desk.session_mut();
        s.order.route = Route::Single(p);
        s.folders = vec!["api".into(), "web".into()];
        s.draft.text = "Review checkout".into();
        let note = model::folder_context(&s.folders).unwrap();
        app.dialog = Dialog::PromptPreview;
        let size = [1100, 800];
        render(&mut app, &ctx, size, 0.);
        let out = render(&mut app, &ctx, size, 0.1);
        click(&mut app, &ctx, size, label_pos(&out, "Session folders"));
        let out = render(&mut app, &ctx, size, 1.);
        label_pos(&out, &note);
        label_pos(&out, "Review checkout");
        assert!(app.jobs.is_empty());
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn group_chat_chip_routes_a_frozen_excerpt_only_to_the_recipient() -> Result<()> {
    let f = crate::engine::tests::Fixture::new()?;
    let (_dir, mut app, ctx) = app()?;
    app.setup.info = f.providers.clone();
    let s = app.desk.session_mut();
    s.folders = vec![f.root.clone()];
    s.order.route = Route::Single(Provider::Claude);
    s.history.push(Entry::output("Claude", "Threshold is €50."));
    s.history
        .push(Entry::output("System", "Private local notice"));
    s.draft.text = "Verify that claim".into();
    let size = [1100, 820];
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.2);
    let out = click(&mut app, &ctx, size, label_pos(&out, "@Codex"));
    assert_eq!(app.desk.session().draft.text, "@Codex Verify that claim");
    label_pos(&out, "Recent chat text");
    app.submit(&ctx, true)?;
    let s = app.desk.session_mut();
    s.history.push(Entry::output("Claude", "Later response"));
    let queued = &s.queue[0];
    assert_eq!(queued.order.route, Route::Single(Provider::Codex));
    let text = queued.for_provider(Provider::Codex).text;
    assert!(text.contains("Threshold is €50.") && text.contains("Verify that claim"));
    assert!(!text.contains("Private local notice") && !text.contains("Later response"));
    assert!(model::addressed("@Claude.md").is_none());
    Ok(())
}
