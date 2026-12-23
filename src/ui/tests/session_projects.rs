use super::*;
use std::fs;

fn pink_swatch(out: &egui::FullOutput) -> egui::Pos2 {
    out.shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Circle(c)
                if c.fill == Color32::from_rgb(227, 101, 173) && c.radius > 7. =>
            {
                Some(c.center)
            }
            _ => None,
        })
        .expect("pink color label")
}

fn project(dir: &Path, name: &str) -> Result<PathBuf> {
    let root = dir.join(name);
    fs::create_dir(&root)?;
    fs::write(root.join("main.rs"), name)?;
    model::normalise(&root)
}

fn check_editor(app: &mut App, ctx: &Context, root: &Path, text: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        app.messages(ctx);
        let ex = &app.explorer[&app.desk.active];
        if !ex.loading
            && let Some(n) = ex.active
        {
            assert_eq!(ex.workspace.roots, [root]);
            assert_eq!(ex.workspace.files, [root.join("main.rs")]);
            assert_eq!(ex.docs.len(), 1);
            assert_eq!(ex.docs[n].path, root.join("main.rs"));
            assert_eq!(ex.docs[n].text(), text);
            return;
        }
        assert!(
            Instant::now() < deadline,
            "Opening {root:?}: {}",
            app.notice
        );
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn reply_locations_prefer_the_root_then_a_unique_indexed_match() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let root = project(dir.path(), "shop")?;
    let src = project(&root, "src")?;
    let nested = src.join("cart.rs");
    fs::write(&nested, "line one\nabc\n")?;
    app.desk.session_mut().folders = vec![root.clone()];
    let mut follow = |name: &str| -> Result<()> {
        app.explorer.get_mut(&0).unwrap().workspace = workspace::scan(vec![root.clone()]);
        app.explorer.get_mut(&0).unwrap().jump = None;
        app.notice.clear();
        let loc = crate::locations::Location {
            path: name.into(),
            line: 2,
            column: 3,
        };
        app.open_at(&ctx, loc.path.clone(), Some(loc));
        let deadline = Instant::now() + Duration::from_secs(3);
        while app.notice.is_empty() && app.explorer[&0].jump.is_none() {
            app.messages(&ctx);
            ensure!(Instant::now() < deadline, "opening {name} timed out");
            thread::sleep(Duration::from_millis(2));
        }
        if !app.notice.is_empty() {
            bail!("{}", app.notice);
        }
        let ex = &app.explorer[&0];
        let jump = ex.jump.as_ref().unwrap();
        assert_eq!((jump.line, jump.column), (2, 3));
        assert_eq!(jump.path, ex.docs[ex.active.unwrap()].path);
        assert_eq!(
            jump.path,
            if matches!(name, "cart.rs" | "shop/src/cart.rs") {
                nested.clone()
            } else {
                root.join(name)
            }
        );
        Ok(())
    };
    follow("cart.rs")?;
    follow("main.rs")?;
    assert!(follow("./cart.rs").is_err());
    let other = project(&root, "tests")?;
    fs::write(other.join("cart.rs"), "test")?;
    assert!(
        follow("cart.rs")
            .unwrap_err()
            .to_string()
            .contains("Several files")
    );
    follow("src/cart.rs")?;
    follow("shop/src/cart.rs")?;
    assert!(
        follow("missing/cart.rs")
            .unwrap_err()
            .to_string()
            .contains("Could not find")
    );
    Ok(())
}

#[test]
fn empty_session_folder_actions_only_appear_in_the_workspace_sidebar() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let check = |app: &mut App, time, visible: bool| {
        let out = render(app, &ctx, [1100, 720], time);
        let count = |caption: &str| {
            out.shapes
                .iter()
                .filter(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == caption))
                .count()
        };
        assert_eq!(count("Choose folders…"), usize::from(visible));
        if visible {
            assert!(label_pos(&out, "Choose folders…").x < 350.);
        }
        assert_eq!(count("Clone from GitHub…"), 0);
        for caption in ["Session folders", "All sessions", "Choose session folders…"] {
            assert_eq!(count(caption), 0, "{caption}");
        }
    };
    assert!(app.sidebar && app.tab == Tab::Files);
    check(&mut app, 0., true);
    app.show_tab(&ctx, Tab::Changes);
    check(&mut app, 0.1, true);
    app.show_tab(&ctx, Tab::Files);
    app.sidebar = false;
    check(&mut app, 0.2, false);
    app.show_tab(&ctx, Tab::Sessions);
    check(&mut app, 0.3, false);
    app.sidebar = false;
    app.new_chat(&ctx, false);
    assert!(app.sidebar && app.tab == Tab::Files);
    check(&mut app, 0.4, true);
    Ok(())
}

#[test]
fn removing_a_folder_protects_edits_and_only_detaches_it_from_one_session() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let root = project(dir.path(), "alpha")?;
    let keep = project(dir.path(), "beta")?;
    let file = root.join("main.rs");
    app.add_folders(vec![root.clone(), keep.clone()], &ctx);
    app.new_chat(&ctx, true);
    let ex = app.explorer.get_mut(&1).unwrap();
    ex.docs
        .push(Document::open(file.clone(), &app.desk.session().folders)?);
    ex.active = Some(0);
    ex.docs[0].edit(|s| s.push('!'));
    app.remove_folder(&ctx, &root);
    assert_eq!(app.desk.session().folders.len(), 2);
    let ex = app.explorer.get_mut(&1).unwrap();
    assert_eq!(ex.docs[0].text(), "alpha!");
    ex.docs[0].edit(|s| {
        s.pop();
    });
    ex.saving.insert(file.clone());
    app.remove_folder(&ctx, &root);
    assert_eq!(app.desk.session().folders.len(), 2);
    app.explorer.get_mut(&1).unwrap().saving.clear();
    app.remove_folder(&ctx, &root);
    assert_eq!(app.desk.session().folders, std::slice::from_ref(&keep));
    assert!(app.explorer[&1].docs.is_empty() && app.explorer[&1].active.is_none());
    app.remove_folder(&ctx, &keep);
    assert!(app.desk.session().folders.is_empty());

    app.activate(&ctx, 0);
    app.desk
        .session_mut()
        .history
        .push(Entry::output("Codex", "Done"));
    app.remove_folder(&ctx, &root);
    assert_eq!(app.desk.session().folders, [root, keep]);
    assert_eq!(fs::read_to_string(file)?, "alpha");
    Ok(())
}

