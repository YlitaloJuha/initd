use super::*;
use crate::{
    model::{Profile, Session},
    store::Scheme,
};

fn prepare(dir: &Path, app: &mut App, ctx: &Context) {
    // Let the composer validate each prompt while keeping dispatch offline.
    app.setup.info[0].exe = dir.join("absent");
    app.setup.info[0].signed_in = true;
    app.setup.checking[0] = true;
    app.desk.session_mut().folders = vec![dir.to_owned()];
    app.focus_prompt = true;
    render(app, ctx, [1240, 800], 0.);
    render(app, ctx, [1240, 800], 0.1);
}

fn enter(app: &mut App, ctx: &Context, text: &str, modifiers: egui::Modifiers) {
    let time = ctx.input(|i| i.time);
    app.desk.session_mut().draft.text = text.into();
    for (i, pressed) in [true, false].into_iter().enumerate() {
        let key = egui::Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        frame_at_scale(
            app,
            ctx,
            [1240, 800],
            time + 0.1 * (i + 1) as f64,
            vec![key],
            1.,
            modifiers,
        );
    }
    assert!(app.notice.is_empty(), "{}", app.notice);
    assert!(app.desk.session().draft.text.is_empty());
    assert!(app.jobs.is_empty());
}

#[test]
fn send_and_queue_shortcuts_keep_prompts_distinct() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    prepare(dir.path(), &mut app, &ctx);
    enter(&mut app, &ctx, "queued first", command());
    enter(&mut app, &ctx, "  queued second\n", egui::Modifiers::CTRL);
    assert!(app.desk.session().staged);
    assert!(app.desk.session_mut().take_turn().is_none());
    enter(&mut app, &ctx, "send now", egui::Modifiers::NONE);
    let s = app.desk.session_mut();
    for expected in ["send now", "queued first", "  queued second\n"] {
        assert_eq!(s.take_turn().unwrap().draft.text, expected);
        assert!(s.take_turn().is_none());
        s.finish(true);
    }
    assert!(s.queue.is_empty() && !s.staged);
    enter(&mut app, &ctx, "plain send", egui::Modifiers::NONE);
    assert_eq!(
        app.desk.session_mut().take_turn().unwrap().draft.text,
        "plain send"
    );
    Ok(())
}

#[test]
fn active_workflow_shows_the_queue_shortcut_and_keeps_the_draft_until_queued() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let root = crate::model::normalise(dir.path())?;
    prepare(&root, &mut app, &ctx);
    attach_workflow(&mut app, 0)?.flow.paused = "Waiting for review".into();
    app.desk.session_mut().draft.text = "Follow up".into();
    let out = render(&mut app, &ctx, [1240, 800], 0.3);
    label_pos(&out, &format!("{} to queue", shortcut("Enter")));
    let error = app.submit(&ctx, false).unwrap_err();
    assert!(error.to_string().contains(&shortcut("Enter")));
    assert_eq!(app.desk.session().draft.text, "Follow up");
    assert!(app.desk.session().queue.is_empty());
    enter(&mut app, &ctx, "Follow up", command());
    assert_eq!(app.desk.session().queue[0].draft.text, "Follow up");
    Ok(())
}

#[test]
fn start_queue_runs_one_turn_at_a_time_even_for_an_old_batch_session() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    prepare(dir.path(), &mut app, &ctx);
    for text in ["first", "second"] {
        enter(&mut app, &ctx, text, command());
    }
    let out = render(&mut app, &ctx, [1240, 800], 1.);
    click(&mut app, &ctx, [1240, 800], label_pos(&out, "Start queue"));
    assert!(!app.desk.session().staged);
    let mut legacy = serde_json::to_value(app.desk.session())?;
    legacy.as_object_mut().unwrap().remove("staged");
    legacy["together"] = true.into();
    let mut restored: Session = serde_json::from_value(legacy)?;
    assert_eq!(restored.take_turn().unwrap().draft.text, "first");
    assert_eq!(restored.queue.front().unwrap().draft.text, "second");
    restored.finish(false);
    assert!(restored.take_turn().is_none());
    Ok(())
}

