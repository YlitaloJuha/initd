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

// The file on screen once the active session has finished opening it.
#[track_caller]
fn opened<'a>(app: &'a mut App, ctx: &Context) -> &'a Document {
    wait_while(app, ctx, |app| {
        let ex = &app.explorer[&app.desk.active];
        ex.loading || ex.active.is_none()
    });
    let ex = &app.explorer[&app.desk.active];
    &ex.docs[ex.active.unwrap()]
}

#[track_caller]
fn check_editor(app: &mut App, ctx: &Context, root: &Path, text: &str) {
    let doc = opened(app, ctx);
    assert_eq!(doc.path, root.join("main.rs"));
    assert_eq!(doc.text(), text);
    let ex = &app.explorer[&app.desk.active];
    assert_eq!(ex.workspace.roots, [root]);
    assert_eq!(ex.workspace.files, [root.join("main.rs")]);
    assert_eq!(ex.docs.len(), 1);
}

#[test]
fn files_read_before_the_window_fill_the_first_frame_of_their_own_folder_only() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let shop = project(dir.path(), "shop")?;
    let attic = project(dir.path(), "attic")?;
    fs::write(attic.join("old.rs"), "")?;
    for (n, read) in [&shop, &attic].into_iter().enumerate() {
        let mut app = open(dir.path().join(format!("store{n}")))?;
        app.desk.session_mut().folders = vec![shop.clone()];
        let (files, go) = workspace::scan_ahead(vec![read.clone()]);
        let (tx, ready) = mpsc::channel();
        tx.send(files.recv()?)?;
        drop(tx);
        app.files = Some((ready, go));
        let ctx = Context::default();
        configure(&ctx);
        let first = render(&mut app, &ctx, [1120, 760], 0.);
        assert_eq!(shows(&first, "main.rs"), n == 0);
        assert_eq!(shows(&first, "Reading folders…"), n == 1);
        assert!(!shows(&first, "old.rs"));
        wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
        let out = render(&mut app, &ctx, [1120, 760], 1.);
        assert!(shows(&out, "main.rs") && !shows(&out, "old.rs"));
    }
    Ok(())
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
        wait_while(&mut app, &ctx, |app| {
            app.notice.is_empty() && app.explorer[&0].jump.is_none()
        });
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
    let mut refused = |name: &str, reason: &str| {
        let error = follow(name).unwrap_err().to_string();
        assert!(error.contains(reason), "{name}: {error}");
    };
    refused("./cart.rs", "Could not find");
    let other = project(&root, "tests")?;
    fs::write(other.join("cart.rs"), "test")?;
    refused("cart.rs", "Several files");
    refused("missing/cart.rs", "Could not find");
    for name in ["private.txt", "private.png"] {
        fs::write(dir.path().join(name), "secret")?;
        refused(&format!("../{name}"), "utside the session folders");
        let full = model::normalise(dir.path())?.join(name);
        refused(&full.display().to_string(), "utside the session folders");
    }
    follow("src/cart.rs")?;
    follow("shop/src/cart.rs")?;
    Ok(())
}

