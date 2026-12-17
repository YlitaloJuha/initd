use super::*;
use crate::{model::Subsession, provider::Signal, store::Scheme};

pub(super) fn example(app: &mut App, ctx: &Context, root: &Path) -> Result<()> {
    let root = root.join("initd");
    std::fs::create_dir_all(&root)?;
    let root = model::normalise(&root)?;
    let s = app.desk.session_mut();
    s.title = "Flick artwork".into();
    s.folders = vec![root.clone()];
    app.explorer
        .get_mut(&0)
        .unwrap()
        .workspace
        .repos
        .push(workspace::Repo {
            root: root.clone(),
            branch: "main".into(),
            tracking: Default::default(),
            changes: Default::default(),
            error: None,
        });
    let mut q = Entry::output(
        "You  ·  Claude",
        "Keep the original Flick as the app icon. Where should the other designs go?",
    );
    q.input = true;
    for (size, art) in [
        ("128x128", "flick-app-icon.png"),
        ("32x32@2x", "flick-sidebar.png"),
        ("256x256", "flick-welcome.png"),
    ] {
        let path = root.join(format!("Flick-{size}.png"));
        let src = std::env::var_os("INITD_STACK_ART")
            .map(|dir| PathBuf::from(dir).join(art))
            .unwrap_or_else(|| PathBuf::from(format!("assets/initd.iconset/icon_{size}.png")));
        std::fs::copy(src, &path)?;
        q.files.push(path);
    }
    let mut reply = Entry::output(
        "Claude",
        "**Flick** stays on the welcome screen and in the app icon. The terminal and agent buttons use the smaller variants.\n\nThe active provider now appears beside its model name. The model picker uses the same icons.",
    );
    reply.files = q.files.clone();
    s.history.push(q);
    s.history.push(reply);
    let mut q = Entry::output(
        "You  ·  Claude",
        "Can you show all the files and agents while I read?",
    );
    q.input = true;
    q.files.push(root.join("Flick-128x128.png"));
    s.history.push(q);
    let mut reply = Entry::output(
        "Claude",
        "The stack follows the current message. Select a thumbnail to open the preview, or choose **Go to message** to jump back.\n\nThe agent cards show which tasks are still running.\n\n```rust\nlet name = \"Flick\";\nprintln!(\"Hello, {name}!\");\n```",
    );
    for name in ["theme.rs", "art.rs", "notes.md", "chat.rs"] {
        let path = root.join(name);
        std::fs::write(
            &path,
            "use super::*;\n\nfn main() {\n    println!(\"Hello, Flick!\");\n}\n",
        )?;
        reply.files.push(path);
    }
    s.history.push(reply);
    let p = Provider::Claude;
    let job = Job::replay(
        Route::Single(p),
        vec![
            (p, Signal::Activity("Reviewing".into())),
            (
                p,
                Signal::Agent {
                    id: "a".into(),
                    description: "Layout".into(),
                    status: "running".into(),
                },
            ),
        ],
        Duration::from_secs(12),
        s,
        ctx,
    );
    app.jobs.insert(0, job);
    s.subsessions.push_back(Subsession {
        provider: Provider::Codex,
        id: "b".into(),
        description: "Icons".into(),
        status: "completed".into(),
    });
    app.sidebar = false;
    Ok(())
}

#[test]
fn preview_session_files_and_agents() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    example(&mut app, &ctx, dir.path())?;
    let size = [1440, 900];
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    assert_eq!(app.stack_counts(), (3, 11));
    let point = label_pos(&out, "chat.rs");
    assert!(point.x > 1250.);
    click(&mut app, &ctx, size, point);
    assert!(app.dialog == Dialog::Stack);
    let out = render(&mut app, &ctx, size, 0.7);
    label_pos(&out, "11 / 11");
    let out = click(&mut app, &ctx, size, label_pos(&out, "Previous"));
    label_pos(&out, "10 / 11");
    click(&mut app, &ctx, size, label_pos(&out, "Go to message"));
    assert!(app.dialog == Dialog::None && !app.sidebar);
    let out = render(&mut app, &ctx, size, 1.8);
    let a = label_pos(&out, "Layout");
    let out = click(&mut app, &ctx, size, a);
    label_pos(&out, "Agents");
    assert!(!app.sidebar);
    Ok(())
}