#[test]
fn saved_provider_choices_are_for_new_chats_and_never_grant_full_access() -> Result<()> {
    let (dir, mut app, _ctx) = app()?;
    let mut profile = Profile::new(Provider::Claude);
    profile.mode = "plan".into();
    profile.model = "selected".into();
    profile.effort = "high".into();
    profile.fast = true;
    profile.steering = "Only in this chat".into();
    app.desk.defaults[0] = Some(profile);
    let mut profile = Profile::new(Provider::Codex);
    profile.mode = "danger-full-access".into();
    app.desk.defaults[1] = Some(profile);
    app.desk.default_route = Some(Route::Single(Provider::Codex));
    assert!(app.save_now());
    drop(app);
    let (_store, mut desk) = Store::open(dir.path().join("store"))?;
    desk.new_session(false);
    let new = &desk.session().order;
    assert_eq!(new.route, Route::Single(Provider::Codex));
    let claude = &new.profiles[0];
    assert_eq!(claude.model, "selected");
    assert_eq!(claude.effort, "high");
    assert!(claude.fast && claude.steering.is_empty());
    assert_eq!(claude.mode, "plan");
    assert_eq!(new.profiles[1].mode, "untrusted");
    assert_eq!(
        desk.sessions[0].order.route,
        Route::Single(Provider::Claude)
    );
    assert_eq!(desk.sessions[0].order.profiles[0].mode, "manual");
    Ok(())
}

#[test]
fn freehand_in_defaults_follows_the_model_in_existing_and_new_chats() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [1240, 1100];
    let mut profile = Profile::new(Provider::Claude);
    profile.model = "sonnet".into();
    app.setup.info[0].models.push(model::Model {
        id: "sonnet".into(),
        name: "Sonnet".into(),
        fast: Some("fast".into()),
        ..Default::default()
    });
    app.desk.defaults[0] = Some(profile);
    app.desk.session_mut().order.profiles[0].model = "sonnet".into();
    app.dialog = Dialog::Setup;
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.2);
    click(&mut app, &ctx, size, label_pos(&out, "Claude defaults"));
    let out = render(&mut app, &ctx, size, 0.9);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Fast"));
    assert!(!app.desk.chat_order(app.desk.session()).freehand());
    let out = click(&mut app, &ctx, size, label_pos(&out, "FreeHand"));
    label_pos(&out, "Fast on");
    label_pos(&out, "FreeHand on");
    assert!(app.desk.defaults[0].as_ref().unwrap().fast);
    assert!(app.desk.chat_order(app.desk.session()).freehand());
    assert!(app.save_now());
    drop(app);
    let (_store, mut desk) = Store::open(dir.path().join("store"))?;
    desk.new_session(false);
    assert!(desk.chat_order(desk.session()).freehand());
    assert!(desk.freehand_models[0].contains("sonnet"));
    assert!(desk.freehand_models[1].is_empty());
    Ok(())
}

#[test]
fn interface_scale_follows_the_zoom_shortcuts_and_is_saved() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [1240, 800];
    let press = |app: &mut App, key: Key, time: f64| {
        let event = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: command(),
        };
        let events = vec![event(true), event(false)];
        frame_at_scale(app, &ctx, size, time, events, 1., command());
    };
    render(&mut app, &ctx, size, 0.);
    press(&mut app, Key::Equals, 0.1);
    assert_eq!(app.desk.appearance.scale, 110);
    render(&mut app, &ctx, size, 0.2);
    render(&mut app, &ctx, size, 0.3);
    assert!((ctx.zoom_factor() - 1.1).abs() < 0.001);
    // Down to the smallest step, and no further.
    for n in 0..4 {
        press(&mut app, Key::Minus, 0.4 + f64::from(n) * 0.1);
    }
    assert_eq!(app.desk.appearance.scale, 80);
    press(&mut app, Key::Num0, 0.9);
    assert_eq!(app.desk.appearance.scale, 100);
    app.desk.appearance.scale = 125;
    assert!(app.save_now());
    drop(app);
    let (_store, desk) = Store::open(dir.path().join("store"))?;
    assert_eq!(desk.appearance.scale, 125);
    Ok(())
}

#[test]
fn scroll_speed_scales_wheel_scrolling_but_not_zoom_and_is_saved() -> Result<()> {
    let wheel = |y: f32, modifiers: egui::Modifiers| egui::RawInput {
        modifiers,
        events: vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0., y),
            modifiers,
        }],
        ..Default::default()
    };
    let delta = |input: &egui::RawInput| match input.events[0] {
        egui::Event::MouseWheel { delta, .. } => delta.y,
        _ => unreachable!(),
    };
    for (percent, expected) in [(100, 2.), (50, 1.), (250, 5.), (0, 0.5), (900, 6.)] {
        let mut input = wheel(2., egui::Modifiers::NONE);
        scroll_speed(&mut input, percent);
        assert!((delta(&input) - expected).abs() < 1e-5, "{percent}%");
    }
    // Ctrl or ⌘ with the wheel zooms, at its usual speed.
    let mut input = wheel(2., command());
    scroll_speed(&mut input, 250);
    assert!((delta(&input) - 2.).abs() < 1e-5);
    let (dir, mut app, _ctx) = app()?;
    app.desk.appearance.scroll = 175;
    assert!(app.save_now());
    drop(app);
    let (_store, desk) = Store::open(dir.path().join("store"))?;
    assert_eq!(desk.appearance.scroll, 175);
    Ok(())
}