#[test]
fn empty_session_folder_actions_only_appear_in_the_workspace_sidebar() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let check = |app: &mut App, time, visible: bool| {
        let out = render(app, &ctx, [1100, 720], time);
        assert_eq!(count(&out, "Choose folders…"), usize::from(visible));
        if visible {
            assert!(label_pos(&out, "Choose folders…").x < 350.);
        }
        assert_eq!(count(&out, "Clone from GitHub…"), 0);
        for caption in ["Session folders", "All sessions", "Choose session folders…"] {
            assert_eq!(count(&out, caption), 0, "{caption}");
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
    let kept = ("beta/main.rs".to_owned(), keep.join("main.rs"));
    app.desk.session_mut().draft.references =
        vec![("alpha/main.rs".into(), file.clone()), kept.clone()];
    let late = file_io::hold_open(&mut app, &ctx, file.clone(), None)?;
    app.remove_folder(&ctx, &root);
    assert_eq!(app.desk.session().folders, std::slice::from_ref(&keep));
    assert_eq!(app.desk.session().draft.references, [kept]);
    // A file that was still opening stays closed.
    app.tx.send(late)?;
    app.messages(&ctx);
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
    // Nor does a change on disk replace what is unsaved.
    fs::write(b.join("main.rs"), "theirs")?;
    app.refresh(&ctx, 1);
    wait_while(&mut app, &ctx, |app| {
        let ex = &app.explorer[&1];
        ex.stale.is_empty() && ex.docs[0].text() == "beta draft"
    });
    check_editor(&mut app, &ctx, &b, "beta draft");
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
    let out = settled(&mut app, &ctx, size, 0.);
    click(&mut app, &ctx, size, label_pos(&out, "Write a note…"));
    frame(&mut app, &ctx, size, 0.5, typed("Ask about shipping"));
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
    label_pos(&render(&mut app, &ctx, size, 0.6), "Ask about shipping");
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
    let out = settled(&mut app, &ctx, size, 0.);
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
fn enter_in_search_opens_the_session_moved_to() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [990, 650];
    app.desk.session_mut().title = "Cart plan".into();
    for title in ["Cart build", "Notes"] {
        app.new_chat(&ctx, false);
        app.desk.session_mut().title = title.into();
    }
    app.open_palette();
    settled(&mut app, &ctx, size, 0.);
    let out = frame(&mut app, &ctx, size, 0.2, typed("cart"));
    let row = |title| label_pos(&out, &format!("Session   /   {title}")).y;
    assert!(row("Cart build") < row("Cart plan"));
    frame(&mut app, &ctx, size, 0.3, vec![key(Key::ArrowDown)]);
    frame(&mut app, &ctx, size, 0.4, vec![key(Key::Enter)]);
    assert!(app.dialog == Dialog::None && app.desk.active == 0);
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
    let out = settled(&mut app, &ctx, size, 0.);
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
    for text in [
        "2 finished",
        "Files and media   3   ·   main.rs, a.md",
        "Review",
    ] {
        assert!(!shows(&out, text));
    }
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
    let out = settled(&mut app, &ctx, size, 0.);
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
    frame(
        &mut app,
        &ctx,
        size,
        1.2,
        vec![
            egui::Event::Text("Notes for today.md".into()),
            key(Key::Enter),
        ],
    );
    let path = nested.join("Notes for today.md");
    assert!(app.dialog == Dialog::None && path.is_file());
    assert_eq!(fs::read(&path)?, b"");
    assert_eq!(opened(&mut app, &ctx).path, path);
    assert!(app.explorer[&0].workspace.files.contains(&path));
    render(&mut app, &ctx, size, 1.4);
    frame(&mut app, &ctx, size, 1.5, typed("ready"));
    assert_eq!(app.explorer[&0].docs[0].text(), "ready");
    Ok(())
}

#[test]
fn new_file_cannot_overwrite_or_leave_the_session() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = project(dir.path(), "app")?;
    let roots = std::slice::from_ref(&root);
    fs::create_dir(root.join("src"))?;
    for name in [
        "main.rs",
        "",
        "  ",
        ".",
        "..",
        ".git",
        "../outside",
        "src/new.rs",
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
    let out = settled(&mut app, &ctx, size, 0.);
    let pos = label_pos(&out, "north +1");
    click_with(&mut app, &ctx, size, pos, egui::PointerButton::Secondary);
    let out = render(&mut app, &ctx, size, 0.5);
    click(&mut app, &ctx, size, label_pos(&out, "Rename and color…"));
    assert!(matches!(app.dialog, Dialog::EditSession(0)));
    let out = frame(&mut app, &ctx, size, 1., typed("Release"));
    let out = click(&mut app, &ctx, size, pink_swatch(&out));
    click(&mut app, &ctx, size, label_pos(&out, "Save changes"));
    assert_eq!(app.desk.session().name(), "Release");
    let color = app.desk.session().label_color;
    assert!(color.is_some());
    app.open_session_setup();
    render(&mut app, &ctx, size, 2.);
    let out = frame(&mut app, &ctx, size, 2.1, typed("Release"));
    let out = click(&mut app, &ctx, size, pink_swatch(&out));
    let out = click(&mut app, &ctx, size, label_pos(&out, "Use current folders"));
    let out = click(&mut app, &ctx, size, label_pos(&out, "−"));
    click(&mut app, &ctx, size, label_pos(&out, "Save template"));
    assert_eq!(app.desk.session_templates.len(), 1);
    assert!(app.save_now());
    let mut app = restart(app)?;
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
    // Clearing the name brings back the automatic one.
    app.open_label_editor(0);
    render(&mut app, &ctx, size, 5.);
    let all = key_with(Key::A, true, command());
    let clear = vec![all, key(Key::Delete)];
    frame_at_scale(&mut app, &ctx, size, 5.1, clear, 1., command());
    let out = settled(&mut app, &ctx, size, 5.2);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Save changes"));
    assert!(label_pos(&out, "north +1").y < 36.);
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
    settled(&mut app, &ctx, size, 0.);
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
        frame(&mut app, &ctx, size, t, scroll(at, delta));
        let out = render(&mut app, &ctx, size, t + 0.3);
        assert_eq!(label_pos(&out, "+ New template"), pinned);
        assert!(label_pos(&out, "Project number 1").x < at.x - 20. * (n + 1) as f32);
    }
    click(&mut app, &ctx, size, pinned);
    let out = frame(&mut app, &ctx, size, 2.4, typed("Last project"));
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

    // Saving the selected template replaces it, and only it can be deleted.
    let names = |app: &App| {
        let templates = app.desk.session_templates.iter();
        templates.map(|t| t.name.clone()).collect::<Vec<_>>()
    };
    let before = names(&app);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Save template"));
    assert_eq!(names(&app), before);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Delete template…"));
    let out = click(&mut app, &ctx, size, label_pos(&out, "Cancel"));
    let out = click(&mut app, &ctx, size, label_pos(&out, "Delete template…"));
    assert_eq!(names(&app), before);
    click(&mut app, &ctx, size, label_pos(&out, "Confirm delete"));
    assert_eq!(names(&app), before[..15]);
    click(&mut app, &ctx, size, pinned);
    let t = ctx.input(|i| i.time);
    let out = frame(&mut app, &ctx, size, t + 0.1, typed("project NUMBER 3"));
    let out = click(&mut app, &ctx, size, label_pos(&out, "Save template"));
    label_pos(&out, "A template with that name already exists");
    assert_eq!(names(&app), before[..15]);
    Ok(())
}