#[test]
fn light_and_dark_are_per_context_and_saved() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    app.desk.appearance.scheme = Scheme::Light;
    app.desk.appearance.theme = 2;
    app.desk.appearance.chat_size = 17;
    app.desk.appearance.code_size = 15;
    app.desk.appearance.agents = false;
    render(&mut app, &ctx, [790, 570], 0.);
    assert!(colors().light && !ctx.style().visuals.dark_mode);
    assert!(app.save_now());
    drop(app);
    let (_store, desk) = Store::open(dir.path().join("store"))?;
    assert_eq!(desk.appearance.chat_size, 17);
    assert_eq!(desk.appearance.code_size, 15);
    assert_eq!(desk.appearance.scheme, Scheme::Light);
    assert!(!desk.appearance.agents);
    Ok(())
}

fn many_files(app: &mut App, root: &Path) {
    let session = app.desk.session_mut();
    session.folders = vec![root.into()];
    for n in 0..200 {
        let mut reply = Entry::output(
            "Claude",
            format!(
                "Reviewed **file {n}** and its `README`.\n\n{}",
                "More text for the scrolling test. ".repeat(20)
            ),
        );
        reply.files.push(root.join(format!("p{n}.rs")));
        reply.work = Some(model::Work {
            secs: 5,
            steps: vec![(false, "Checked the file".into())],
        });
        session.history.push(reply);
    }
    app.sidebar = false;
}

fn scroll(pos: egui::Pos2, delta: f32) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., delta),
            modifiers: Default::default(),
        },
    ]
}

#[test]
fn scroll_the_chat_over_a_card_and_follow_a_new_file_after_reading_history() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    many_files(&mut app, dir.path());
    let size = [1440, 900];
    for i in 0..4 {
        render(&mut app, &ctx, size, i as f64 * 0.1);
    }
    let out = render(&mut app, &ctx, size, 0.5);
    assert_eq!(app.stack_counts(), (1, 200));
    assert!(app.stacks.at_bottom);
    let at = label_pos(&out, "p199.rs");
    assert!(at.x > 1200.);
    for i in 0..12 {
        frame(
            &mut app,
            &ctx,
            size,
            0.6 + i as f64 * 0.05,
            scroll(at, 110.),
        );
    }
    render(&mut app, &ctx, size, 1.8);
    assert!(!app.stacks.at_bottom);
    let reading = app.stacks.reading;
    let mut reply = Entry::output("Claude", "New output");
    reply.files.push(dir.path().join("new.rs"));
    app.desk.session_mut().history.push(reply);
    let out = render(&mut app, &ctx, size, 1.95);
    assert_eq!(app.stacks.reading, reading);
    assert!(app.stacks.new_file);
    click(&mut app, &ctx, size, label_pos(&out, "New file"));
    render(&mut app, &ctx, size, 2.7);
    assert!(app.stacks.at_bottom && !app.stacks.new_file);
    app.stacks.jump = Some(2);
    render(&mut app, &ctx, size, 2.9);
    render(&mut app, &ctx, size, 3.8);
    assert!(app.show_history[&0] >= 199);
    assert!(app.stacks.reading.is_some_and(|n| n < 6));
    Ok(())
}