#[test]
fn switching_projects_isolates_inflight_opens_and_unsaved_edits() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let a = project(dir.path(), "alpha")?;
    let b = project(dir.path(), "beta")?;
    app.add_folders(vec![a.clone()], &ctx);
    app.open_file(&ctx, "main.rs".into());
    // Switch before processing any replies from the first project.
    app.new_chat(&ctx, false);
    assert!(app.desk.session().folders.is_empty());
    app.add_folders(vec![b.clone()], &ctx);
    app.open_file(&ctx, "main.rs".into());
    check_editor(&mut app, &ctx, &b, "beta");
    app.explorer.get_mut(&1).unwrap().docs[0].edit(|s| s.push_str(" draft"));
    app.activate(&ctx, 0);
    check_editor(&mut app, &ctx, &a, "alpha");
    app.activate(&ctx, 1);
    check_editor(&mut app, &ctx, &b, "beta draft");
    assert_eq!(fs::read_to_string(b.join("main.rs"))?, "beta");
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn late_clone_leaves_sessions_and_parked_notes_untouched() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let cloned = project(dir.path(), "cloned")?;
    let current = project(dir.path(), "current")?;
    let size = [1170, 730];
    app.dock.launch(dock::Launch::Notes);
    label_pos(&render(&mut app, &ctx, size, 0.), "Temporary note");
    app.new_chat(&ctx, false);
    assert!(!app.dock.open);
    app.add_folders(vec![current.clone()], &ctx);
    app.desk.session_mut().draft.text = "Keep this draft".into();
    app.dialog = Dialog::Stats;
    app.tx.send(Message::Cloned(Ok(cloned.clone())))?;
    app.messages(&ctx);
    assert!(app.notice.contains("cloned"));
    assert_eq!(app.desk.active, 1);
    assert_eq!(app.desk.open_tabs, [0, 1]);
    assert_eq!(app.desk.session().folders, [current]);
    assert_eq!(app.desk.session().draft.text, "Keep this draft");
    assert!(app.dialog == Dialog::Stats && !app.dock.open);
    app.dialog = Dialog::None;

    app.activate(&ctx, 0);
    assert!(app.desk.session().folders.is_empty());
    assert!(app.dock.open);
    label_pos(&render(&mut app, &ctx, size, 0.1), "Temporary note");
    app.activate(&ctx, 1);
    assert!(!app.dock.open);
    Ok(())
}

#[test]
fn top_tabs_switch_projects_and_reopen_closed_conversations() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [990, 650];
    let a = project(dir.path(), "north")?;
    let b = project(dir.path(), "south")?;
    app.add_folders(vec![a.clone()], &ctx);
    app.desk.session_mut().title = "Plan".into();
    app.desk.session_mut().draft.text = "North draft".into();
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    let north = label_pos(&out, "north  ·  Plan");
    assert!(north.y < 36.);
    let inset = 6.;
    click(
        &mut app,
        &ctx,
        size,
        egui::pos2(inset + 218. + 21., north.y),
    );
    assert!(app.dialog == Dialog::SessionTemplates);
    assert_eq!(app.desk.open_tabs, [0]);
    let out = render(&mut app, &ctx, size, 0.6);
    click(&mut app, &ctx, size, label_pos(&out, "Start session"));
    assert_eq!(app.desk.open_tabs, [0, 1]);
    assert!(app.desk.session().folders.is_empty());
    app.add_folders(vec![b.clone()], &ctx);
    app.desk.session_mut().title = "Build".into();
    let out = click(&mut app, &ctx, size, north);
    assert_eq!(app.desk.session().folders, [a]);
    assert_eq!(app.desk.session().draft.text, "North draft");
    let south = label_pos(&out, "south  ·  Build");
    let out = click(&mut app, &ctx, size, south);
    assert!(label_pos(&out, "south  ·  Build").y < 36.);
    assert_eq!(app.desk.session().folders, [b]);
    click(
        &mut app,
        &ctx,
        size,
        egui::pos2(inset + 218. * 2. + 2. - 15., south.y),
    );
    assert_eq!(app.desk.open_tabs, [0]);
    assert_eq!(app.desk.active, 0);
    app.show_tab(&ctx, Tab::Sessions);
    let out = render(&mut app, &ctx, size, 2.);
    click(&mut app, &ctx, size, label_below(&out, "Build", 36.));
    assert_eq!(app.desk.open_tabs, [0, 1]);
    assert_eq!(app.desk.active, 1);
    Ok(())
}