#[test]
fn mixed_worktree_session_restores_real_paths_and_shared_drafts_stay_separate() -> Result<()> {
    let (dir, profile, source) = workspace::trees::tests::fixture()?;
    let shared = project(dir.path(), "notes")?;
    let mut app = open(profile.clone())?;
    let ctx = Context::default();
    configure(&ctx);
    let size = [1100, 800];
    app.add_folders(vec![source.clone(), shared.clone()], &ctx);
    app.desk.session_mut().draft.text = "Private draft".into();
    let out = settled(&mut app, &ctx, size, 0.);
    click(&mut app, &ctx, size, label_pos(&out, "New chat…"));
    let out = settled(&mut app, &ctx, size, 0.5);
    // The non-Git row also has a disabled isolation button.
    let first = texts(&out)
        .find(|t| t.galley.text() == "Isolate in Git")
        .context("Missing repository choice")?;
    click(&mut app, &ctx, size, first.pos + egui::vec2(6., 6.));
    let out = settled(&mut app, &ctx, size, 1.);
    click(&mut app, &ctx, size, label_pos(&out, "Start new chat"));
    wait_while(&mut app, &ctx, |app| app.trees.busy);
    let linked = workspace::trees::list(&profile)?[0].path.clone();
    assert_eq!(app.desk.session().folders, [linked.clone(), shared.clone()]);
    assert!(app.desk.session().draft.text.is_empty());
    fs::write(linked.join("file"), "pending")?;
    let desk = saved(app)?;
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
    let mut app = open(profile.clone())?;
    let ctx = Context::default();
    configure(&ctx);
    ctx.enable_accesskit();
    let size = [1100, 800];
    app.add_folders(vec![source.clone(), notes.clone()], &ctx);
    app.desk.session_mut().title = "Original".into();
    app.desk.session_mut().custom_title = true;
    let out = settled(&mut app, &ctx, size, 0.);
    let plus = egui::pos2(6. + 218. + 21., label_pos(&out, "Original").y);
    click(&mut app, &ctx, size, plus);
    assert_eq!(app.desk.open_tabs, [0]);
    render(&mut app, &ctx, size, 0.5);
    let out = frame(&mut app, &ctx, size, 0.6, typed("Fix sidebar"));
    click(&mut app, &ctx, size, pink_swatch(&out));
    let out = render(&mut app, &ctx, size, 1.);
    click(&mut app, &ctx, size, label_pos(&out, "Use current folders"));
    let out = render(&mut app, &ctx, size, 1.5);
    let count = |out: &egui::FullOutput, needle: &str| {
        texts(out)
            .filter(|t| t.galley.text().contains(needle))
            .count()
    };
    assert_eq!(count(&out, "Shared with “Original”"), 2);
    assert_eq!(count(&out, "Use worktree"), 1);
    click(&mut app, &ctx, size, label_pos(&out, "Use worktree"));
    let out = render(&mut app, &ctx, size, 2.);
    assert_eq!(count(&out, "Shared with “Original”"), 1);
    let help = label_pos(&out, "Git worktrees");
    let switch = label_pos(&out, "Use worktree");
    frame(&mut app, &ctx, size, 2.1, hover(help));
    let hovered = settled(&mut app, &ctx, size, 3.);
    assert!(count(&hovered, "A worktree gives") > 0);
    click(&mut app, &ctx, size, help);
    frame(&mut app, &ctx, size, 3.5, hover(egui::Pos2::ZERO));
    let out = render(&mut app, &ctx, size, 3.6);
    assert_eq!(count(&out, "A worktree gives"), 0);
    assert_eq!(label_pos(&out, "Use worktree"), switch);
    click(&mut app, &ctx, size, label_pos(&out, "Save template"));
    assert_eq!(app.desk.session_templates.len(), 1);
    assert!(workspace::trees::list(&profile)?.is_empty());
    assert!(app.save_now());
    let mut app = restart(app)?;
    let template = app.desk.session_templates[0].clone();
    assert_eq!(template.worktrees, std::slice::from_ref(&source));
    assert!(template.color.is_some());
    let mut paths = HashSet::new();
    for time in [4., 6.] {
        app.open_session_setup();
        let out = settled(&mut app, &ctx, size, time);
        click(&mut app, &ctx, size, label_pos(&out, "Fix sidebar"));
        let out = render(&mut app, &ctx, size, time + 0.5);
        click(&mut app, &ctx, size, label_pos(&out, "Start session"));
        wait_while(&mut app, &ctx, |app| app.trees.busy);
        let s = app.desk.session();
        assert_eq!(s.title, "Fix sidebar");
        assert_eq!(s.label_color, template.color);
        assert_eq!(s.folders[1], notes);
        assert_ne!(s.folders[0], source);
        assert!(paths.insert(s.folders[0].clone()));
        assert_eq!(app.desk.session_templates[0].folders[0], source);
    }
    let trees = workspace::trees::list(&profile)?;
    assert_eq!(trees.len(), paths.len());
    for tree in trees {
        assert!(paths.remove(&tree.path), "unexpected checkout {tree:?}");
        assert_eq!(tree.source, source);
        assert!(tree.branch.contains("-fix-sidebar-"));
        tree.verify()?;
    }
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
    let out = frame(&mut app, &ctx, size, 0.2, typed("Prototype"));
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
    // A token typed for one server must never go to another.
    let below = egui::vec2(0., 20.);
    let out = settled(&mut app, &ctx, size, 10.);
    let out = click(&mut app, &ctx, size, label_pos(&out, "GitLab"));
    let token = label_pos(&out, "Personal access or API token") + below;
    let server = label_pos(&out, "Server URL (HTTPS)") + below;
    click(&mut app, &ctx, size, token);
    let out = frame(&mut app, &ctx, size, 13., typed("secret"));
    assert!(mentions(&out, "•"));
    click(&mut app, &ctx, size, server);
    frame(&mut app, &ctx, size, 14., typed("x"));
    let out = render(&mut app, &ctx, size, 14.1);
    assert!(!shows(&out, "https://gitlab.com") && !mentions(&out, "•"));
    click(&mut app, &ctx, size, label_pos(&out, "← Back to session"));
    let out = render(&mut app, &ctx, size, 15.);
    click(&mut app, &ctx, size, label_pos(&out, "Start session"));
    assert_eq!(app.desk.session().title, "Prototype");
    assert_eq!(app.desk.session().folders, [root]);
    Ok(())
}