#[test]
#[ignore = "Compare CPU layout and tessellation with and without the stacks"]
fn stack_scroll_cost() -> Result<()> {
    for visible in [false, true] {
        let (dir, mut app, ctx) = app()?;
        many_files(&mut app, dir.path());
        app.desk.appearance.agents = visible;
        app.desk.appearance.thumbnails = visible;
        let size = [2038, 1200];
        let mut times = vec![];
        for i in 0..150 {
            let input = scroll(egui::pos2(1080., 640.), if i < 80 { 52. } else { -52. });
            let t = Instant::now();
            let out = frame_at_scale(
                &mut app,
                &ctx,
                size,
                i as f64 / 120.,
                input,
                2.,
                egui::Modifiers::NONE,
            );
            let shapes = ctx.tessellate(out.shapes, out.pixels_per_point);
            if i >= 10 {
                times.push(t.elapsed());
            }
            assert!(shapes.len() < 1500);
            if i == 70 {
                assert!(!app.stacks.at_bottom);
            }
        }
        times.sort();
        println!(
            "200 files · stacks visible {visible} · median {:?} · p95 {:?}",
            times[70], times[132]
        );
    }
    Ok(())
}

#[test]
fn restored_attachments_and_completed_work_are_visible_in_a_chat_with_no_jobs() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    // Optionally replay just the file and work metadata from an exported
    // session. The temporary app never opens the original store or queue.
    if let Some(path) = std::env::var_os("INITD_STACK_FIXTURE") {
        #[derive(serde::Deserialize)]
        struct Snapshot {
            roots: Vec<PathBuf>,
            media: PathBuf,
            entries: Vec<Entry>,
        }
        let data: Snapshot = serde_json::from_slice(&std::fs::read(path)?)?;
        app.store.media = model::normalise(&data.media)?;
        let s = app.desk.session_mut();
        s.folders = data.roots;
        s.history = data.entries;
    } else {
        let root = model::normalise(dir.path())?;
        let path = app.store.media.join("example.png");
        std::fs::copy("assets/initd.iconset/icon_128x128.png", &path)?;
        let s = app.desk.session_mut();
        s.folders = vec![root.clone()];
        let mut input = Entry::output("You", "What changed?");
        input.input = true;
        input.files.push(path);
        s.history.push(input);
        for n in 0..2 {
            let mut answer = Entry::output("Claude", "Finished.");
            answer.files.push(root.join("example.rs"));
            answer.work = Some(model::Work {
                secs: 5,
                steps: vec![(false, format!("Edited file {n}"))],
            });
            s.history.push(answer);
        }
    }
    let entries = &app.desk.session().history;
    let count = entries.iter().map(|e| e.files.len()).sum::<usize>();
    let pictures = entries
        .iter()
        .flat_map(|e| &e.files)
        .filter(|p| paint::is_image(p))
        .cloned()
        .collect::<Vec<_>>();
    assert!(!pictures.is_empty());
    let size = [2038, 1200];
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let output = frame_at_scale(
            &mut app,
            &ctx,
            size,
            ctx.input(|i| i.time) + 0.03,
            vec![],
            2.,
            egui::Modifiers::NONE,
        );
        assert!(app.jobs.is_empty());
        assert_eq!(app.stack_counts(), (1, count));
        if pictures
            .iter()
            .all(|p| matches!(app.paint.thumbnail(p, &ctx, &app.tx), Ok(Some(_))))
        {
            label_pos(&output, "Finished");
            break;
        }
        ensure!(
            Instant::now() < deadline,
            "Saved thumbnails did not all become available"
        );
        thread::sleep(Duration::from_millis(12));
    }
    app.show_stack(&ctx, stacks::Kind::Agents);
    let t = ctx.input(|i| i.time);
    let draw = |app: &mut App, time| {
        frame_at_scale(app, &ctx, size, time, vec![], 2., egui::Modifiers::NONE)
    };
    draw(&mut app, t + 0.1); // The modal measures its contents first.
    let output = draw(&mut app, t + 0.2);
    label_pos(&output, "Go to message");
    println!(
        "Restored {count} files, {} pictures, one completed provider",
        pictures.len()
    );
    Ok(())
}
