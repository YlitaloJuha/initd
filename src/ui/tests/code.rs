use super::*;
use crate::intelligence::Mode;

fn ready(app: &mut App, ctx: &Context) -> egui::FullOutput {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let t = ctx.input(|i| i.time);
        let out = render(app, ctx, [790, 570], t + 0.07);
        if app.explorer[&0]
            .code
            .service
            .as_ref()
            .is_some_and(|s| s.snapshot().0.is_some())
        {
            render(app, ctx, [790, 570], t + 0.14);
            return render(app, ctx, [790, 570], t + 0.21);
        }
        assert!(
            Instant::now() < deadline,
            "no index after {} shapes",
            out.shapes.len()
        );
        thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn code_panel_indexes_on_request_and_only_appends_to_the_draft() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let root = model::normalise(dir.path())?;
    std::fs::write(
        root.join("save.rs"),
        "fn save_now() {}\nfn save_due() { save_now(); }",
    )?;
    app.desk.session_mut().folders = vec![root.clone()];
    app.desk.session_mut().draft.text = "Review this".into();
    app.explore_code(Mode::Definitions, "save_now".into());
    render(&mut app, &ctx, size, 0.1);
    let out = render(&mut app, &ctx, size, 0.2);
    assert!(app.explorer[&0].code.service.is_none());
    click(&mut app, &ctx, size, label_pos(&out, "Index this session"));
    let out = ready(&mut app, &ctx);
    label_pos(&out, "save.rs:1");
    click(
        &mut app,
        &ctx,
        size,
        label_below(&out, "Callers", label_pos(&out, "Add to chat").y),
    );
    let out = ready(&mut app, &ctx);
    label_pos(&out, "save.rs:2");
    click(&mut app, &ctx, size, label_pos(&out, "Add to chat"));
    let s = app.desk.session();
    assert!(
        s.draft.text.starts_with("Review this\n\nCallers") && s.draft.text.contains("save.rs:2")
    );
    assert!(s.queue.is_empty() && app.dialog == Dialog::None && app.jobs.is_empty());
    app.explore_code(Mode::Impact, "save_now".into());
    let out = ready(&mut app, &ctx);
    click(&mut app, &ctx, size, label_pos(&out, "save.rs:2"));
    assert!(app.dialog == Dialog::None);
    let deadline = Instant::now() + Duration::from_secs(4);
    // The click helper may already have rendered the frame that consumes the
    // jump. Wait for the editor to report the resulting cursor position.
    while app.explorer[&0].line != (2, 1) {
        render(&mut app, &ctx, size, ctx.input(|i| i.time) + 0.07);
        ensure!(Instant::now() < deadline, "navigation timed out");
        thread::sleep(Duration::from_millis(10));
    }
    let ex = &app.explorer[&0];
    assert_eq!(ex.docs[ex.active.unwrap()].path, root.join("save.rs"));
    app.desk.session_mut().folders.clear();
    render(&mut app, &ctx, size, ctx.input(|i| i.time) + 0.1);
    assert!(app.explorer[&0].code.service.is_none());
    Ok(())
}

#[test]
fn code_cursor_recognizes_unicode_and_respects_boundaries() {
    assert_eq!(super::super::code::identifier("α.καφές()", 3), "καφές");
    assert_eq!(
        super::super::code::identifier("a::save_now()", 11),
        "save_now"
    );
    assert_eq!(super::super::code::identifier("a::save_now()", 2), "");
}

#[test]
fn code_git_impact_filters_to_changed_declarations_and_finds_indirect_tests() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let root = model::normalise(dir.path())?.join("checkout");
    commits::fixture(&root)?;
    let path = root.join("src/cart.ts");
    let old = std::fs::read_to_string(&path)?;
    std::fs::write(
        &path,
        old.replace(
            "item.price * item.quantity",
            "item.price * item.quantity + 1",
        ),
    )?;
    app.desk.session_mut().folders = vec![root.clone()];
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.workspace = workspace::scan(vec![root.clone()]);
    ex.code.service = Some(crate::intelligence::Service::start(
        vec![root],
        ctx.clone(),
    )?);
    app.explore_file(&ctx, path);
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        let out = ready(&mut app, &ctx);
        if out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains("changed definition"))) {
            label_pos(&out,"3 matches   ·   2 changed definitions");
            label_pos(&out,"src/cart.ts:11");
            label_pos(&out,"tests/cart.test.ts:5");
            break;
        }
        ensure!(Instant::now() < deadline, "no change impact results");
        thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