#[test]
fn chat_activity_controls_follow_active_session() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [1100, 720];
    let root = project(dir.path(), "shop")?;
    app.add_folders(vec![root.clone()], &ctx);
    let s = app.desk.session_mut();
    for n in 0..2 {
        s.subsessions.push_back(model::Subsession {
            provider: Provider::Codex,
            id: n.to_string(),
            description: "Review".into(),
            status: "completed".into(),
        });
    }
    let mut entry = Entry::output("Codex", "Three outputs");
    entry.files = vec![root.join("main.rs"), root.join("a.md"), root.join("b.md")];
    s.history.push(entry);
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    // Code files live in the reply. The margin only counts images and
    // agents, and finished agents start out folded into a single row.
    assert_eq!(app.stack_counts(), (2, 0));
    let a = label_pos(&out, "2 finished");
    let out = click(&mut app, &ctx, size, a);
    label_pos(&out, "Review");
    let out = click(
        &mut app,
        &ctx,
        size,
        label_pos(&out, "Files and media   3   ·   main.rs, a.md"),
    );
    label_pos(&out, "a.md");
    label_pos(&out, "b.md");
    assert!(app.tab == Tab::Files);
    app.new_chat(&ctx, false);
    let out = render(&mut app, &ctx, size, 1.);
    assert_eq!(app.stack_counts(), (0, 0));
    assert!(!out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if matches!(t.galley.text(), "2 finished" | "Files and media   3   ·   main.rs, a.md" | "Review"))));
    Ok(())
}

#[test]
fn distinct_project_queues_and_file_references_survive_restart() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let a = project(dir.path(), "alpha")?;
    let b = project(dir.path(), "beta")?;
    for (i, root) in [&a, &b].into_iter().enumerate() {
        if i != 0 {
            app.new_chat(&ctx, false);
        }
        app.add_folders(vec![root.clone()], &ctx);
        let s = app.desk.session_mut();
        s.draft.mention(&root.join("main.rs"), &s.folders)?;
        s.push(Pending {
            order: s.order.clone(),
            draft: s.draft.clone(),
        })?;
    }
    let path = a.join("main.rs");
    app.explorer
        .get_mut(&0)
        .unwrap()
        .saving
        .insert(path.clone());
    app.tx
        .send(Message::Saved(0, path, Err("conflict".into())))?;
    app.messages(&ctx);
    assert!(app.desk.sessions[0].paused);
    assert!(!app.desk.sessions[1].paused);
    assert!(app.save_now(), "{}", app.notice);
    drop(app);

    let (store, desk) = Store::open(dir.path().join("store"))?;
    assert_eq!(desk.active, 1);
    assert_eq!(desk.open_tabs, [0, 1]);
    let mut restored = App::new(store, desk);
    for (i, root, text) in [(1, b, "beta"), (0, a, "alpha")] {
        restored.activate(&ctx, i);
        let s = restored.desk.session();
        assert!(s.paused);
        assert_eq!(s.folders, std::slice::from_ref(&root));
        assert_eq!(s.draft.inputs(), [root.join("main.rs")]);
        assert_eq!(s.queue[0].draft.inputs(), [root.join("main.rs")]);
        restored.open_file(&ctx, "main.rs".into());
        check_editor(&mut restored, &ctx, &root, text);
    }
    Ok(())
}

#[test]
fn add_file_targets_the_selected_tree_or_a_folder_and_opens_the_editor() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let first = project(dir.path(), "first")?;
    let second = project(dir.path(), "second")?;
    let nested = project(&second, "src")?;
    let roots = vec![first.clone(), second.clone()];
    app.desk.session_mut().folders = roots.clone();
    app.explorer.get_mut(&0).unwrap().workspace = workspace::scan(roots);
    let size = [1120, 760];
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    let out = click(&mut app, &ctx, size, label_pos(&out, "second"));
    let header = label_pos(&out, "Files");
    let add = button_pos(&out, "Add file");
    assert!((header.y - add.y).abs() < 2.);
    let out = click(&mut app, &ctx, size, add);
    assert!(matches!(&app.dialog, Dialog::NewFile {folder,..} if folder == &second));
    let out = click(&mut app, &ctx, size, label_pos(&out, "Close"));
    let folder = label_pos(&out, "src");
    click(&mut app, &ctx, size, egui::pos2(282., folder.y));
    assert!(matches!(&app.dialog, Dialog::NewFile {folder,..} if folder == &nested));
    let key = egui::Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    frame(
        &mut app,
        &ctx,
        size,
        1.2,
        vec![egui::Event::Text("Notes for today.md".into()), key],
    );
    let path = nested.join("Notes for today.md");
    assert!(app.dialog == Dialog::None && path.is_file());
    assert_eq!(fs::read(&path)?, b"");
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        app.messages(&ctx);
        let ex = &app.explorer[&0];
        if !ex.loading
            && let Some(n) = ex.active
        {
            assert_eq!(ex.docs[n].path, path);
            assert!(ex.workspace.files.contains(&path));
            break;
        }
        ensure!(
            Instant::now() < deadline,
            "New file didn't open: {}",
            app.notice
        );
        thread::sleep(Duration::from_millis(5));
    }
    render(&mut app, &ctx, size, 1.4);
    frame(
        &mut app,
        &ctx,
        size,
        1.5,
        vec![egui::Event::Text("ready".into())],
    );
    assert_eq!(app.explorer[&0].docs[0].text(), "ready");
    Ok(())
}

#[test]
fn new_file_cannot_overwrite_or_leave_the_session() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = project(dir.path(), "app")?;
    let roots = std::slice::from_ref(&root);
    for name in [
        "main.rs",
        "",
        "  ",
        ".",
        "..",
        ".git",
        "../outside",
        "src/main.rs",
        "a\\b",
    ] {
        assert!(
            workspace::create_file(&root, name, roots).is_err(),
            "{name}"
        );
    }
    assert!(workspace::create_file(dir.path(), "outside", roots).is_err());
    assert!(!dir.path().join("outside").exists());
    assert_eq!(fs::read_to_string(root.join("main.rs"))?, "app");
    assert!(workspace::create_file(&root, ".env.example", roots)?.is_file());
    Ok(())
}