#[test]
fn automation_worktree_is_reused_and_never_falls_back_to_source() -> Result<()> {
    let (dir, profile, source) = workspace::trees::tests::fixture()?;
    let shared = project(dir.path(), "notes")?;
    let mut app = open(profile.clone())?;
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
    wait_while(&mut app, &ctx, |app| app.trees.busy);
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
    let mut restored = restart(app)?;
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
    let out = settled(&mut app, &ctx, size, 0.);
    let at = label_pos(&out, "First project");
    click_with(&mut app, &ctx, size, at, egui::PointerButton::Secondary);
    let menu = render(&mut app, &ctx, size, 0.5);
    click(&mut app, &ctx, size, label_pos(&menu, "Close tab"));
    assert_eq!(app.desk.open_tabs, [1]);
    assert_eq!(app.desk.active, 1);
    assert_eq!(app.desk.sessions[0].draft.text, "keep this draft");
    // Closing the tab in use moves to the one that takes its place.
    for _ in 0..2 {
        app.new_chat(&ctx, false);
    }
    app.activate(&ctx, 2);
    app.close_tab(&ctx, 2);
    assert_eq!(
        (app.desk.open_tabs.as_slice(), app.desk.active),
        (&[1, 3][..], 3)
    );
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
fn removing_the_first_folder_rebases_a_reference_in_the_next_one() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let first = project(dir.path(), "notes")?;
    let second = project(dir.path(), "shop")?;
    let file = second.join("main.rs");
    let s = app.desk.session_mut();
    s.folders = vec![first.clone(), second];
    s.draft.mention(&file, &s.folders)?;
    s.draft.mention(&file, &s.folders)?;
    app.remove_folder(&ctx, &first);
    let s = app.desk.session();
    assert_eq!(s.draft.text, "`main.rs` `main.rs` ");
    assert_eq!(s.draft.references.len(), 1);
    assert_eq!(s.draft.inputs(), [file]);
    Ok(())
}

