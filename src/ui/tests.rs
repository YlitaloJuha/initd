//! Exercise the real panels without launching a window or sending system
//! input. Only the opt-in signed-in tests submit prompts to providers.
use super::*;
#[cfg(unix)]
mod background;
use egui::{
    ColorImage, TextureId,
    epaint::{ImageData, Primitive},
};
use std::collections::HashMap;

fn app() -> Result<(tempfile::TempDir, App, Context)> {
    let dir = tempfile::tempdir()?;
    let (store, desk) = Store::open(dir.path().join("store"))?;
    let ctx = Context::default();
    configure(&ctx);
    let mut app = App::new(store, desk);
    app.setup.next_poll = Instant::now() + Duration::from_secs(3600);
    app.explorer.entry(0).or_default();
    Ok((dir, app, ctx))
}
fn render(app: &mut App, ctx: &Context, size: [u32; 2], time: f64) -> egui::FullOutput {
    frame(app, ctx, size, time, vec![])
}
fn frame(
    app: &mut App,
    ctx: &Context,
    size: [u32; 2],
    time: f64,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    frame_at_scale(app, ctx, size, time, events, 1.)
}
fn frame_at_scale(
    app: &mut App,
    ctx: &Context,
    size: [u32; 2],
    time: f64,
    events: Vec<egui::Event>,
    scale: f32,
) -> egui::FullOutput {
    let bounds =
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0] as f32, size[1] as f32));
    let mut input = egui::RawInput {
        screen_rect: Some(bounds),
        time: Some(time),
        events,
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(scale);
    ctx.run(input, |ctx| app.render(ctx))
}
// Exercise the real popup widgets and hit regions in an in-memory egui
// context. No window, OS input or provider process is involved.
fn label_pos(out: &egui::FullOutput, caption: &str) -> egui::Pos2 {
    label_below(out, caption, 0.)
}
fn label_below(out: &egui::FullOutput, caption: &str, top: f32) -> egui::Pos2 {
    out.shapes
        .iter()
        .rev()
        .find_map(|s| {
            if let egui::Shape::Text(t) = &s.shape
                && t.galley.text() == caption
                && t.pos.y >= top
            {
                let rect = egui::Rect::from_min_size(t.pos, t.galley.size());
                assert!(s.clip_rect.contains(rect.center()), "{caption} is clipped");
                Some(rect.center())
            } else {
                None
            }
        })
        .unwrap_or_else(|| {
            let visible = out
                .shapes
                .iter()
                .filter_map(|s| {
                    if let egui::Shape::Text(t) = &s.shape {
                        Some((t.galley.text(), t.pos))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            panic!("Missing label {caption} in {visible:?}")
        })
}
fn click(app: &mut App, ctx: &Context, size: [u32; 2], p: egui::Pos2) -> egui::FullOutput {
    let t = ctx.input(|i| i.time);
    for (i, pressed) in [true, false].into_iter().enumerate() {
        frame(
            app,
            ctx,
            size,
            t + 0.07 * (i + 1) as f64,
            vec![
                egui::Event::PointerMoved(p),
                egui::Event::PointerButton {
                    pos: p,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    render(app, ctx, size, t + 0.27)
}
#[test]
fn original_frame_routes_and_queue_controls_work_at_vm_size() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let project = dir.path().join("demo");
    std::fs::create_dir(&project)?;
    app.desk.session_mut().folders = vec![project.clone()];
    let size = [790, 570];
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.12);
    let menu = click(&mut app, &ctx, size, label_pos(&out, "Claude"));
    let out = click(&mut app, &ctx, size, label_pos(&menu, "Codex"));
    assert_eq!(
        app.desk.session().order.route,
        Route::Single(Provider::Codex)
    );
    let menu = click(&mut app, &ctx, size, label_pos(&out, "Sequential"));
    let out = click(
        &mut app,
        &ctx,
        size,
        label_pos(&menu, "Queue all · combine waiting prompts"),
    );
    assert!(app.desk.session().together);
    let menu = click(&mut app, &ctx, size, label_below(&out, "Codex", 360.));
    let out = click(&mut app, &ctx, size, label_pos(&menu, "Duet"));
    assert_eq!(app.desk.session().order.route, Route::Duet);
    assert!(label_pos(&out, "Compare before applying").y > 350.);
    let menu = click(&mut app, &ctx, size, egui::pos2(size[0] as f32 - 20., 20.));
    let out = click(
        &mut app,
        &ctx,
        size,
        label_pos(&menu, "New session with same folders"),
    );
    assert_eq!(app.desk.active, 1);
    assert_eq!(app.desk.session().folders, [project]);
    assert!(app.desk.session().draft.text.is_empty());
    assert!(app.desk.session().history.is_empty());
    let out = click(&mut app, &ctx, size, label_pos(&out, "Search everywhere"));
    assert!(app.dialog == Dialog::Palette);
    click(
        &mut app,
        &ctx,
        size,
        label_pos(&out, "Usage · Tokens, cost and limits"),
    );
    assert!(app.dialog == Dialog::Stats);
    assert!(app.jobs.is_empty());
    Ok(())
}
#[test]
fn send_stays_inside_the_composer_at_narrow_and_wide_sizes() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    assert_eq!(CANVAS, Color32::BLACK);
    assert_eq!(language_tile("rs"), Some(("Rs", ICON_AMBER, "Rust")));
    assert_eq!(language_tile("mts"), Some(("TS", ICON_BLUE, "TypeScript")));
    for (n, size) in [[790, 570], [1100, 720], [1640, 910]]
        .into_iter()
        .enumerate()
    {
        app.desk.session_mut().draft.text = "/plugins".into();
        for i in 0..3 {
            render(&mut app, &ctx, size, n as f64 + i as f64 * 0.1);
        }
        let out = render(&mut app, &ctx, size, n as f64 + 0.35);
        let picker = label_pos(&out, "Ask first");
        let send = out
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Rect(r) = &s.shape
                    && r.fill == ACCENT
                    && r.rect.size() == egui::vec2(23., 23.)
                {
                    assert!(s.clip_rect.contains_rect(r.rect));
                    Some(r.rect.center())
                } else {
                    None
                }
            })
            .expect("enabled send arrow");
        assert!(send.x > picker.x && (send.y - picker.y).abs() < 3.);
        click(&mut app, &ctx, size, send);
        assert!(matches!(app.dialog, Dialog::Terminal(_)));
        assert_eq!(app.desk.session().draft.text, "/plugins");
        app.dialog = Dialog::None;
    }
    Ok(())
}
#[test]
fn preview_marker_highlight_undo_discard_and_apply_preserve_the_source() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let original = image::RgbaImage::from_pixel(240, 140, image::Rgba([255; 4]));
    let path = media::store(&app.store.media, original.clone())?;
    app.desk.session_mut().draft.images.push(path.clone());
    for finish in ["Discard", "Apply"] {
        app.preview(&ctx, path.clone(), Some(0));
        app.paint.loaded(
            &ctx,
            path.clone(),
            true,
            Ok(original.clone()),
            &mut app.notice,
        );
        let now = ctx.input(|i| i.time);
        render(&mut app, &ctx, size, now + 0.1);
        let out = render(&mut app, &ctx, size, now + 0.25);
        let out = click(&mut app, &ctx, size, label_pos(&out, "Edit"));
        assert!(app.paint.editor.as_ref().unwrap().editing);
        let centre = egui::pos2(395., 300.);
        click(&mut app, &ctx, size, label_pos(&out, "Marker"));
        let out = click(&mut app, &ctx, size, centre);
        let out = click(&mut app, &ctx, size, label_pos(&out, "Undo"));
        let out = click(&mut app, &ctx, size, label_pos(&out, "Highlight"));
        let mark = centre + egui::vec2(80., 0.);
        assert!(label_pos(&out, "Apply").y > mark.y);
        let out = click(&mut app, &ctx, size, mark);
        click(&mut app, &ctx, size, label_pos(&out, finish));
        let deadline = Instant::now() + Duration::from_secs(3);
        while app.paint.busy > 0 {
            app.messages(&ctx);
            assert!(Instant::now() < deadline, "Image save stalled");
            thread::sleep(Duration::from_millis(2));
        }
        assert!(app.paint.editor.is_none());
        assert_eq!(media::load(&path)?, original);
        let saved = &app.desk.session().draft.images[0];
        if finish == "Discard" {
            assert_eq!(saved, &path);
        } else {
            assert_ne!(saved, &path);
            let result = media::load(saved)?;
            // Marker was undone. Only a translucent highlight remains.
            assert!(result.pixels().any(|p| p[1] < 255));
            assert!(result.pixels().all(|p| p[1] > 150));
        }
    }
    Ok(())
}
#[test]
fn failed_edit_pauses_waiting_turns_in_every_overlapping_session() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let root = dir.path().join("demo");
    let file = root.join("lib.rs");
    app.desk.session_mut().folders = vec![root];
    app.desk.new_session(true);
    for session in &mut app.desk.sessions {
        session.push(Pending {
            order: session.order.clone(),
            draft: Draft {
                text: "Check lib.rs".into(),
                ..Default::default()
            },
        })?;
    }
    app.explorer
        .get_mut(&0)
        .unwrap()
        .saving
        .insert(file.clone());
    app.dispatch(&ctx);
    assert!(app.jobs.is_empty());
    assert!(
        app.desk
            .sessions
            .iter()
            .all(|s| !s.paused && s.queue.len() == 1)
    );
    app.tx
        .send(Message::Saved(0, file, Err("Changed on disk".into())))
        .unwrap();
    app.messages(&ctx);
    app.dispatch(&ctx);
    assert!(app.jobs.is_empty());
    assert!(
        app.desk
            .sessions
            .iter()
            .all(|s| s.paused && s.queue.len() == 1)
    );
    assert!(app.explorer[&0].saving.is_empty());
    assert!(app.notice.contains("lib.rs"));
    Ok(())
}
#[test]
fn reuse_index_but_isolate_drafts_and_ignore_obsolete_scans() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let root = model::normalise(dir.path())?.join("demo");
    std::fs::create_dir(&root)?;
    let file = root.join("example.rs");
    std::fs::write(&file, "pub fn name() {}")?;
    let s = app.desk.session_mut();
    s.folders = vec![root.clone()];
    s.draft.text = "Unsent".into();
    let explorer = app.explorer.get_mut(&0).unwrap();
    explorer.workspace = workspace::scan(s.folders.clone());
    let mut doc = Document::open(file.clone(), &s.folders)?;
    doc.edit(|s| s.push_str(" // draft"));
    explorer.docs.push(doc);
    explorer.active = Some(0);
    let original = explorer.workspace.files.as_ptr();
    app.new_chat(&ctx, true);
    assert!(app.explorer[&0].workspace.files.is_empty());
    assert_eq!(app.explorer[&1].workspace.files.as_ptr(), original);
    assert!(app.explorer[&1].docs.is_empty());
    assert!(app.desk.session().draft.text.is_empty());
    app.tx
        .send(Message::Listed(0, 0, root.clone(), Ok(vec![])))?;
    app.messages(&ctx);
    assert!(!app.explorer[&0].workspace.children.contains_key(&root));
    app.activate(&ctx, 0);
    assert_eq!(app.desk.session().draft.text, "Unsent");
    assert!(app.explorer[&0].docs[0].dirty());
    assert_eq!(app.explorer[&0].workspace.files, [file]);
    Ok(())
}
#[test]
fn panels_can_be_drawn_at_minimum_size() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    for (n, d) in [
        Dialog::None,
        Dialog::Help,
        Dialog::Setup,
        Dialog::Schedule,
        Dialog::Updates,
        Dialog::Stats,
        Dialog::GitHub,
        Dialog::Terminal("/plugins".into()),
    ]
    .into_iter()
    .enumerate()
    {
        app.dialog = d;
        let output = render(&mut app, &ctx, [790, 570], n as f64);
        assert!(output.shapes.len() > 20);
        assert!(app.jobs.is_empty());
    }
    Ok(())
}
#[test]
fn commands_do_not_spend_a_turn() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    for route in [
        Route::Duet,
        Route::Single(Provider::Claude),
        Route::Single(Provider::Codex),
    ] {
        let session = app.desk.session_mut();
        session.draft.text = "/plugins".into();
        session.order.route = route;
        app.queue(&ctx)?;
        assert!(matches!(app.dialog, Dialog::Terminal(_)));
        assert!(app.desk.session().queue.is_empty());
        assert_eq!(app.desk.session().draft.text, "/plugins");
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn narrow_questions_are_actionable_and_leave_the_next_prompt_alone() -> Result<()> {
    use crate::engine::tests::{Fixture, wait_for};
    let f = Fixture::new()?;
    for p in BOTH {
        let (_dir, mut app, ctx) = app()?;
        let size = [790, 570];
        let route = Route::Single(p);
        let session = app.desk.session_mut();
        session.folders = vec![f.root.clone()];
        session.order.route = route;
        session.draft.text = "Follow up later".into();
        session
            .history
            .push(Entry::output("You", "Review the changes."));
        let mut job = f.launch(session, route, "question", &ctx)?;
        assert!(!wait_for(&mut job, session, &ctx, |j| !j.sides
            [p as usize]
            .requests
            .is_empty())?);
        app.jobs.insert(0, job);
        render(&mut app, &ctx, size, 0.);
        let mut out = render(&mut app, &ctx, size, 0.2);
        if p == Provider::Claude {
            out = click(&mut app, &ctx, size, label_pos(&out, "Src"));
        }
        out = click(&mut app, &ctx, size, label_pos(&out, "Tests"));
        click(&mut app, &ctx, size, label_pos(&out, "Send answers"));
        let mut job = app.jobs.remove(&0).unwrap();
        let s = app.desk.session_mut();
        assert!(wait_for(&mut job, s, &ctx, |_| false)?);
        assert_eq!(s.history.last().unwrap().body, "question");
        assert_eq!(s.draft.text, "Follow up later");
        assert!(s.queue.is_empty());
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn async_choices_survive_the_turn_and_only_draft_the_reply() -> Result<()> {
    use crate::engine::tests::{Fixture, wait_for};
    let f = Fixture::new()?;
    let (_dir, mut app, ctx) = app()?;
    let session = app.desk.session_mut();
    session.folders = vec![f.root.clone()];
    let mut job = f.launch(session, Route::Single(Provider::Codex), "async", &ctx)?;
    assert!(wait_for(&mut job, session, &ctx, |_| false)?);
    let size = [790, 570];
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.2);
    click(&mut app, &ctx, size, label_pos(&out, "Tests"));
    let s = app.desk.session();
    assert_eq!(s.draft.text, "Which folder?\nTests");
    assert_eq!(s.order.route, Route::Single(Provider::Codex));
    assert!(s.queue.is_empty() && app.jobs.is_empty());
    Ok(())
}

#[test]
fn macro_is_an_explicit_provider_model_snapshot_and_commands_skip_it() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let s = app.desk.session_mut();
    s.folders = vec!["project".into()];
    s.order.route = Route::Duet;
    for profile in &mut s.order.profiles {
        profile.model = "chosen".into();
    }
    app.open_macro(Provider::Codex);
    app.macro_form = MacroForm {
        text: "Check the examples.".into(),
        enabled: true,
    };
    app.save_macro(&ctx, Provider::Codex, "chosen");
    let s = app.desk.session_mut();
    s.together = true;
    for text in ["  a", "b\n"] {
        s.push(Pending {
            order: s.order.clone(),
            draft: Draft {
                text: text.into(),
                ..Default::default()
            },
        })?;
    }
    let mut batch = s.take_turn().unwrap();
    assert_eq!(batch.for_provider(Provider::Claude).text, "  a\n\nb\n");
    assert_eq!(
        batch.for_provider(Provider::Codex).text,
        "Check the examples.\n\n  a\n\nb\n"
    );
    assert_eq!(
        batch.macros(),
        vec![(Provider::Codex, "Check the examples.".to_owned())]
    );
    app.desk.new_session(true);
    app.open_macro(Provider::Claude);
    assert!(app.macro_form.text.is_empty());
    app.open_macro(Provider::Codex);
    assert!(!app.macro_form.enabled);
    assert_eq!(app.macro_form.text, "Check the examples.");
    app.macro_form.text = "Changed".into();
    app.save_macro(&ctx, Provider::Codex, "chosen");
    assert!(
        batch
            .for_provider(Provider::Codex)
            .text
            .starts_with("Check the examples.")
    );
    batch.draft.text = "/custom-skill".into();
    assert!(batch.macros().is_empty());
    assert_eq!(batch.for_provider(Provider::Codex).text, "/custom-skill");
    batch.order.compact = true;
    batch.draft.text.clear();
    assert!(batch.for_provider(Provider::Codex).text.is_empty());
    Ok(())
}
#[test]
#[cfg(unix)]
fn duet_review_protects_other_sessions_edits_only_on_affected_files() -> Result<()> {
    let f = crate::engine::tests::Fixture::new()?;
    let path = f.root.join("app.txt");
    let other = f.root.join("untouched.txt");
    std::fs::write(&other, "keep")?;
    let (_dir, mut app, ctx) = app()?;
    app.setup.info = f.providers.clone();
    app.desk.session_mut().folders = vec![f.root.clone()];
    app.desk.session_mut().title = "Editing".into();
    let docs = &mut app.explorer.get_mut(&0).unwrap().docs;
    for file in [&path, &other] {
        let mut d = Document::open(file.clone(), std::slice::from_ref(&f.root))?;
        d.edit(|text| text.push_str(" unsaved"));
        docs.push(d);
    }
    app.new_chat(&ctx, true);
    let s = app.desk.session_mut();
    s.order.route = Route::Duet;
    s.draft.text = "Implement the change.\n".into();
    app.queue(&ctx)?;
    app.dispatch(&ctx);
    let deadline = Instant::now() + Duration::from_secs(8);
    while !app.jobs.get(&1).is_some_and(|j| j.review.is_some()) {
        app.dispatch(&ctx);
        assert!(Instant::now() < deadline, "Duet did not reach review");
        thread::sleep(Duration::from_millis(5));
    }
    let size = [790, 570];
    render(&mut app, &ctx, size, 0.1);
    let out = render(&mut app, &ctx, size, 0.3);
    assert!(label_pos(&out, "Keep Claude").x < label_pos(&out, "Keep Codex").x);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Keep Codex"));
    assert!(app.notice.contains("Editing") && app.notice.contains("app.txt"));
    assert!(app.jobs[&1].review.is_some());
    assert_eq!(std::fs::read_to_string(&path)?, "original\n");
    app.explorer.get_mut(&0).unwrap().docs.remove(0);
    click(&mut app, &ctx, size, label_pos(&out, "Keep Codex"));
    while !app.jobs.is_empty() {
        app.dispatch(&ctx);
        assert!(Instant::now() < deadline, "Duet did not finish applying");
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(std::fs::read_to_string(&path)?, "solution from Codex\n");
    assert_eq!(std::fs::read_to_string(&other)?, "keep");
    assert!(app.explorer[&0].docs[0].dirty());
    assert_eq!(app.desk.session().ledger.records.len(), 2);
    Ok(())
}
#[test]
#[cfg(unix)]
fn queue_mode_is_applied_after_a_running_turn_in_the_selected_session() -> Result<()> {
    let fixture = crate::engine::tests::Fixture::new()?;
    for (p, together) in [(Provider::Claude, true), (Provider::Codex, false)] {
        let (_dir, mut app, ctx) = app()?;
        app.setup.info = fixture.providers.clone();
        let s = app.desk.session_mut();
        s.folders = vec![fixture.root.clone()];
        s.order.route = Route::Single(p);
        s.draft.text = "initial".into();
        app.queue(&ctx)?;
        app.dispatch(&ctx);
        assert!(app.jobs.contains_key(&0));
        for text in ["  two", "three\n"] {
            app.desk.session_mut().draft.text = text.into();
            app.queue(&ctx)?;
        }
        assert_eq!(app.desk.session().queue.len(), 2);
        app.desk.session_mut().together = together;
        app.desk.new_session(true);
        let timeout = Instant::now() + Duration::from_secs(8);
        while !app.jobs.is_empty() || !app.desk.sessions[0].queue.is_empty() {
            app.dispatch(&ctx);
            assert!(Instant::now() < timeout, "Queue stalled");
            thread::sleep(Duration::from_millis(5));
        }
        let old = &app.desk.sessions[0];
        let answers = old
            .history
            .iter()
            .filter(|e| !e.input)
            .map(|e| e.body.as_str())
            .collect::<Vec<_>>();
        if together {
            assert_eq!(answers, ["initial", "  two\n\nthree\n"]);
        } else {
            assert_eq!(answers, ["initial", "  two", "three\n"]);
        }
        assert_eq!(app.desk.active, 1);
        assert!(app.desk.session().history.is_empty());
        assert_eq!(app.desk.session().folders, old.folders);
    }
    Ok(())
}
#[test]
fn timer_persists_one_occurrence_and_does_not_mix_with_pending_work() -> Result<()> {
    use chrono::Timelike;
    let (dir, mut app, ctx) = app()?;
    let now = Local::now();
    let s = app.desk.session_mut();
    s.folders = vec![dir.path().to_owned()];
    let schedule = Schedule {
        session: s.id.clone(),
        task: Pending {
            order: s.order.clone(),
            draft: Draft {
                text: "scheduled".into(),
                ..Default::default()
            },
        },
        hour: now.hour(),
        minute: now.minute(),
        weekdays: false,
        enabled: true,
        last_day: None,
        status: String::new(),
    };
    app.desk.schedules = vec![schedule.clone(), schedule];
    app.timers(&ctx);
    assert_eq!(app.desk.session().queue.len(), 1);
    assert!(app.desk.schedules[1].status.contains("Skipped"));
    app.desk.session_mut().queue.clear();
    app.tick = 0;
    app.timers(&ctx);
    assert!(app.desk.session().queue.is_empty());
    Ok(())
}
#[test]
#[ignore = "Measure local layout and storage with a long, synthetic transcript"]
fn long_session() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let session = app.desk.session_mut();
    session.folders.push(dir.path().to_owned());
    session.title = "Synthetic session".into();
    let message = "A paragraph of ordinary text for measuring layout and storage. ".repeat(24);
    for n in 0..5_000 {
        let mut question = Entry::output("You", format!("Question {n}"));
        question.input = true;
        session.history.push(question);
        session
            .history
            .push(Entry::output("Claude", format!("Answer {n}\n{message}")));
    }
    assert!(app.save_now());
    let size = [1240, 800];
    for i in 0..6 {
        render(&mut app, &ctx, size, i as f64);
    }
    let mut measurements = vec![];
    for i in 0..80 {
        app.desk.session_mut().draft.text.push('a');
        let start = Instant::now();
        let out = render(&mut app, &ctx, size, 6.0 + i as f64 / 60.);
        let shapes = ctx.tessellate(out.shapes, out.pixels_per_point);
        measurements.push(start.elapsed());
        assert!(shapes.len() < 1500);
    }
    measurements.sort();
    let start = Instant::now();
    assert!(app.save_now());
    let saved = start.elapsed();
    println!(
        "5,000 turns · CPU layout + tessellation · median {:?} · p95 {:?} · draft save {:?} · {} bytes",
        measurements[40],
        measurements[75],
        saved,
        app.store.dir.join("sessions.json").metadata()?.len()
    );
    assert!(app.store.dir.join("sessions.json").metadata()?.len() < 4096);
    assert_eq!(app.show_history[&0], 60);
    // Keep a large editor and the same long conversation on screen together.
    let path = dir.path().join("sample.rs");
    let source = "pub fn cost(count: i32) -> i32 { count * 2 }\n".repeat(40_000);
    std::fs::write(&path, &source)?;
    let doc = Document::open(path, &[model::normalise(dir.path())?])?;
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.docs.push(doc);
    ex.active = Some(0);
    measurements.clear();
    for i in 0..44 {
        app.desk.session_mut().draft.text.push('a');
        let start = Instant::now();
        let out = render(&mut app, &ctx, size, 10. + i as f64 / 60.);
        let shapes = ctx.tessellate(out.shapes, out.pixels_per_point);
        if i >= 4 {
            measurements.push(start.elapsed());
        }
        assert!(shapes.len() < 1500);
    }
    measurements.sort();
    println!(
        "With {} byte file · median {:?} · p95 {:?}",
        source.len(),
        measurements[20],
        measurements[37]
    );
    Ok(())
}
#[test]
#[ignore = "Write offscreen previews to the ignored build directory"]
fn previews() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    std::fs::create_dir_all("build")?;
    let mut textures = HashMap::new();
    let mut time = 0.;
    let mut draw = |app: &mut App, name: &str, size: [u32; 2]| -> Result<()> {
        let scale = if name == "demo" { 2. } else { 1. };
        for pass in 0..4 {
            time += 0.12;
            let out = frame_at_scale(app, &ctx, size, time, vec![], scale);
            for (id, delta) in out.textures_delta.set {
                let ImageData::Color(img) = delta.image;
                if let Some([x, y]) = delta.pos {
                    let dst: &mut ColorImage = textures.get_mut(&id).unwrap();
                    for j in 0..img.height() {
                        for k in 0..img.width() {
                            dst[(x + k, y + j)] = img[(k, j)];
                        }
                    }
                } else {
                    textures.insert(id, (*img).clone());
                }
            }
            if pass == 3
                && (name == "narrow"
                    || std::env::var("INITD_SHOTS")
                        .map_or(true, |v| v.split(',').any(|s| s == name)))
            {
                let shapes = ctx.tessellate(out.shapes, out.pixels_per_point);
                paint(size, &textures, shapes, out.pixels_per_point)
                    .save(format!("build/{name}.png"))?;
            }
        }
        Ok(())
    };
    draw(&mut app, "welcome", [1100, 720])?;
    for (name, dialog) in [
        ("providers", Dialog::Setup),
        ("permissions", Dialog::Help),
        ("palette", Dialog::Palette),
        ("github", Dialog::GitHub),
    ] {
        app.dialog = dialog;
        if app.dialog == Dialog::Palette {
            app.open_palette();
        }
        draw(&mut app, name, [790, 570])?;
    }
    app.dialog = Dialog::None;
    let root = dir.path().join("workspace");
    std::fs::create_dir_all(root.join("api/src"))?;
    std::fs::create_dir_all(root.join("web"))?;
    for sub in [
        "config",
        "docs",
        "scripts",
        "src/routes",
        "src/store",
        "tests",
    ] {
        std::fs::create_dir_all(root.join("api").join(sub))?;
    }
    for f in [
        "src/auth.rs",
        "src/cart.rs",
        "src/lib.rs",
        "src/router.rs",
        ".gitignore",
        "README.md",
        "Cargo.lock",
        "docs/setup.md",
        "tests/cart.rs",
    ] {
        std::fs::write(root.join("api").join(f), "")?;
    }
    std::fs::write(
        root.join("api/src/main.rs"),
        "use cart::{Cart, Currency};\n\nfn main() {\n    let mut cart = Cart::new(Currency::Eur);\n    cart.add(\"Earl Grey\", 2, 490);\n    cart.add(\"Sencha\", 1, 850);\n\n    // Prices are in cents.\n    let total = cart.total();\n    println!(\"Total: {total}\");\n}\n",
    )?;
    std::fs::write(root.join("api/Cargo.toml"), "[package]")?;
    let dirs = model::folders(&[root.join("api"), root.join("web")])?;
    for d in &dirs {
        process::output(
            process::command(&process::locate("git").unwrap())
                .args(["init", "-q", "-b", "feat/cart-totals"])
                .arg(d),
            10,
            4096,
        )?;
    }
    app.tab = Tab::Files;
    for setup in &mut app.setup.info {
        setup.exe = dir.path().join("preview-cli");
        setup.signed_in = true;
    }
    let s = app.desk.session_mut();
    s.folders = dirs.clone();
    s.title = "Keep the session lightweight".into();
    s.order.route = Route::Single(Provider::Codex);
    s.threads[1].usage = model::Usage {
        used: Some(42_000),
        limit: Some(200_000),
    };
    let mut work = workspace::scan(dirs.clone());
    work.children
        .insert(dirs[0].join("src"), workspace::list(&dirs[0].join("src"))?);
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.workspace = work;
    ex.docs
        .push(Document::open(root.join("api/src/main.rs"), &dirs)?);
    ex.active = Some(0);
    s.title.clear();
    draw(&mut app, "workspace", [1360, 830])?;
    let s = app.desk.session_mut();
    s.title = "Review the cart changes".into();
    s.history.push(Entry {
        author: "You  ·  Codex".into(),
        body: "How is the total calculated?".into(),
        files: vec![],
        failed: false,
        input: true,
        locations: vec![],
        macros: vec![],
        questions: vec![],
    });
    s.history.push(Entry::output("Codex","The cart stores prices in cents. Two tins of Earl Grey at €4.90 and one tin of Sencha at €8.50 come to €18.30."));
    s.order.profiles[1].model = "gpt-6.3-astra".into();
    s.order.profiles[1].effort = "high".into();
    app.setup.info[1].models.push(model::Model {
        id: "gpt-6.3-astra".into(),
        name: "GPT-6.3".into(),
        efforts: vec!["high".into()],
        fast: Some("priority".into()),
        ..Default::default()
    });
    draw(&mut app, "editor", [1300, 800])?;
    app.tab = Tab::Changes;
    draw(&mut app, "git", [1160, 730])?;
    app.tab = Tab::Files;
    draw(&mut app, "narrow", [800, 580])?;
    #[cfg(unix)]
    {
        use crate::engine::tests::{Fixture, wait_for};
        use crate::provider::interaction::Reply;
        let f = Fixture::new()?;
        for (p, prompt, name, size) in [
            (Provider::Claude, "question", "questions", [790, 570]),
            (Provider::Codex, "approvals", "approval", [1220, 760]),
        ] {
            let i = p as usize;
            let s = app.desk.session_mut();
            let previous = s.order.route;
            s.order.route = Route::Single(p);
            let mut j = f.launch(s, s.order.route, prompt, &ctx)?;
            let count = if p == Provider::Claude { 1 } else { 2 };
            assert!(!wait_for(&mut j, s, &ctx, |j| j.sides[i].requests.len() == count)?);
            if p == Provider::Claude {
                j.sides[i].requests[0].questions[0].select(0);
                j.sides[i].requests[0].questions[0].select(1);
            }
            app.jobs.insert(0, j);
            draw(&mut app, name, size)?;
            let mut j = app.jobs.remove(&0).unwrap();
            for q in j.sides[i].requests.drain(..) {
                let response = if q.detail.contains("second.txt") {
                    Reply::Decline
                } else {
                    q.answer().unwrap()
                };
                q.respond(response);
            }
            let s = app.desk.session_mut();
            assert!(wait_for(&mut j, s, &ctx, |_| false)?);
            assert!(!s.history.pop().unwrap().failed);
            s.threads[i] = Default::default();
            s.order.route = previous;
            s.ledger = Default::default();
            s.subsessions.clear();
        }
    }
    app.desk.session_mut().draft.text = "Simplify the folder picker.".into();
    app.dialog = Dialog::Schedule;
    draw(&mut app, "automations", [860, 630])?;
    app.dialog = Dialog::None;
    app.open_macro(Provider::Codex);
    app.macro_form = MacroForm {
        text: "Keep each change small and explain any trade-offs.".into(),
        enabled: true,
    };
    draw(&mut app, "macro", [1100, 720])?;
    let now = Local::now().timestamp();
    for day in 0..7 {
        for p in BOTH {
            for n in 0..(2 + (day * 23 + p as i64 * 5) % 9) {
                app.desk
                    .session_mut()
                    .ledger
                    .records
                    .push(crate::usage::Record {
                        provider: p,
                        at: now - day * 86400 - 3600,
                        ms: 6000 + n as u64 * 1800,
                        duet: n < 2,
                        background: n == 4,
                        failed: false,
                        fast: n == 3,
                        charges: vec![crate::usage::Charge {
                            model: if p == Provider::Claude {
                                "claude-sonnet-5-5"
                            } else {
                                "gpt-6.3-astra"
                            }
                            .into(),
                            tokens: Some(crate::usage::Tokens {
                                input: 12750,
                                read: 31000,
                                write: 0,
                                output: 3960,
                                reasoning: 300,
                            }),
                            usd: if p == Provider::Claude {
                                Some(0.067)
                            } else {
                                None
                            },
                        }],
                    });
            }
        }
    }
    app.dialog = Dialog::Stats;
    draw(&mut app, "usage", [1180, 800])?;
    app.stats.section = stats::Section::Cost;
    draw(&mut app, "cost", [920, 765])?;
    app.stats.section = stats::Section::Limits;
    for p in BOTH {
        app.desk.session_mut().ledger.limits[p as usize] = vec![crate::usage::Window {
            label: "5 h".into(),
            used: Some(21. + p as usize as f64 * 30.),
            reset: Some(now + 6350),
            seen: now,
            state: "".into(),
        }];
    }
    draw(&mut app, "limits", [800, 580])?;
    app.dialog = Dialog::None;
    app.desk.session_mut().draft.text.clear();
    app.hide_editor = true;
    app.desk.session_mut().order.route = Route::Duet;
    draw(&mut app, "duet-composer", [1100, 720])?;
    app.dialog = Dialog::Terminal("/plugins".into());
    draw(&mut app, "plugins", [920, 635])?;
    app.desk.news.items.push(news::Item {
        provider: Provider::Codex,
        title: "Example desktop release".into(),
        url: "https://developers.openai.com/codex/changelog/".into(),
        date: "16 Dec".into(),
        published: 0,
        summary: "".into(),
        desktop_mention: true,
        pinned: true,
        unread: false,
        note: "Check whether this is available from the CLI.".into(),
    });
    app.desk.news.channels[0] = news::Channels {
        latest: "2.1.0".into(),
        ..Default::default()
    };
    app.desk.news.channels[1] = news::Channels {
        latest: "0.170.0".into(),
        ..Default::default()
    };
    app.dialog = Dialog::Updates;
    draw(&mut app, "updates", [1100, 720])?;
    app.dialog = Dialog::None;
    let path = media::store(
        &app.store.media,
        media::load(Path::new("build/narrow.png"))?,
    )?;
    app.desk.session_mut().draft.images.push(path.clone());
    app.preview(&ctx, path.clone(), Some(0));
    app.paint.loaded(
        &ctx,
        path.clone(),
        true,
        Ok(media::load(&path)?),
        &mut app.notice,
    );
    app.paint.editor.as_mut().unwrap().editing = true;
    draw(&mut app, "annotate", [1100, 720])?;
    app.paint.editor = None;
    #[cfg(unix)]
    {
        use crate::engine::tests::{Fixture, wait_for};
        let fixtures = Fixture::new()?;
        let session = app.desk.session_mut();
        session.folders = vec![fixtures.root.clone()];
        session.title = "Implement the change".into();
        session.history.clear();
        session.history.push(Entry {
            author: "You".into(),
            body: "Implement the change.".into(),
            files: vec![],
            failed: false,
            input: true,
            locations: vec![],
            macros: vec![],
            questions: vec![],
        });
        let mut job = fixtures.launch(session, Route::Duet, "Implement the change.\n", &ctx)?;
        assert!(!wait_for(&mut job, session, &ctx, |j| j.review.is_some())?);
        let ex = app.explorer.get_mut(&0).unwrap();
        ex.workspace = workspace::scan(session.folders.clone());
        ex.active = None;
        ex.docs.clear();
        app.tab = Tab::Sessions;
        app.jobs.insert(0, job);
        draw(&mut app, "compare", [1140, 700])?;
    }
    // The exact same demo and window dimensions as scripts/shot.sh, when
    // the existing fixture is supplied. This is read-only and test-only.
    if let Some(path) = std::env::var_os("INITD_PREVIEW_FIXTURE") {
        let fixture = PathBuf::from(path);
        let dirs = model::folders(&[fixture.join("demo"), fixture.join("plc-line")])?;
        let (_temp, mut demo, _) = self::app()?;
        demo.tab = Tab::Files;
        demo.desk.session_mut().folders = dirs.clone();
        for info in &mut demo.setup.info {
            info.signed_in = true;
        }
        let ex = demo.explorer.get_mut(&0).unwrap();
        ex.workspace = workspace::scan(dirs.clone());
        let src = dirs[0].join("src");
        ex.workspace
            .children
            .insert(src.clone(), workspace::list(&src)?);
        let cart = src.join("cart.ts");
        let changes = workspace::line_changes(&dirs[0], &cart)?;
        assert_eq!((changes.added, changes.removed), (1, 0));
        assert_eq!(changes.at(4), Some(workspace::Mark::Added));
        ex.git_lines.insert(cart.clone(), changes);
        ex.docs.push(Document::open(cart, &dirs)?);
        ex.active = Some(0);
        draw(&mut demo, "demo", [1360, 830])?;
    }
    #[cfg(unix)]
    {
        use crate::engine::tests::{Fixture, wait_for};
        let fixture = Fixture::new()?;
        let (_dir, mut live, _) = self::app()?;
        live.setup.info = fixture.providers.clone();
        let p = Provider::Codex;
        let session = live.desk.session_mut();
        session.title = "Review the cart".into();
        session.folders = vec![fixture.root.clone()];
        session.order.route = Route::Single(p);
        let mut job = fixture.launch(session, session.order.route, "bg-shell-stop", &ctx)?;
        assert!(wait_for(&mut job, session, &ctx, |_| false)?);
        let mut prompt = model::Entry::output(
            "You  ·  Codex",
            "Check the cart totals in the background. Let me know when the review is complete.",
        );
        prompt.input = true;
        session.history.insert(0, prompt);
        live.background_jobs.insert((0, p), job);
        live.tab = Tab::Agents;
        live.sidebar = true;
        draw(&mut live, "agents", [1100, 690])?;
        draw(&mut live, "agents-narrow", [790, 570])?;
        let job = &live.background_jobs[&(0, p)];
        job.stop_agent(&job.sides[p as usize].targets["sibling"])?;
        background::until(&mut live, &ctx, |app| {
            app.background_jobs[&(0, p)].sides[p as usize].agents["sibling"].1 == "stopping"
        });
        draw(&mut live, "agents-stopping", [790, 570])?;
        std::fs::write(fixture.root.join("gone"), "")?;
        background::until(&mut live, &ctx, |app| app.background_jobs.is_empty());
        draw(&mut live, "background-result", [790, 570])?;
    }
    Ok(())
}