#[test]
fn tab_label_and_template_survive_restart() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let a = project(dir.path(), "north")?;
    let b = project(dir.path(), "south")?;
    app.add_folders(vec![a.clone(), b.clone()], &ctx);
    app.desk.session_mut().draft.text = "Private draft".into();
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    let pos = label_pos(&out, "north +1");
    click_with(&mut app, &ctx, size, pos, egui::PointerButton::Secondary);
    let out = render(&mut app, &ctx, size, 0.5);
    click(&mut app, &ctx, size, label_pos(&out, "Rename and color…"));
    assert!(matches!(app.dialog, Dialog::EditSession(0)));
    let out = frame(
        &mut app,
        &ctx,
        size,
        1.,
        vec![egui::Event::Text("Release".into())],
    );
    let out = click(&mut app, &ctx, size, pink_swatch(&out));
    click(&mut app, &ctx, size, label_pos(&out, "Save changes"));
    assert_eq!(app.desk.session().name(), "Release");
    let color = app.desk.session().label_color;
    assert!(color.is_some());
    app.open_session_setup();
    render(&mut app, &ctx, size, 2.);
    let out = frame(
        &mut app,
        &ctx,
        size,
        2.1,
        vec![egui::Event::Text("Release".into())],
    );
    let out = click(&mut app, &ctx, size, pink_swatch(&out));
    let out = click(&mut app, &ctx, size, label_pos(&out, "Use current folders"));
    let out = click(&mut app, &ctx, size, label_pos(&out, "−"));
    click(&mut app, &ctx, size, label_pos(&out, "Save template"));
    assert_eq!(app.desk.session_templates.len(), 1);
    assert!(app.save_now());
    drop(app);
    let (store, desk) = Store::open(dir.path().join("store"))?;
    let mut app = App::new(store, desk);
    assert_eq!(app.desk.session().label_color, color);
    assert_eq!(app.desk.session().folders, [a.clone(), b]);
    app.open_templates();
    render(&mut app, &ctx, size, 3.2);
    let out = render(&mut app, &ctx, size, 3.4);
    click(&mut app, &ctx, size, label_pos(&out, "Start session"));
    assert_eq!(app.desk.open_tabs, [0, 1]);
    assert_eq!(app.desk.session().folders, [a]);
    assert_eq!(app.desk.session().label_color, color);
    assert!(app.desk.session().draft.text.is_empty());
    assert_eq!(app.desk.sessions[0].draft.text, "Private draft");
    let out = render(&mut app, &ctx, size, 4.);
    assert!(label_pos(&out, "Release").y < 36.);
    Ok(())
}

#[test]
fn previous_folders_start_a_clean_session_and_stale_templates_stay_open() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let root = project(dir.path(), "north")?;
    app.add_folders(vec![root.clone()], &ctx);
    app.desk.session_mut().title = "Plan".into();
    app.desk.session_mut().draft.text = "Private".into();
    render(&mut app, &ctx, size, 0.);
    render(&mut app, &ctx, size, 0.1);
    click(&mut app, &ctx, size, egui::pos2(6. + 218. + 21., 18.));
    let out = render(&mut app, &ctx, size, 0.5);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Use current folders"));
    click(&mut app, &ctx, size, label_pos(&out, "Start session"));
    assert_eq!(app.desk.open_tabs, [0, 1]);
    assert_eq!(app.desk.session().folders, [root]);
    assert!(app.desk.session().draft.text.is_empty());
    assert!(app.desk.session().title.is_empty());
    app.desk
        .session_templates
        .push(crate::store::SessionTemplate {
            name: "Missing".into(),
            color: None,
            folders: vec![dir.path().join("gone")],
            ..Default::default()
        });
    app.open_templates();
    render(&mut app, &ctx, size, 1.2);
    let out = render(&mut app, &ctx, size, 1.4);
    click(&mut app, &ctx, size, label_pos(&out, "Start session"));
    assert!(app.dialog == Dialog::SessionTemplates);
    assert_eq!(app.desk.sessions.len(), 2);
    Ok(())
}

#[test]
fn template_strip_scrolls_and_reveals_saved_selection() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    for i in 0..15 {
        app.desk
            .session_templates
            .push(crate::store::SessionTemplate {
                name: format!("Project number {i}"),
                ..Default::default()
            });
    }
    app.open_templates();
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.3);
    let pinned = label_pos(&out, "+ New template");
    let at = label_pos(&out, "Project number 1");
    // Windows font metrics can differ by a fraction of a pixel between captions.
    // The pinned control itself must remain exactly stationary while scrolling.
    assert!((at.y - pinned.y).abs() * ctx.pixels_per_point() < 0.5);
    for (n, delta) in [egui::vec2(0., -50.), egui::vec2(-50., 0.)]
        .into_iter()
        .enumerate()
    {
        let t = 0.5 + n as f64;
        frame(
            &mut app,
            &ctx,
            size,
            t,
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let out = render(&mut app, &ctx, size, t + 0.3);
        assert_eq!(label_pos(&out, "+ New template"), pinned);
        assert!(label_pos(&out, "Project number 1").x < at.x - 20. * (n + 1) as f32);
    }
    click(&mut app, &ctx, size, pinned);
    let out = frame(
        &mut app,
        &ctx,
        size,
        2.4,
        vec![egui::Event::Text("Last project".into())],
    );
    click(&mut app, &ctx, size, label_pos(&out, "Save template"));
    for i in 0..10 {
        render(&mut app, &ctx, size, 3. + i as f64 * 0.1);
    }
    let out = render(&mut app, &ctx, size, 4.);
    assert_eq!(app.desk.session_templates.len(), 16);
    // The same name also appears in the text field below the strip.
    assert!(out.shapes.iter().any(|s| {
        let egui::Shape::Text(t) = &s.shape else {
            return false;
        };
        let rect = egui::Rect::from_min_size(t.pos, t.galley.size());
        t.galley.text() == "Last project"
            && (rect.center().y - pinned.y).abs() * ctx.pixels_per_point() < 0.5
            && s.clip_rect.contains_rect(rect)
    }));
    assert_eq!(label_pos(&out, "+ New template"), pinned);
    Ok(())
}