#[test]
fn a_checkout_switch_updates_the_displayed_path_and_keeps_unrelated_text() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let notes = project(dir.path(), "notes")?;
    let source = project(dir.path(), "shop")?;
    let parent = dir.path().join("linked");
    fs::create_dir(&parent)?;
    let other = project(&parent, "cart review")?;
    let before = source.join("main.rs");
    let after = other.join("main.rs");
    let old = vec![notes.clone(), source];
    let new = vec![notes, other];
    let s = app.desk.session_mut();
    s.folders = old.clone();
    let original = model::at_reference(&before, &s.folders).unwrap();
    let unrelated = format!("{original}.bak");
    s.draft.add_reference(original.clone(), before.clone());
    s.draft.mention(&before, &s.folders)?;
    s.draft.text.push_str(&unrelated);
    // It is the same file with a line number, in brackets or in a script without spaces.
    let near = |name: &str| {
        format!(" {name}:12 ({name}) {name}'s {name}(12,5) {name}の3行目 {name}-tiedosto")
    };
    s.draft.text.push_str(&near(&original));
    let switched = trees::Outcome::Switched(s.id.clone(), old, new.clone());
    app.tree_result(&ctx, Ok(switched));
    let desk = saved(app)?;
    let s = desk.session();
    assert_eq!(s.folders, new);
    let absolute = format!("@\"{}\"", rank::shown(&after));
    let relative = format!("`{}`", Path::new("cart review").join("main.rs").display());
    let near = near(&absolute);
    assert_eq!(
        s.draft.text,
        format!("{absolute} {relative} {unrelated}{near}")
    );
    assert_eq!(s.draft.inputs(), [after]);
    Ok(())
}

#[test]
fn existing_tab_switches_checkout_with_history_and_draft_intact() -> Result<()> {
    let (_dir, profile, source) = workspace::trees::tests::fixture()?;
    let mut app = open(profile.clone())?;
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
    settled(&mut app, &ctx, size, 0.);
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
    wait_while(&mut app, &ctx, |app| app.trees.busy);
    assert!(app.dialog == Dialog::None);
    let tree = workspace::trees::list(&profile)?.remove(0);
    assert!(!app.concurrent_folders());
    let desk = saved(app)?;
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
fn html_editor_preview_shows_and_keeps_unsaved_source() -> Result<()> {
    use std::io::{Read, Write};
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
    let out = render(&mut app, &ctx, size, 1.);
    let address = texts(&out)
        .find_map(|t| t.galley.text().strip_prefix("http://"))
        .context("Missing preview address")?;
    let (host, page) = address.split_once('/').unwrap();
    let mut socket = std::net::TcpStream::connect(host)?;
    socket.set_read_timeout(Some(Duration::from_secs(25)))?;
    write!(socket, "GET /{page} HTTP/1.1\r\nHost: {host}\r\n\r\n")?;
    let mut served = String::new();
    socket.read_to_string(&mut served)?;
    assert!(served.ends_with("\r\n\r\n<h1>Title</h1><p>Draft</p>"));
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
        let out = settled(&mut app, &ctx, size, 0.);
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
    frame(&mut app, &ctx, size, 0.1, typed("Prototype"));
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

/// The rows that light up, by the color of their edge.
fn lit(out: &egui::FullOutput) -> Vec<Color32> {
    let edges = out.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Rect(r) if r.rect.width() == 2.5 && r.rect.height() == 25. => Some(r.fill),
        _ => None,
    });
    edges.collect()
}

