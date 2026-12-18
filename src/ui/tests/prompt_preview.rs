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
        let other = crate::workflow::other(p);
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