#[test]
fn mixed_worktree_session_restores_real_paths_and_shared_drafts_stay_separate() -> Result<()> {
    let (dir, profile, source) = workspace::trees::tests::fixture()?;
    let shared = project(dir.path(), "notes")?;
    let (store, desk) = Store::open(profile.clone())?;
    let mut app = App::new(store, desk);
    app.setup.next_poll = Instant::now() + Duration::from_secs(3600);
    let ctx = Context::default();
    configure(&ctx);
    let size = [1100, 800];
    app.add_folders(vec![source.clone(), shared.clone()], &ctx);
    app.desk.session_mut().draft.text = "Private draft".into();
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    click(&mut app, &ctx, size, label_pos(&out, "New chat…"));
    render(&mut app, &ctx, size, 0.5);
    let out = render(&mut app, &ctx, size, 0.6);
    // The non-Git row also has a disabled isolation button.
    let first = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "Isolate in Git" => {
                Some(t.pos + egui::vec2(6., 6.))
            }
            _ => None,
        })
        .context("Missing repository choice")?;
    click(&mut app, &ctx, size, first);
    render(&mut app, &ctx, size, 1.);
    let out = render(&mut app, &ctx, size, 1.1);
    click(&mut app, &ctx, size, label_pos(&out, "Start new chat"));
    let deadline = Instant::now() + Duration::from_secs(20);
    while app.trees.busy {
        ensure!(Instant::now() < deadline, "Git creation timed out");
        thread::sleep(Duration::from_millis(20));
        app.messages(&ctx);
    }
    let linked = workspace::trees::list(&profile)?[0].path.clone();
    assert_eq!(app.desk.session().folders, [linked.clone(), shared.clone()]);
    assert!(app.desk.session().draft.text.is_empty());
    fs::write(linked.join("file"), "pending")?;
    drop(app);
    let (_store, desk) = Store::open(profile)?;
    assert_eq!(desk.session().folders, [linked.clone(), shared]);
    assert_eq!(desk.sessions[0].draft.text, "Private draft");
    assert_eq!(fs::read(source.join("file"))?, b"base\n");
    assert_eq!(fs::read(linked.join("file"))?, b"pending");
    Ok(())
}

#[test]
fn plus_reviews_overlap_and_reuses_worktree_settings_without_reusing_checkout() -> Result<()> {
    let (dir, profile, source) = workspace::trees::tests::fixture()?;
    let notes = project(dir.path(), "notes")?;
    let (store, desk) = Store::open(profile.clone())?;
    let mut app = App::new(store, desk);
    app.setup.next_poll = Instant::now() + Duration::from_secs(3600);
    let ctx = Context::default();
    configure(&ctx);
    ctx.enable_accesskit();
    let size = [1100, 800];
    app.add_folders(vec![source.clone(), notes.clone()], &ctx);
    app.desk.session_mut().title = "Original".into();
    app.desk.session_mut().custom_title = true;
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    let plus = egui::pos2(6. + 218. + 21., label_pos(&out, "Original").y);
    click(&mut app, &ctx, size, plus);
    assert_eq!(app.desk.open_tabs, [0]);
    render(&mut app, &ctx, size, 0.5);
    let out = frame(
        &mut app,
        &ctx,
        size,
        0.6,
        vec![egui::Event::Text("Fix sidebar".into())],
    );
    click(&mut app, &ctx, size, pink_swatch(&out));
    let out = render(&mut app, &ctx, size, 1.);
    click(&mut app, &ctx, size, label_pos(&out, "Use current folders"));
    let out = render(&mut app, &ctx, size, 1.5);
    let count = |out: &egui::FullOutput, needle: &str| {
        out.shapes
            .iter()
            .filter(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains(needle)))
            .count()
    };
    assert_eq!(count(&out, "Shared with “Original”"), 2);
    assert_eq!(count(&out, "Use worktree"), 1);
    click(&mut app, &ctx, size, label_pos(&out, "Use worktree"));
    let out = render(&mut app, &ctx, size, 2.);
    assert_eq!(count(&out, "Shared with “Original”"), 1);
    let help = label_pos(&out, "Git worktrees");
    let switch = label_pos(&out, "Use worktree");
    frame(
        &mut app,
        &ctx,
        size,
        2.1,
        vec![egui::Event::PointerMoved(help)],
    );
    render(&mut app, &ctx, size, 3.);
    let hovered = render(&mut app, &ctx, size, 3.1);
    assert!(count(&hovered, "A worktree gives") > 0);
    click(&mut app, &ctx, size, help);
    frame(
        &mut app,
        &ctx,
        size,
        3.5,
        vec![egui::Event::PointerMoved(egui::Pos2::ZERO)],
    );
    let out = render(&mut app, &ctx, size, 3.6);
    assert_eq!(count(&out, "A worktree gives"), 0);
    assert_eq!(label_pos(&out, "Use worktree"), switch);
    click(&mut app, &ctx, size, label_pos(&out, "Save template"));
    assert_eq!(app.desk.session_templates.len(), 1);
    assert!(workspace::trees::list(&profile)?.is_empty());
    assert!(app.save_now());
    drop(app);
    let (store, desk) = Store::open(profile.clone())?;
    let mut app = App::new(store, desk);
    app.setup.next_poll = Instant::now() + Duration::from_secs(3600);
    let template = app.desk.session_templates[0].clone();
    assert_eq!(template.worktrees, std::slice::from_ref(&source));
    assert!(template.color.is_some());
    let mut paths = HashSet::new();
    for time in [4., 6.] {
        app.open_session_setup();
        render(&mut app, &ctx, size, time);
        let out = render(&mut app, &ctx, size, time + 0.1);
        click(&mut app, &ctx, size, label_pos(&out, "Fix sidebar"));
        let out = render(&mut app, &ctx, size, time + 0.5);
        click(&mut app, &ctx, size, label_pos(&out, "Start session"));
        let deadline = Instant::now() + Duration::from_secs(20);
        while app.trees.busy {
            ensure!(Instant::now() < deadline, "Worktree creation timed out");
            thread::sleep(Duration::from_millis(20));
            app.messages(&ctx);
        }
        let s = app.desk.session();
        assert_eq!(s.title, "Fix sidebar");
        assert_eq!(s.label_color, template.color);
        assert_eq!(s.folders[1], notes);
        assert_ne!(s.folders[0], source);
        assert!(paths.insert(s.folders[0].clone()));
        assert_eq!(app.desk.session_templates[0].folders[0], source);
    }
    assert!(
        workspace::trees::list(&profile)?
            .iter()
            .all(|t| t.branch.contains("-fix-sidebar-"))
    );
    Ok(())
}