#[test]
fn a_refresh_keeps_open_folders_and_lights_up_what_is_new() -> Result<()> {
    const SIZE: [u32; 2] = [1120, 760];
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let root = project(dir.path(), "shop")?;
    let src = project(&root, "src")?;
    fs::write(src.join("cart.rs"), "cart")?;
    app.add_folders(vec![root.clone()], &ctx);
    let ready = |app: &mut App| {
        wait_while(app, &ctx, |app| {
            let ex = &app.explorer[&0];
            ex.loading || !ex.pending.is_empty()
        });
    };
    ready(&mut app);
    let out = settled(&mut app, &ctx, SIZE, 0.);
    click(&mut app, &ctx, SIZE, label_pos(&out, "src"));
    ready(&mut app);
    let out = settled(&mut app, &ctx, SIZE, 1.);
    let rows = |out: &egui::FullOutput| ["src", "cart.rs"].map(|name| label_pos(out, name));
    let before = rows(&out);
    assert!(lit(&out).is_empty());

    fs::write(src.join("total.rs"), "total")?;
    let refresh = button_pos(&out, "Refresh folders and changes");
    let out = before_news(&mut app, |app| click(app, &ctx, SIZE, refresh));
    // The chat can show "Reading folders…" at the same time. Check the
    // positions of the folder and its visible file in the sidebar itself.
    assert!(app.explorer[&0].loading);
    assert_eq!(rows(&out), before);
    ready(&mut app);
    let now = ctx.input(|i| i.time);
    let out = render(&mut app, &ctx, SIZE, now + 0.01);
    assert!(shows(&out, "cart.rs") && !shows(&out, "Loading…"));
    ready(&mut app);
    let out = render(&mut app, &ctx, SIZE, now + 0.02);
    label_pos(&out, "total.rs");
    assert_eq!(lit(&out).len(), 1);
    // The folder stands for the file once it is closed.
    let out = click(&mut app, &ctx, SIZE, label_pos(&out, "src"));
    assert!(!shows(&out, "total.rs") && lit(&out).len() == 1);
    let out = settled(&mut app, &ctx, SIZE, now + 3.);
    assert!(lit(&out).is_empty());

    // A folder that is gone goes without a word.
    click(&mut app, &ctx, SIZE, label_pos(&out, "src"));
    fs::remove_dir_all(&src)?;
    app.refresh(&ctx, 0);
    ready(&mut app);
    settled(&mut app, &ctx, SIZE, now + 5.);
    ready(&mut app);
    let out = settled(&mut app, &ctx, SIZE, now + 6.);
    assert!(
        !shows(&out, "src") && app.notice.is_empty(),
        "{}",
        app.notice
    );
    Ok(())
}

#[test]
fn outdated_lists_follow_the_workspace_to_another_chat() -> Result<()> {
    const SIZE: [u32; 2] = [1120, 760];
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let root = project(dir.path(), "shop")?;
    let src = project(&root, "src")?;
    fs::write(src.join("cart.rs"), "cart")?;
    let ready = |app: &mut App| {
        wait_while(app, &ctx, |app| {
            let ex = &app.explorer[&app.desk.active];
            ex.loading || !ex.pending.is_empty()
        });
    };
    let later = |app: &mut App, n: usize| {
        let mut out = None;
        for _ in 0..n {
            let t = ctx.input(|i| i.time);
            out = Some(render(app, &ctx, SIZE, t + 0.1));
            ready(app);
        }
        out.unwrap()
    };
    app.add_folders(vec![root.clone()], &ctx);
    ready(&mut app);
    let out = later(&mut app, 3);
    click(&mut app, &ctx, SIZE, label_pos(&out, "src"));
    let out = later(&mut app, 3);
    label_pos(&out, "cart.rs");
    // Another tab is in front while the turn ends.
    app.show_tab(&ctx, Tab::Sessions);
    later(&mut app, 2);
    fs::write(src.join("total.rs"), "total")?;
    fs::remove_file(src.join("cart.rs"))?;
    app.refresh(&ctx, 0);
    ready(&mut app);
    later(&mut app, 2);
    app.new_chat(&ctx, true);
    let out = later(&mut app, 20);
    assert!(shows(&out, "total.rs") && !shows(&out, "cart.rs"));
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_read_is_not_asked_for_on_every_frame() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    const SIZE: [u32; 2] = [1120, 760];
    let (dir, mut app, ctx) = app()?;
    let root = project(dir.path(), "shop")?;
    let locked = project(&root, "locked")?;
    let ready = |app: &mut App| {
        wait_while(app, &ctx, |app| {
            let ex = &app.explorer[&0];
            ex.loading || !ex.pending.is_empty()
        })
    };
    app.add_folders(vec![root.clone()], &ctx);
    ready(&mut app);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000))?;
    let out = settled(&mut app, &ctx, SIZE, 1.);
    click(&mut app, &ctx, SIZE, label_pos(&out, "locked"));
    let mut asked = 0;
    for _ in 0..60 {
        let t = ctx.input(|i| i.time);
        render(&mut app, &ctx, SIZE, t + 0.05);
        asked += usize::from(!app.explorer[&0].pending.is_empty());
        ready(&mut app);
    }
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755))?;
    assert!(asked <= 1, "asked {asked} times");
    Ok(())
}