fn paint(
    size: [u32; 2],
    tex: &HashMap<TextureId, ColorImage>,
    shapes: Vec<egui::ClippedPrimitive>,
    scale: f32,
) -> image::RgbImage {
    let size = size.map(|x| (x as f32 * scale).round() as u32);
    let mut out = image::RgbImage::new(size[0], size[1]);
    for shape in shapes {
        let Primitive::Mesh(mesh) = shape.primitive else {
            continue;
        };
        let atlas = &tex[&mesh.texture_id];
        for tri in mesh.indices.as_chunks::<3>().0 {
            let v = [0, 1, 2].map(|i| mesh.vertices[tri[i] as usize]);
            let [a, b, c] = v.map(|p| p.pos * scale);
            let clip =
                egui::Rect::from_min_max(shape.clip_rect.min * scale, shape.clip_rect.max * scale);
            let area = egui::Rect::from_points(&[a, b, c]).intersect(clip);
            let cross = |a: egui::Vec2, b: egui::Vec2| a.x * b.y - a.y * b.x;
            let total = cross(b - a, c - a);
            if total.abs() < 0.0001 {
                continue;
            }
            for y in area.min.y as u32..(area.max.y.ceil() as u32).min(size[1]) {
                for x in area.min.x as u32..(area.max.x.ceil() as u32).min(size[0]) {
                    let p = egui::pos2(x as f32 + 0.5, y as f32 + 0.5);
                    let u = cross(b - p, c - p) / total;
                    let w = cross(c - p, a - p) / total;
                    let t = 1. - u - w;
                    if u < -0.00001 || w < -0.00001 || t < -0.00001 {
                        continue;
                    }
                    let interp = |values: [f32; 3]| u * values[0] + w * values[1] + t * values[2];
                    let tx = interp(v.map(|p| p.uv.x)) * atlas.width() as f32;
                    let ty = interp(v.map(|p| p.uv.y)) * atlas.height() as f32;
                    let pix = atlas[(
                        (tx as usize).min(atlas.width() - 1),
                        (ty as usize).min(atlas.height() - 1),
                    )];
                    let ch = |i: usize| interp(v.map(|p| p.color[i] as f32)) * pix[i] as f32 / 255.;
                    let dst = out.get_pixel_mut(x, y);
                    for i in 0..3 {
                        dst[i] = (ch(i) + dst[i] as f32 * (1. - ch(3) / 255.)) as u8;
                    }
                }
            }
        }
    }
    out
}