#[test]
fn code_editor_context_menu_uses_clicked_identifier() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [1150, 770];
    let root = model::normalise(dir.path())?;
    let path = root.join("example.rs");
    let source = "fn checkout() { calculate(); }";
    std::fs::write(&path, source)?;
    app.desk.session_mut().folders = vec![root.clone()];
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.docs
        .push(Document::open(path, std::slice::from_ref(&root))?);
    ex.active = Some(0);
    app.hide_chat = true;
    render(&mut app, &ctx, size, 0.1);
    let out = render(&mut app, &ctx, size, 0.2);
    let pos = out
        .shapes
        .iter()
        .find_map(|s| {
            if let egui::Shape::Text(t) = &s.shape
                && t.galley.text() == source
            {
                let at = t
                    .galley
                    .pos_from_cursor(egui::text::CCursor::new(19))
                    .center();
                return Some(t.pos + at.to_vec2());
            }
            None
        })
        .context("Editor text")?;
    click_with(&mut app, &ctx, size, pos, egui::PointerButton::Secondary);
    render(&mut app, &ctx, size, 0.5);
    let out = render(&mut app, &ctx, size, 0.6);
    label_pos(&out, "calculate");
    click(&mut app, &ctx, size, label_pos(&out, "Show callers"));
    assert!(app.dialog == Dialog::Code && app.explorer[&0].code.service.is_none());
    Ok(())
}

#[test]
fn explore_button_and_status_bar_keep_the_cursor_after_the_editor_loses_focus() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [1150, 770];
    let root = model::normalise(dir.path())?;
    let path = root.join("example.rs");
    std::fs::write(&path, "fn checkout() {\n    calculate();\n}\n")?;
    app.desk.session_mut().folders = vec![root.clone()];
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.docs
        .push(Document::open(path.clone(), std::slice::from_ref(&root))?);
    ex.active = Some(0);
    ex.code.service = Some(crate::intelligence::Service::start(
        vec![root],
        ctx.clone(),
    )?);
    ex.jump = Some(crate::locations::Location {
        path,
        line: 2,
        column: 7,
    });
    app.hide_chat = true;
    for t in [0.1, 0.2] {
        render(&mut app, &ctx, size, t);
    }
    let out = render(&mut app, &ctx, size, 0.3);
    label_pos(&out, "Ln 2, Col 7");
    click(&mut app, &ctx, size, button_pos(&out, "Explore"));
    assert!(app.dialog == Dialog::Code);
    label_pos(&ready(&mut app, &ctx), "calculate");
    assert_eq!(app.explorer[&0].line, (2, 7));
    Ok(())
}

#[test]
fn composer_index_button_opens_controls_without_starting_an_index() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    app.desk.session_mut().folders = vec![model::normalise(dir.path())?];
    app.desk.session_mut().draft.text = "Keep this draft".into();
    let size = [790, 570];
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    let clip = button_pos(&out, "Attach files and commands");
    let index = button_pos(&out, "Code index · Indexing off");
    assert!(index.x >= clip.x + 30. && (index.y - clip.y).abs() < 1.);
    click(&mut app, &ctx, size, index);
    let out = render(&mut app, &ctx, size, 0.6);
    label_pos(&out, "Index this session");
    assert!(app.explorer[&0].code.service.is_none());
    assert_eq!(app.desk.session().draft.text, "Keep this draft");
    Ok(())
}

#[test]
fn code_palette_search_works_at_minimum_window_size() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    app.open_palette();
    render(&mut app, &ctx, size, 0.1);
    render(&mut app, &ctx, size, 0.2);
    frame(
        &mut app,
        &ctx,
        size,
        0.3,
        vec![egui::Event::Text("code intelligence".into())],
    );
    let out = render(&mut app, &ctx, size, 0.4);
    let at = label_pos(
        &out,
        "Code index · Code intelligence, definitions, references, callers and impact",
    );
    click(&mut app, &ctx, size, at);
    assert!(app.dialog == Dialog::Code && app.explorer[&0].code.service.is_none());
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn code_sharing_switch_works_in_search_and_activity() -> Result<()> {
    for scheme in [crate::store::Scheme::Light, crate::store::Scheme::Dark] {
        let (dir, mut app, ctx) = app()?;
        let root = model::normalise(dir.path())?;
        let size = [790, 570];
        app.desk.appearance.scheme = scheme;
        app.desk.session_mut().folders = vec![root.clone()];
        app.explorer.get_mut(&0).unwrap().code.service = Some(crate::intelligence::Service::start(
            vec![root],
            ctx.clone(),
        )?);
        app.explore_code(Mode::Definitions, String::new());
        let search = ready(&mut app, &ctx);
        let shared = |app: &App| {
            app.explorer[&0]
                .code
                .service
                .as_ref()
                .unwrap()
                .sharing
                .is_some()
        };
        let name = "Share with Claude and Codex";
        let label = label_pos(&search, name);
        let rail = search
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if r.rect.size() == egui::vec2(30., 18.)
                        && (r.rect.center().y - label.y).abs() < 1.
                        && s.clip_rect.contains_rect(r.rect) =>
                {
                    Some(r.rect.center())
                }
                _ => None,
            })
            .context("missing index sharing switch")?;
        assert!(rail.x > label.x + 200.);
        assert!(!shared(&app));
        let out = click(&mut app, &ctx, size, rail);
        assert!(shared(&app));
        let activity = click(&mut app, &ctx, size, label_pos(&out, "Index activity"));
        label_pos(&activity, "Back to search");
        click(&mut app, &ctx, size, label_pos(&activity, name));
        assert!(!shared(&app));
    }
    Ok(())
}