#[test]
fn an_open_folder_that_became_a_file_goes_quietly() -> Result<()> {
    const SIZE: [u32; 2] = [1120, 760];
    let (dir, mut app, ctx) = app()?;
    let root = project(dir.path(), "shop")?;
    let src = project(&root, "src")?;
    let sub = project(&src, "aaa")?;
    let later = |app: &mut App, n: usize| {
        let mut out = None;
        for _ in 0..n {
            let t = ctx.input(|i| i.time);
            out = Some(render(app, &ctx, SIZE, t + 0.1));
            wait_while(app, &ctx, |app| {
                let ex = &app.explorer[&0];
                ex.loading || !ex.pending.is_empty()
            });
        }
        out.unwrap()
    };
    app.add_folders(vec![root.clone()], &ctx);
    let out = later(&mut app, 3);
    click(&mut app, &ctx, SIZE, label_pos(&out, "src"));
    let out = later(&mut app, 3);
    click(&mut app, &ctx, SIZE, label_pos(&out, "aaa"));
    later(&mut app, 3);
    fs::remove_dir_all(&sub)?;
    fs::write(&sub, "now a file")?;
    app.refresh(&ctx, 0);
    later(&mut app, 5);
    assert!(app.notice.is_empty(), "{}", app.notice);
    Ok(())
}

#[test]
fn the_count_of_indexed_files_moves_under_reduce_motion() -> Result<()> {
    const SIZE: [u32; 2] = [1120, 760];
    let (dir, mut app, ctx) = app()?;
    app.desk.appearance.reduce_motion = true;
    let root = project(dir.path(), "shop")?;
    let body: String = (0..400)
        .map(|n| format!("fn f{n}() {{ g{n}(); }}\n"))
        .collect();
    for n in 0..1500 {
        fs::write(root.join(format!("f{n}.rs")), &body)?;
    }
    app.desk.session_mut().folders = vec![root];
    app.explore_code(crate::intelligence::Mode::Definitions, "f1".into());
    let out = settled(&mut app, &ctx, SIZE, 0.1);
    click(&mut app, &ctx, SIZE, label_pos(&out, "Index this session"));
    let (mut out, start) = (None, ctx.input(|i| i.time));
    for n in 1..6 {
        out = Some(render(&mut app, &ctx, SIZE, start + 0.2 * f64::from(n)));
    }
    assert!(
        app.explorer[&0].code.starting().is_some(),
        "the index was too quick"
    );
    let wait = out.unwrap().viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    assert!(wait < Duration::from_secs(1), "next frame in {wait:?}");
    Ok(())
}

#[test]
fn a_running_refresh_is_said_in_words() -> Result<()> {
    const SIZE: [u32; 2] = [1120, 760];
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let root = project(dir.path(), "shop")?;
    app.add_folders(vec![root], &ctx);
    app.desk.session_mut().note("Earlier talk", false);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    let names = |out: &egui::FullOutput| {
        let tree = out.platform_output.accesskit_update.as_ref().unwrap();
        let both = tree.nodes.iter().flat_map(|(_, n)| [n.label(), n.value()]);
        let mut names: Vec<String> = both.flatten().map(str::to_owned).collect();
        names.sort();
        names
    };
    let idle = names(&settled(&mut app, &ctx, SIZE, 1.));
    app.explorer.get_mut(&0).unwrap().loading = true;
    render(&mut app, &ctx, SIZE, 2.);
    let busy = names(&settled(&mut app, &ctx, SIZE, 3.));
    assert_ne!(idle, busy);
    Ok(())
}

#[test]
fn the_index_button_shows_work_only_while_it_works() -> Result<()> {
    const SIZE: [u32; 2] = [1120, 760];
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let root = project(dir.path(), "shop")?;
    app.desk.session_mut().folders = vec![root];
    render(&mut app, &ctx, SIZE, 0.);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    let grids = |out: &egui::FullOutput| {
        let grid = |s: &egui::Shape| matches!(s, egui::Shape::Mesh(m) if m.vertices.len() == 64);
        out.shapes.iter().filter(|s| grid(&s.shape)).count()
    };
    let out = settled(&mut app, &ctx, SIZE, 1.);
    assert_eq!(grids(&out), 0);
    let at = button_pos(&out, "Code index · Indexing off");
    tap(&mut app, &ctx, SIZE, at, egui::PointerButton::Primary);
    let t = ctx.input(|i| i.time);
    let out = render(&mut app, &ctx, SIZE, t + 0.2);
    assert!(app.explorer[&0].code.service.is_none());
    assert_eq!(grids(&out), 0);
    Ok(())
}