#[test]
fn appearance_changes_are_live_and_restore_initd_blue() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [1240, 920];
    assert_eq!(theme_at(app.desk.appearance.theme, &[]).name, "initd blue");
    app.dialog = Dialog::Appearance;
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.2);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Light"));
    assert_eq!(app.desk.appearance.scheme, Scheme::Light);
    assert!(colors().light);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Mint"));
    assert_eq!(theme_at(app.desk.appearance.theme, &[]).name, "Mint");
    click(&mut app, &ctx, size, label_pos(&out, "Restore defaults"));
    assert!(app.desk.appearance == crate::store::Appearance::default());
    assert!(!colors().light);
    Ok(())
}

#[test]
fn appearance_switches_and_width_slider_update_the_saved_values() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [1100, 970];
    app.dialog = Dialog::Appearance;
    render(&mut app, &ctx, size, 0.);
    let mut out = render(&mut app, &ctx, size, 0.2);
    for name in [
        "Reduce motion",
        "Show thumbnail stack",
        "Show agent list",
        "Save tool output and reasoning summaries",
    ] {
        out = click(&mut app, &ctx, size, label_pos(&out, name));
    }
    let y = label_pos(&out, "Chat width").y;
    click(&mut app, &ctx, size, egui::pos2(840., y));
    let prefs = app.desk.appearance;
    assert!(prefs.reduce_motion && !prefs.thumbnails && !prefs.agents && !prefs.keep_details);
    assert_eq!(prefs.width, 1160);
    assert!(app.save_now());
    drop(app);
    let (_, desk) = Store::open(dir.path().join("store"))?;
    assert!(desk.appearance == prefs);
    Ok(())
}

#[test]
fn about_shows_the_version_owner_and_credits_at_minimum_size() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    app.dialog = Dialog::Appearance;
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    click(&mut app, &ctx, size, label_pos(&out, "About"));
    assert!(app.dialog == Dialog::About);
    let out = render(&mut app, &ctx, size, 0.5);
    for text in [
        concat!("Version ", env!("CARGO_PKG_VERSION")),
        "© 2026 Juha Ylitalo",
        "initd on GitHub",
        "Licenses and notices",
        "JetBrains Mono license",
    ] {
        label_pos(&out, text);
    }
    let out = click(&mut app, &ctx, size, label_pos(&out, "Providers"));
    assert!(app.dialog == Dialog::Setup);
    click(&mut app, &ctx, size, label_pos(&out, "Close"));
    assert!(app.dialog == Dialog::None);
    Ok(())
}

#[test]
fn initd_update_controls_share_one_opt_in() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [1100, 720];
    let toggle = "Check for initd updates";
    assert!(!app.desk.news.app.daily);
    app.desk.news.app.checked = Some(jiff::Timestamp::now().as_second());
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    click(&mut app, &ctx, size, label_pos(&out, toggle));
    assert!(app.desk.news.app.daily);
    app.dialog = Dialog::About;
    render(&mut app, &ctx, size, 0.6);
    let out = render(&mut app, &ctx, size, 0.7);
    label_pos(&out, "Check for updates now");
    click(&mut app, &ctx, size, label_pos(&out, toggle));
    assert!(!app.desk.news.app.daily);
    assert!(!app.desk.news.watch);
    app.tx
        .send(Message::InitdVersion(Some("100.0.0".into())))
        .unwrap();
    app.messages(&ctx);
    let out = render(&mut app, &ctx, size, 1.);
    label_pos(&out, "initd 100.0.0 is available · View release");
    app.tx.send(Message::InitdVersion(None)).unwrap();
    app.messages(&ctx);
    assert!(app.initd_check_failed && app.desk.news.app.available().is_some());
    Ok(())
}

#[test]
#[ignore = "queries the public initd GitHub release endpoint"]
fn manual_initd_check_works_with_automatic_checks_disabled() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    app.dialog = Dialog::About;
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    click(
        &mut app,
        &ctx,
        size,
        label_pos(&out, "Check for updates now"),
    );
    assert!(app.desk.news.app.checked.is_some());
    for _ in 0..220 {
        app.messages(&ctx);
        if !app.checking_initd {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    assert!(app.desk.news.app.latest.is_some() && !app.desk.news.app.daily);
    println!("Latest initd {:?}", app.desk.news.app.latest);
    Ok(())
}