#[test]
fn project_browser_keeps_session_setup_and_only_lists_on_request() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let root = project(dir.path(), "demo")?;
    app.add_folders(vec![root.clone()], &ctx);
    let size = [790, 570];
    app.open_session_setup();
    render(&mut app, &ctx, size, 0.);
    let out = frame(
        &mut app,
        &ctx,
        size,
        0.2,
        vec![egui::Event::Text("Prototype".into())],
    );
    click(&mut app, &ctx, size, label_pos(&out, "Use current folders"));
    let out = render(&mut app, &ctx, size, 0.6);
    click(&mut app, &ctx, size, label_pos(&out, "Find Git projects…"));
    for (n, (_, label)) in workspace::projects::Host::CHOICES.iter().enumerate() {
        let t = 1. + n as f64;
        let out = render(&mut app, &ctx, size, t);
        click(&mut app, &ctx, size, label_pos(&out, label));
        let out = render(&mut app, &ctx, size, t + 0.4);
        label_pos(
            &out,
            match *label {
                "Local" => "Choose folder to search…",
                "Git URL" => "Clone & add…",
                _ => "List repositories",
            },
        );
        assert!(!app.session_editor.finding_busy());
    }
    let out = render(&mut app, &ctx, size, 10.);
    click(&mut app, &ctx, size, label_pos(&out, "← Back to session"));
    let out = render(&mut app, &ctx, size, 10.5);
    click(&mut app, &ctx, size, label_pos(&out, "Start session"));
    assert_eq!(app.desk.session().title, "Prototype");
    assert_eq!(app.desk.session().folders, [root]);
    Ok(())
}

#[test]
fn automation_worktree_is_reused_and_never_falls_back_to_source() -> Result<()> {
    let (dir, profile, source) = workspace::trees::tests::fixture()?;
    let shared = project(dir.path(), "notes")?;
    let (store, desk) = Store::open(profile.clone())?;
    let mut app = App::new(store, desk);
    app.setup.next_poll = Instant::now() + Duration::from_secs(3600);
    app.explorer.entry(0).or_default();
    chat_transcript::collaboration(&mut app, dir.path());
    app.desk.session_mut().folders = vec![source.clone(), shared.clone()];
    app.desk.session_mut().draft.text = "Check reports".into();
    fs::write(source.join("file"), "source draft")?;
    let ctx = Context::default();
    configure(&ctx);
    app.dialog = Dialog::Schedule;
    let size = [790, 570];
    let mut time = 0.;
    let mut press = |app: &mut App, name: &str| {
        time += 1.;
        render(app, &ctx, size, time);
        let out = render(app, &ctx, size, time + 0.2);
        click(app, &ctx, size, label_pos(&out, name));
    };
    press(&mut app, "09:00 · Daily");
    press(&mut app, "Use worktree");
    press(&mut app, "Done");
    assert_eq!(
        app.schedule.selection.worktrees.as_slice(),
        std::slice::from_ref(&source)
    );
    press(&mut app, "Schedule draft");
    let deadline = Instant::now() + Duration::from_secs(20);
    while app.trees.busy {
        ensure!(Instant::now() < deadline, "worktree creation timed out");
        thread::sleep(Duration::from_millis(10));
        app.messages(&ctx);
    }
    ensure!(app.schedule.error.is_empty(), "{}", app.schedule.error);
    let list = workspace::trees::list(&profile)?;
    assert_eq!(list.len(), 1);
    let linked = &list[0].path;
    assert_eq!(app.desk.schedules.len(), 1);
    assert_eq!(app.desk.sessions[1].folders, [linked.clone(), shared]);
    assert_eq!(app.desk.schedules[0].session, app.desk.sessions[1].id);
    assert_eq!(fs::read(linked.join("file"))?, b"base\n");
    fs::write(linked.join("file"), "automation draft")?;
    press(&mut app, "09:00 · Daily");
    press(&mut app, &source.display().to_string());
    press(&mut app, &source.display().to_string());
    press(&mut app, "Weekdays");
    press(&mut app, "Done");
    assert!(!app.trees.busy);
    assert_eq!(app.desk.sessions.len(), 2);
    assert_eq!(workspace::trees::list(&profile)?.len(), 1);
    assert!(app.save_now());
    drop(app);
    let (store, desk) = Store::open(profile)?;
    let mut restored = App::new(store, desk);
    restored.setup.next_poll = Instant::now() + Duration::from_secs(3600);
    let now = Local::now();
    let a = &mut restored.desk.schedules[0];
    a.hour = now.hour() as u32;
    a.minute = now.minute() as u32;
    a.repeat = model::Repeat::WeekdaysOnly(false);
    a.last_day = None;
    restored.tick = -1;
    restored.timers(&ctx, &now);
    assert_eq!(restored.desk.sessions[1].queue.len(), 1);
    assert!(restored.desk.session().queue.is_empty());
    fs::rename(linked.join(".git"), linked.join("saved-git"))?;
    restored.dispatch(&ctx);
    assert!(restored.desk.sessions[1].paused && restored.jobs.is_empty());
    assert_eq!(restored.desk.sessions[1].queue.len(), 1);
    restored.desk.sessions[1].queue.clear();
    restored.desk.schedules[0].last_day = None;
    restored.tick = -1;
    restored.timers(&ctx, &now);
    assert!(restored.desk.schedules[0].status.contains("Skipped"));
    assert!(restored.desk.sessions.iter().all(|s| s.queue.is_empty()));
    fs::rename(linked.join("saved-git"), linked.join(".git"))?;
    assert_eq!(fs::read(source.join("file"))?, b"source draft");
    assert_eq!(fs::read(linked.join("file"))?, b"automation draft");
    Ok(())
}