#[test]
fn code_activity_counts_a_settled_search_once_across_refreshes() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let root = model::normalise(dir.path())?;
    std::fs::write(root.join("save.rs"), "fn save() {}")?;
    app.desk.session_mut().folders = vec![root.clone()];
    let service = crate::intelligence::Service::start(vec![root], ctx.clone())?;
    app.explorer.get_mut(&0).unwrap().code.service = Some(service);
    let usage = |app: &App| app.explorer[&0].code.service.as_ref().unwrap().activity();
    app.explore_code(Mode::Definitions, String::new());
    ready(&mut app, &ctx);
    let t = ctx.input(|i| i.time);
    render(&mut app, &ctx, size, t + 1.);
    assert_eq!(usage(&app).searches, 0);
    for (i, key) in ["s", "a", "v", "e"].into_iter().enumerate() {
        frame(
            &mut app,
            &ctx,
            size,
            t + 1.1 + (i as f64 * 0.1),
            vec![egui::Event::Text(key.into())],
        );
    }
    assert_eq!(usage(&app).searches, 0);
    render(&mut app, &ctx, size, t + 2.);
    assert_eq!(usage(&app).searches, 1);
    assert_eq!(usage(&app).recent[0].symbol, "save");
    let service = app.explorer[&0].code.service.as_ref().unwrap();
    let before = service.snapshot().0.unwrap();
    service.refresh();
    let deadline = Instant::now() + Duration::from_secs(8);
    while std::sync::Arc::ptr_eq(&before, &service.snapshot().0.unwrap()) {
        ensure!(Instant::now() < deadline, "no refreshed index");
        thread::sleep(Duration::from_millis(10));
    }
    let out = render(&mut app, &ctx, size, t + 3.);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Index activity"));
    label_pos(&out, "Last checked");
    label_pos(&out, "Last used");
    label_pos(&out, "Last updated");
    let out = click(&mut app, &ctx, size, label_pos(&out, "Agents · 0"));
    label_pos(&out, "No recent explore_code calls from Claude or Codex.");
    let out = click(&mut app, &ctx, size, label_pos(&out, "Back to search"));
    label_pos(&out, "save.rs:1");
    assert_eq!(usage(&app).searches, 1);
    assert_eq!(usage(&app).reused, 1);
    Ok(())
}