#[test]
fn a_file_that_the_reply_changed_again_lights_up() -> Result<()> {
    const SIZE: [u32; 2] = [1120, 760];
    let (dir, mut app, ctx) = app()?;
    let root = project(dir.path(), "shop")?;
    app.add_folders(vec![root.clone()], &ctx);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    app.desk.session_mut().touched = vec![root.join("main.rs")];
    // There is no Git here, and the name is an old one.
    app.touch(0);
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    let now = ctx.input(|i| i.time);
    assert_eq!(lit(&render(&mut app, &ctx, SIZE, now + 0.01)).len(), 1);
    // Only once.
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    assert!(lit(&render(&mut app, &ctx, SIZE, now + 5.)).is_empty());
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_reply_without_changes_lights_nothing() -> Result<()> {
    use super::background::{idle, send, stand_in, until};
    const SIZE: [u32; 2] = [1120, 760];
    let (_f, dir, mut app, ctx) = stand_in()?;
    let root = project(dir.path(), "shop")?;
    app.desk.session_mut().folders = vec![root.clone()];
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    let mut reply = Entry::output("Claude", "Done");
    reply.files.push(root.join("main.rs"));
    let s = app.desk.session_mut();
    s.history.push(asked("You", "Change main.rs"));
    s.history.push(reply);
    settled(&mut app, &ctx, SIZE, 10.);
    for text in ["Why?", "And then?"] {
        send(&mut app, &ctx, Provider::Claude, text)?;
        until(&mut app, &ctx, idle);
        assert!(app.desk.session().history.last().unwrap().files.is_empty());
        wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
        let now = ctx.input(|i| i.time);
        assert_eq!(
            lit(&render(&mut app, &ctx, SIZE, now + 0.01)).len(),
            0,
            "{text}"
        );
        settled(&mut app, &ctx, SIZE, now + 10.);
    }
    Ok(())
}

#[test]
fn two_replies_during_one_scan_both_light_up() -> Result<()> {
    const SIZE: [u32; 2] = [1120, 760];
    let mut seen = vec![];
    for same in [true, false] {
        let (dir, mut app, ctx) = app()?;
        let root = project(dir.path(), "shop")?;
        let web = project(dir.path(), "web")?;
        fs::write(root.join("total.rs"), "total")?;
        app.add_folders(vec![root.clone()], &ctx);
        wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
        app.desk.new_session(true);
        let other = if same { root.clone() } else { web };
        app.desk.sessions[1].folders = vec![other.clone()];
        app.desk.show_session(0);
        settled(&mut app, &ctx, SIZE, 1.);
        app.desk.sessions[0].touched = vec![root.join("main.rs")];
        app.touch(0);
        app.refresh(&ctx, 0);
        let name = if same { "total.rs" } else { "main.rs" };
        app.desk.sessions[1].touched = vec![other.join(name)];
        app.touch(1);
        app.refresh(&ctx, 1);
        wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
        let now = ctx.input(|i| i.time);
        seen.push(lit(&render(&mut app, &ctx, SIZE, now + 0.01)).len());
    }
    assert_eq!(seen, [2, 1]);
    Ok(())
}

#[cfg(unix)]
#[test]
fn an_unreadable_folder_brings_no_notice_back() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    const SIZE: [u32; 2] = [1120, 760];
    let (dir, mut app, ctx) = app()?;
    let root = project(dir.path(), "shop")?;
    let locked = project(&root, "locked")?;
    app.add_folders(vec![root.clone()], &ctx);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000))?;
    let later = |app: &mut App| {
        for _ in 0..4 {
            let t = ctx.input(|i| i.time);
            render(app, &ctx, SIZE, t + 0.1);
            wait_while(app, &ctx, |app| {
                let ex = &app.explorer[&0];
                ex.loading || !ex.pending.is_empty()
            });
        }
    };
    later(&mut app);
    let out = settled(&mut app, &ctx, SIZE, 1.);
    click(&mut app, &ctx, SIZE, label_pos(&out, "locked"));
    later(&mut app);
    let mut notes = vec![];
    for _ in 0..2 {
        app.notice.clear();
        app.refresh(&ctx, 0);
        later(&mut app);
        notes.push(app.notice.clone());
    }
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755))?;
    assert!(notes.iter().all(String::is_empty), "{notes:?}");
    Ok(())
}