#[test]
fn compact_session_menu_closes_only_the_target_tab() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    app.desk.session_mut().title = "First project".into();
    app.desk.session_mut().custom_title = true;
    app.desk.session_mut().draft.text = "keep this draft".into();
    app.new_chat(&ctx, false);
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    let at = label_pos(&out, "First project");
    click_with(&mut app, &ctx, size, at, egui::PointerButton::Secondary);
    let menu = render(&mut app, &ctx, size, 0.5);
    click(&mut app, &ctx, size, label_pos(&menu, "Close tab"));
    assert_eq!(app.desk.open_tabs, [1]);
    assert_eq!(app.desk.active, 1);
    assert_eq!(app.desk.sessions[0].draft.text, "keep this draft");
    Ok(())
}

#[test]
fn editor_keeps_active_tab_and_actions_visible_through_overflow() -> Result<()> {
    for scheme in [crate::store::Scheme::Light, crate::store::Scheme::Dark] {
        let (dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        app.desk.appearance.scheme = scheme;
        let root = project(dir.path(), "storefront")?;
        app.desk.session_mut().folders = vec![root.clone()];
        let ex = app.explorer.get_mut(&0).unwrap();
        let long = format!("{}.rs", "W".repeat(65));
        for name in [
            &long[..],
            "notes.md",
            "about.txt",
            "compose.caddy.yaml",
            "CLAUDE.md",
            "rust-toolchain.toml",
        ] {
            let file = root.join(name);
            fs::write(&file, "first\nsecond\nthird")?;
            ex.docs
                .push(Document::open(file, std::slice::from_ref(&root))?);
        }
        ex.docs[0].edit(|text| text.push_str(" edited"));
        ex.active = Some(ex.docs.len() - 1);
        let size = [1127, 727];
        render(&mut app, &ctx, size, 0.);
        let out = render(&mut app, &ctx, size, 0.2);
        let close = button_pos(&out, "Close file");
        let more = button_pos(&out, "All open files");
        let ask = button_pos(&out, "Ask in Chat");
        assert!(close.x + 19. < more.x && more.x + 38. < ask.x);
        assert!(out.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Text(t)
            if t.galley.text()=="rust-toolchain.toml" && !t.galley.elided
                && (t.pos.y-close.y).abs() < 12. && s.clip_rect.contains_rect(t.galley.rect.translate(t.pos.to_vec2())))));
        let wrap = label_pos(&out, "Wrap");
        click(&mut app, &ctx, size, wrap);
        assert!(app.explorer[&0].wrap.is_some());
        let out = click(&mut app, &ctx, size, more);
        let item = button_pos(&out, &format!("• {long}"));
        click(&mut app, &ctx, size, item);
        assert_eq!(app.explorer[&0].active, Some(0));
        let size = [790, 570];
        render(&mut app, &ctx, size, 2.);
        let out = render(&mut app, &ctx, size, 2.2);
        let close = button_pos(&out, "Close file");
        let more = button_pos(&out, "All open files");
        let explore = button_pos(&out, "Explore");
        let ask = button_pos(&out, "Ask in Chat");
        assert!(close.x < more.x && more.x < explore.x && explore.x < ask.x);
        let wrap = label_pos(&out, "Wrap");
        let save = label_pos(&out, "Save");
        assert!(save.x > wrap.x + 30. && (save.y - wrap.y).abs() < 2.);
        let out = click(&mut app, &ctx, size, close);
        label_pos(&out, "Keep editing");
        assert!(app.explorer[&0].docs[0].dirty());
    }
    Ok(())
}