#[test]
fn lifetime_code_usage_is_reachable_without_a_live_index_and_survives_reopen() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let root = model::normalise(dir.path())?;
    std::fs::write(
        root.join("save.rs"),
        "fn hidden_name() {}\nfn run(){hidden_name();}",
    )?;
    app.desk.session_mut().folders = vec![root];
    app.explore_code(Mode::Callers, "hidden_name".into());
    render(&mut app, &ctx, size, 0.1);
    let out = render(&mut app, &ctx, size, 0.2);
    click(&mut app, &ctx, size, label_pos(&out, "Index this session"));
    ready(&mut app, &ctx);
    let t = ctx.input(|i| i.time);
    let out = render(&mut app, &ctx, size, t + 1.);
    #[cfg(any(windows, target_os = "macos"))]
    {
        let service = app
            .explorer
            .get_mut(&0)
            .unwrap()
            .code
            .service
            .as_mut()
            .unwrap();
        service.share(true);
        for provider in BOTH {
            service.sharing.as_ref().unwrap().grant(provider)
                .answer(serde_json::json!({"name":"explore_code","arguments":{"mode":"callers","symbol":"hidden_name"}}))
                .map_err(anyhow::Error::msg)?;
        }
        service.share(false);
    }
    click(&mut app, &ctx, size, label_pos(&out, "Turn off"));
    assert!(app.explorer[&0].code.service.is_none());
    let out = render(&mut app, &ctx, size, t + 1.6);
    click(&mut app, &ctx, size, label_pos(&out, "Lifetime usage"));
    assert!(app.dialog == Dialog::Stats && app.stats.section == stats::Section::Code);
    let path = app.store.dir.clone();
    drop(app);
    let (store, desk) = Store::open(path.clone())?;
    let counts = store.code_usage.snapshot().0;
    let day = &counts.days.last_key_value().unwrap().1;
    assert_eq!(day.sources[0].total(), 1);
    assert_eq!(day.sources[0].matches, 1);
    #[cfg(any(windows, target_os = "macos"))]
    assert_eq!(day.sources.map(|c| c.total()), [1, 1, 1]);
    let raw = std::fs::read_to_string(path.join("code-usage.json"))?;
    assert!(
        !raw.contains("hidden_name") && !raw.contains("save.rs") && !raw.contains("explore_code")
    );
    let mut app = App::new(store, desk);
    app.dialog = Dialog::Stats;
    render(&mut app, &ctx, size, t + 2.);
    let out = render(&mut app, &ctx, size, t + 2.2);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Code index"));
    label_pos(&out, "Code index usage");
    label_pos(&out, "All time");
    label_pos(&out, "Agent calls");
    let out = click(&mut app, &ctx, size, label_pos(&out, "7 days"));
    label_pos(&out, "Daily lookups");
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn index_setup_requires_explicit_sharing_on_each_open() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    app.desk.session_mut().folders = vec![model::normalise(dir.path())?];
    let size = [790, 570];
    let name = "Share with Claude and Codex";
    for attempt in 0..2 {
        app.explore_code(Mode::Definitions, String::new());
        let t = ctx.input(|i| i.time);
        render(&mut app, &ctx, size, t + 0.1);
        let out = render(&mut app, &ctx, size, t + 0.2);
        label_pos(&out, "Index this session");
        let switch = label_pos(&out, name);
        let usage = label_pos(&out, "Lifetime usage");
        let out = click(&mut app, &ctx, size, switch);
        assert_eq!(switch, label_pos(&out, name));
        assert_eq!(usage, label_pos(&out, "Lifetime usage"));
        let confirm = label_pos(&out, "Index and share");
        assert!(app.explorer[&0].code.service.is_none());
        if attempt == 0 {
            app.dialog = Dialog::None;
        } else {
            click(&mut app, &ctx, size, confirm);
            ready(&mut app, &ctx);
            assert!(
                app.explorer[&0]
                    .code
                    .service
                    .as_ref()
                    .unwrap()
                    .sharing
                    .is_some()
            );
        }
    }
    Ok(())
}

#[test]
fn folder_filter_works_before_the_limit_on_both_layouts() -> Result<()> {
    for size in [[1230, 850], [790, 570]] {
        let (dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        let base = model::normalise(dir.path())?;
        let roots = vec![base.join("one/src"), base.join("two/src")];
        for (i, root) in roots.iter().enumerate() {
            std::fs::create_dir_all(root)?;
            let n = if i == 0 { 180 } else { 1 };
            let text = (0..n)
                .map(|k| format!("fn save_{k}() {{}}\n"))
                .collect::<String>();
            std::fs::write(root.join("file.rs"), text)?;
        }
        app.desk.session_mut().folders = roots.clone();
        app.explorer.get_mut(&0).unwrap().code.service =
            Some(crate::intelligence::Service::start(roots, ctx.clone())?);
        app.explore_code(Mode::Definitions, String::new());
        ready(&mut app, &ctx);
        render(&mut app, &ctx, size, 1.);
        let mut out = render(&mut app, &ctx, size, 1.1);
        if size[0] < 900 {
            out = click(&mut app, &ctx, size, label_pos(&out, "All folders (2)"));
        }
        let name = PathBuf::from("two").join("src");
        let at = button_pos(&out, &name.display().to_string());
        click(&mut app, &ctx, size, at);
        let out = render(&mut app, &ctx, size, 2.);
        label_pos(&out, "file.rs:1");
        click(&mut app, &ctx, size, label_pos(&out, "Add to chat"));
        let draft = &app.desk.session().draft.text;
        assert!(draft.contains("2/file.rs:1") && !draft.contains("1/file.rs:"));
    }
    Ok(())
}