#[test]
fn existing_tab_switches_checkout_with_history_and_draft_intact() -> Result<()> {
    let (_dir, profile, source) = workspace::trees::tests::fixture()?;
    let (store, desk) = Store::open(profile.clone())?;
    let mut app = App::new(store, desk);
    app.setup.next_poll = Instant::now() + Duration::from_secs(3600);
    let ctx = Context::default();
    configure(&ctx);
    let size = [1100, 800];
    app.add_folders(vec![source.clone()], &ctx);
    let s = app.desk.session_mut();
    let id = s.id.clone();
    s.history.push(Entry::output("Claude", "Original chat"));
    s.threads[0].id = Some("previous".into());
    s.draft.text = "Draft text".into();
    s.draft.mention(&source.join("file"), &s.folders)?;
    fs::write(source.join("file"), "Uncommitted")?;
    app.desk.sessions.push(model::Session::new(
        vec![source.clone()],
        Route::Single(Provider::Claude),
    ));
    app.desk.open_tabs.push(1);
    assert_eq!(app.shared_roots(0).collect::<Vec<_>>(), [1]);
    render(&mut app, &ctx, size, 0.);
    render(&mut app, &ctx, size, 0.1);
    let out = click_with(
        &mut app,
        &ctx,
        size,
        egui::pos2(100., 19.),
        egui::PointerButton::Secondary,
    );
    click(&mut app, &ctx, size, label_pos(&out, "Switch to worktree…"));
    let out = render(&mut app, &ctx, size, 1.);
    click(&mut app, &ctx, size, label_pos(&out, "Switch to worktree"));
    let deadline = Instant::now() + Duration::from_secs(25);
    while app.trees.busy {
        ensure!(Instant::now() < deadline, "Git operation timed out");
        thread::sleep(Duration::from_millis(20));
        app.messages(&ctx);
    }
    assert!(app.dialog == Dialog::None);
    let tree = workspace::trees::list(&profile)?.remove(0);
    assert!(!app.concurrent_folders());
    drop(app);
    let (_store, desk) = Store::open(profile)?;
    let s = desk.session();
    assert_eq!(s.id, id);
    assert_eq!(s.history[0].body, "Original chat");
    assert!(s.draft.text.starts_with("Draft text") && s.threads[0].id.is_none());
    assert_eq!(s.draft.references[0].1, tree.path.join("file"));
    assert_eq!(s.folders, std::slice::from_ref(&tree.path));
    assert_eq!(fs::read(tree.path.join("file"))?, b"base\n");
    assert_eq!(fs::read(source.join("file"))?, b"Uncommitted");
    Ok(())
}
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn html_editor_preview_keeps_unsaved_source() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let root = project(dir.path(), "pages")?;
    let path = root.join("sample.HTML");
    fs::write(&path, "<h1>Title</h1>")?;
    app.desk.session_mut().folders = vec![root.clone()];
    let ex = app.explorer.get_mut(&0).unwrap();
    let mut doc = Document::open(path.clone(), &[root])?;
    doc.edit(|s| s.push_str("<p>Draft</p>"));
    ex.docs.push(doc);
    ex.active = Some(0);
    app.hide_chat = true;
    app.sidebar = false;
    let size = [1130, 890];
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.2);
    click(&mut app, &ctx, size, button_pos(&out, "Show as web page"));
    assert!(app.dock.browser_selected());
    assert!(app.explorer[&0].docs[0].dirty());
    assert_eq!(fs::read_to_string(path)?, "<h1>Title</h1>");
    Ok(())
}

#[test]
fn tab_menu_is_anchored_below_the_tab_and_reserves_whole_action_rows() -> Result<()> {
    for scheme in [crate::store::Scheme::Dark, crate::store::Scheme::Light] {
        let (dir, mut app, ctx) = app()?;
        app.desk.appearance.scheme = scheme;
        let s = app.desk.session_mut();
        s.folders = vec![model::normalise(dir.path())?];
        s.title = "Checkout redesign".into();
        s.custom_title = true;
        let size = [790, 570];
        render(&mut app, &ctx, size, 0.);
        let out = render(&mut app, &ctx, size, 0.1);
        let at = label_pos(&out, "Checkout redesign");
        click_with(&mut app, &ctx, size, at, egui::PointerButton::Secondary);
        let menu = render(&mut app, &ctx, size, 0.5);
        let captions = [
            "Rename and color…",
            "Switch to worktree…",
            "New session with same folders",
            "Close tab",
        ];
        let rows = captions.map(|caption| label_pos(&menu, caption));
        assert!(rows[0].y > session_tabs::HEIGHT + 8.);
        let h = chrome::MENU_ROW_HEIGHT;
        for (i, pair) in rows.windows(2).enumerate() {
            let gap = if i == 2 { 9. } else { 0. };
            assert!((pair[1].y - pair[0].y - h - gap).abs() < 1.1, "{rows:?}");
        }
        let mut titles = 0;
        for s in &menu.shapes {
            if let egui::Shape::Text(t) = &s.shape {
                if t.galley.text() == "Checkout redesign" {
                    titles += 1;
                }
                if captions.contains(&t.galley.text()) {
                    assert!(!t.galley.elided);
                    assert!(s.clip_rect.contains_rect(t.visual_bounding_rect()));
                }
            }
        }
        assert_eq!(titles, 1, "The session title belongs only on its tab");
    }
    Ok(())
}

#[test]
fn github_clone_returns_to_new_session_without_editing_current_folders() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let root = project(dir.path(), "current")?;
    let cloned = project(dir.path(), "checkout")?;
    app.add_folders(vec![root.clone()], &ctx);
    let size = [790, 570];
    app.open_session_setup();
    render(&mut app, &ctx, size, 0.);
    frame(
        &mut app,
        &ctx,
        size,
        0.1,
        vec![egui::Event::Text("Prototype".into())],
    );
    for t in [1., 3.] {
        let out = render(&mut app, &ctx, size, t);
        click(&mut app, &ctx, size, label_pos(&out, "Clone from GitHub…"));
        render(&mut app, &ctx, size, t + 0.4);
        let out = render(&mut app, &ctx, size, t + 0.5);
        label_pos(&out, "Allow scan");
        assert!(!app.github.busy);
        if t < 2. {
            click(&mut app, &ctx, size, label_pos(&out, "← Back to session"));
        } else {
            app.tx.send(Message::Cloned(Ok(cloned.clone())))?;
            app.messages(&ctx);
        }
        assert!(app.dialog == Dialog::SessionTemplates);
        assert_eq!(app.desk.session().folders, std::slice::from_ref(&root));
        render(&mut app, &ctx, size, t + 0.9);
    }
    let out = render(&mut app, &ctx, size, 5.);
    click(&mut app, &ctx, size, label_pos(&out, "Start session"));
    assert_eq!(app.desk.session().title, "Prototype");
    assert_eq!(app.desk.session().folders, [cloned]);
    Ok(())
}
