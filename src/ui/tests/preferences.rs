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
    settled(app, ctx, [1240, 800], 0.);
}

fn enter(app: &mut App, ctx: &Context, text: &str, modifiers: egui::Modifiers) {
    let time = ctx.input(|i| i.time);
    app.desk.session_mut().draft.text = text.into();
    for (i, pressed) in [true, false].into_iter().enumerate() {
        let key = key_with(Key::Enter, pressed, modifiers);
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
fn a_sent_queue_runs_one_turn_at_a_time_even_for_an_old_batch_session() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    prepare(dir.path(), &mut app, &ctx);
    for text in ["second", "first"] {
        enter(&mut app, &ctx, text, command());
    }
    let out = render(&mut app, &ctx, [1240, 800], 1.);
    // The lower one, which then goes first.
    click(&mut app, &ctx, [1240, 800], label_pos(&out, "Send now"));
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
    let (_dir, mut app, _ctx) = app()?;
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
    let mut desk = saved(app)?;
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
fn settings_navigation_stays_put_and_providers_includes_updates() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [1240, 900];
    let mut saved = theme_at(0, &[]);
    saved.name = "My custom theme".into();
    app.desk.themes.push(saved);
    app.dialog = Dialog::Appearance;
    let mut out = settled(&mut app, &ctx, size, 0.);
    label_pos(&out, "My custom theme");
    let close = settings_close_pos(&out);
    for name in ["Close", "Create theme", "Copy theme", "Import"] {
        assert!(!shows(&out, name));
    }
    let origin = label_pos(&out, "Settings");
    assert!(close.x - origin.x > 1100.);
    for name in [
        "Chat",
        "Notifications",
        "Providers",
        "Plugins",
        "Learning",
        "About",
        "Appearance",
    ] {
        out = click(&mut app, &ctx, size, label_pos(&out, name));
        assert_eq!(settings_close_pos(&out), close);
        assert_eq!(label_pos(&out, "Settings"), origin);
        if name == "Providers" {
            label_pos(&out, "Check for updates daily");
            assert!(label_pos(&out, "Release notes").x > origin.x + 180.);
            for text in ["New chats", "FreeHand", "Use custom defaults"] {
                assert!(!shows(&out, text));
            }
        }
    }
    Ok(())
}

#[test]
fn interface_scale_follows_the_zoom_shortcuts_and_is_saved() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [1240, 800];
    let press = |app: &mut App, key: Key, time: f64| {
        let event = |pressed| key_with(key, pressed, command());
        let events = vec![event(true), event(false)];
        frame_at_scale(app, &ctx, size, time, events, 1., command());
    };
    render(&mut app, &ctx, size, 0.);
    assert!((ctx.zoom_factor() - 1.1).abs() < 0.001);
    press(&mut app, Key::Equals, 0.1);
    assert_eq!(app.desk.appearance.scale, 110);
    settled(&mut app, &ctx, size, 0.2);
    assert!((ctx.zoom_factor() - 1.21).abs() < 0.001);
    // Down to the smallest step, and no further.
    for n in 0..4 {
        press(&mut app, Key::Minus, 0.4 + f64::from(n) * 0.1);
    }
    assert_eq!(app.desk.appearance.scale, 80);
    press(&mut app, Key::Num0, 0.9);
    assert_eq!(app.desk.appearance.scale, 100);
    app.desk.appearance.scale = 125;
    assert!(app.save_now());
    let desk = saved(app)?;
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
    let (_dir, mut app, _ctx) = app()?;
    app.desk.appearance.scroll = 175;
    assert!(app.save_now());
    let desk = saved(app)?;
    assert_eq!(desk.appearance.scroll, 175);
    Ok(())
}

#[test]
fn appearance_changes_are_live_and_restore_neutral() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [1240, 920];
    assert_eq!(theme_at(app.desk.appearance.theme, &[]).name, "Neutral");
    app.dialog = Dialog::Appearance;
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.2);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Light"));
    assert_eq!(app.desk.appearance.scheme, Scheme::Light);
    assert!(colors().light);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Mint"));
    assert_eq!(theme_at(app.desk.appearance.theme, &[]).name, "Mint");
    assert_eq!(colors().control, Color32::from_rgb(24, 125, 108));
    let out = click(&mut app, &ctx, size, label_pos(&out, "Dark"));
    assert_eq!(colors().control, Color32::from_rgb(63, 217, 174));
    // The pages beside it keep their choices.
    app.desk.appearance.agents = false;
    app.desk.appearance.notify_names = true;
    click(&mut app, &ctx, size, label_pos(&out, "Restore defaults"));
    let kept = crate::store::Appearance {
        agents: false,
        notify_names: true,
        ..Default::default()
    };
    assert!(app.desk.appearance == kept);
    assert!(!colors().light);
    Ok(())
}

#[test]
fn appearance_switches_and_width_slider_update_the_saved_values() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [1100, 1070];
    app.dialog = Dialog::Appearance;
    render(&mut app, &ctx, size, 0.);
    let mut out = render(&mut app, &ctx, size, 0.2);
    for name in [
        "Chat",
        "Thumbnails",
        "Agent list",
        "Save tool output",
        #[cfg(any(windows, target_os = "macos"))]
        "Stay awake while agents work",
        "Notifications",
        if cfg!(target_os = "macos") {
            "Bounce Dock icon"
        } else {
            "Flash taskbar button"
        },
        "Appearance",
        "Reduce motion",
    ] {
        out = click(&mut app, &ctx, size, label_pos(&out, name));
    }
    click(
        &mut app,
        &ctx,
        size,
        slider::step(&out, "Chat width", 26, 27),
    );
    let prefs = app.desk.appearance;
    assert!(prefs.reduce_motion && !prefs.thumbnails && !prefs.agents && !prefs.keep_details);
    assert!(!prefs.alerts);
    assert_eq!(prefs.keep_awake, !cfg!(any(windows, target_os = "macos")));
    assert_eq!(prefs.width, 1160);
    assert!(app.save_now());
    let desk = saved(app)?;
    assert!(desk.appearance == prefs);
    // Both are on for a profile from before the switches.
    let mut old = serde_json::to_value(prefs)?;
    for name in ["alerts", "keep_awake"] {
        old.as_object_mut().unwrap().remove(name).unwrap();
    }
    let old = serde_json::from_value::<crate::store::Appearance>(old)?;
    assert!(old.alerts && old.keep_awake && old.width == 1160);
    Ok(())
}

#[test]
fn about_shows_the_version_owner_and_credits_at_minimum_size() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    app.dialog = Dialog::Appearance;
    let out = settled(&mut app, &ctx, size, 0.);
    click(&mut app, &ctx, size, label_pos(&out, "About"));
    assert!(app.dialog == Dialog::About);
    let out = render(&mut app, &ctx, size, 0.5);
    for text in [
        concat!("Version ", env!("CARGO_PKG_VERSION")),
        "© 2026 Juha Ylitalo",
        "GitHub",
    ] {
        label_pos(&out, text);
    }
    click(&mut app, &ctx, size, label_pos(&out, "Licenses"));
    settled(&mut app, &ctx, size, 1.);
    let out = settled(&mut app, &ctx, size, 1.5);
    for text in ["initd", "JetBrains Mono", "Lucide"] {
        label_pos(&out, text);
    }
    assert!(!mentions(&out, "SIL OPEN FONT LICENSE"));
    let out = click(&mut app, &ctx, size, label_pos(&out, "Inter"));
    assert!(mentions(&out, "SIL OPEN FONT LICENSE"));
    app.leave_page(&ctx);
    let out = settled(&mut app, &ctx, size, 2.5);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Providers"));
    assert!(app.dialog == Dialog::Setup);
    click(&mut app, &ctx, size, settings_close_pos(&out));
    assert!(app.dialog == Dialog::None);
    Ok(())
}

#[test]
fn about_update_results_keep_the_check_button_and_credits_in_place() -> Result<()> {
    for size in [[790, 570], [1100, 720]] {
        let (_dir, mut app, ctx) = app()?;
        app.dialog = Dialog::About;
        let baseline = settled(&mut app, &ctx, size, 0.);
        for (i, (checking, failed, latest)) in [
            (true, false, None),
            (false, true, None),
            (false, false, Some("0.0.1")),
            (false, false, Some("100.0.0")),
            (true, false, Some("100.0.0")),
            (false, true, Some("100.0.0")),
        ]
        .into_iter()
        .enumerate()
        {
            app.checking_initd = checking;
            app.initd_check_failed = failed;
            app.desk.news.app.latest = latest.map(str::to_owned);
            let out = render(&mut app, &ctx, size, 0.3 + i as f64 * 0.2);
            for name in ["Check for updates", "Check daily", "Licenses"] {
                assert_eq!(
                    label_pos(&out, name),
                    label_pos(&baseline, name),
                    "{name} moved during update state {i}"
                );
            }
        }
    }
    Ok(())
}

#[test]
fn initd_update_controls_share_one_opt_in() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [1100, 720];
    let toggle = "Check for initd updates";
    assert!(!app.desk.news.app.daily);
    app.desk.news.app.checked = Some(jiff::Timestamp::now().as_second());
    let out = settled(&mut app, &ctx, size, 0.);
    click(&mut app, &ctx, size, label_pos(&out, toggle));
    assert!(app.desk.news.app.daily);
    app.dialog = Dialog::About;
    let out = settled(&mut app, &ctx, size, 0.6);
    label_pos(&out, "Check for updates");
    click(&mut app, &ctx, size, label_pos(&out, "Check daily"));
    assert!(!app.desk.news.app.daily);
    assert!(!app.desk.news.watch);
    app.tx
        .send(Message::InitdVersion(Some("100.0.0".into())))
        .unwrap();
    app.messages(&ctx);
    let out = render(&mut app, &ctx, size, 1.);
    label_pos(&out, "100.0.0 is out");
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
    let out = settled(&mut app, &ctx, size, 0.);
    click(&mut app, &ctx, size, label_pos(&out, "Check for updates"));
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

#[test]
fn search_links_to_updates_inside_providers() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    app.open_palette();
    settled(&mut app, &ctx, size, 0.);
    frame(&mut app, &ctx, size, 0.2, typed("Provider updates"));
    let out = render(&mut app, &ctx, size, 0.4);
    let at = label_pos(&out, "Provider updates");
    click(&mut app, &ctx, size, at);
    settled(&mut app, &ctx, size, 1.);
    let out = settled(&mut app, &ctx, size, 2.);
    assert!(app.dialog == Dialog::Setup);
    assert!(!app.setup.jump_to_updates);
    assert!(app.page == Some(settings::Page::Notes(None)));
    label_pos(&out, "Pinned only");
    assert!(label_pos(&out, "Check now").y < 520.);
    assert!(!app.desk.news.watch);
    assert!(app.jobs.is_empty());
    Ok(())
}

#[test]
fn an_interrupted_update_shortcut_does_not_change_the_next_providers_visit() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let select = |app: &mut App, time: f64, name: &str| {
        app.open_palette();
        settled(app, &ctx, size, time);
        frame(app, &ctx, size, time + 0.2, typed(name));
        let out = render(app, &ctx, size, time + 0.4);
        let at = label_pos(&out, name);
        tap(app, &ctx, size, at, egui::PointerButton::Primary);
        assert!(app.dialog == Dialog::Setup);
    };
    running(&mut app, &ctx, Provider::Claude, working(), 3);
    select(&mut app, 0., "Provider updates");
    assert!(app.setup.jump_to_updates);
    // The native close replaces Settings before it can show the release notes.
    keys::close_with(&mut app, &ctx, vec![]);
    assert!(app.dialog == Dialog::Closing);
    settled(&mut app, &ctx, size, 1.);
    frame(&mut app, &ctx, size, 1.3, stroke(Key::Escape));
    settled(&mut app, &ctx, size, 1.6);
    assert!(app.dialog == Dialog::None);

    select(&mut app, 2., "Providers");
    settled(&mut app, &ctx, size, 3.);
    let out = settled(&mut app, &ctx, size, 4.);
    assert!(app.dialog == Dialog::Setup);
    assert!(!app.page_open(), "a previous request opened release notes");
    label_pos(&out, "Release notes");
    Ok(())
}

#[test]
fn action_buttons_follow_the_current_scheme() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    for (time, scheme) in [(0., Scheme::Light), (0.25, Scheme::Dark)] {
        app.desk.appearance.scheme = scheme;
        render(&mut app, &ctx, [920, 680], time);
        let c = colors();
        assert_eq!(c.light, scheme == Scheme::Light);
        let v = &ctx.style().visuals.widgets;
        for state in [v.inactive, v.hovered, v.active, v.open] {
            assert_eq!(state.corner_radius, egui::CornerRadius::same(5));
            assert_eq!(state.expansion, 0.);
        }
        assert_eq!(v.inactive.weak_bg_fill, c.bar);
        assert_eq!(v.inactive.bg_stroke.color, c.edge);
        assert_eq!(v.hovered.bg_stroke.color, c.border);
        assert_eq!(v.hovered.weak_bg_fill, c.hover);
        assert_eq!(v.active.weak_bg_fill, c.select);
        assert_eq!(v.open.weak_bg_fill, c.select);
        assert_ne!(c.select, c.hover);
    }
    Ok(())
}

#[test]
fn appearance_rows_align_and_fit_most_windows() -> Result<()> {
    for scheme in [Scheme::Light, Scheme::Dark] {
        let (_dir, mut app, ctx) = app()?;
        app.dialog = Dialog::Appearance;
        app.desk.appearance.scheme = scheme;
        for size in [
            [1240, 800],
            [1216, 784],
            [1127, 727],
            [1105, 713],
            [790, 570],
        ] {
            let time = ctx.input(|i| i.time) + 1.;
            render(&mut app, &ctx, size, time);
            let out = render(&mut app, &ctx, size, time + 0.25);
            let left = |text: &str| {
                let t = texts(&out).find(|t| t.galley.text() == text);
                t.unwrap().pos.x
            };
            for name in ["Mode", "Frame glow", "Reduce motion", "Interface scale"] {
                assert!((left(name) - left("Mode")).abs() < 1., "{name}");
            }
            if size[1] >= 713 {
                for name in ["Chat text", "Code", "Chat width", "Scroll speed"] {
                    assert!((left(name) - left("Mode")).abs() < 1., "{name}");
                }
                let restore = label_pos(&out, "Restore defaults");
                assert!(restore.y < size[1] as f32 - 24.);
            }
        }
    }
    Ok(())
}

#[test]
fn settings_frame_clears_the_tab_strip_and_uses_one_heading_column() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    for (size, scale) in [([1216, 784], 100), ([790, 570], 80), ([790, 570], 125)] {
        app.desk.appearance.scale = scale;
        for (page, name) in [
            (Dialog::Appearance, "Appearance"),
            (Dialog::Chat, "Chat"),
            (Dialog::Notifications, "Notifications"),
            (Dialog::Setup, "Providers"),
            (Dialog::Learning, "Learning"),
            (Dialog::About, "About"),
        ] {
            app.dialog = page;
            let time = ctx.input(|i| i.time) + 1.;
            settled(&mut app, &ctx, size, time);
            let out = render(&mut app, &ctx, size, time + 0.2);
            let bounds = ctx
                .memory(|m| m.area_rect(egui::Id::new(("dialog", "Settings"))))
                .unwrap();
            if cfg!(target_os = "macos") {
                assert!(bounds.top() * ctx.zoom_factor() >= 31., "{bounds:?}");
            }
            assert!(
                bounds.bottom() <= ctx.content_rect().bottom() - 10.,
                "{bounds:?}"
            );
            let line = label_pos(&out, "Settings").y;
            let heading = texts(&out).any(|t| {
                let y = t.pos.y + t.galley.size().y / 2.;
                t.galley.text() == name && (y - line).abs() < 1.
            });
            assert!(heading, "{name}");
        }
    }
    Ok(())
}

#[test]
fn neutral_controls_and_focus_stay_achromatic_in_both_schemes() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let neutral = |ink: Color32| {
        assert_eq!(ink.r(), ink.g(), "Unexpected tint {ink:?}");
        assert_eq!(ink.g(), ink.b(), "Unexpected tint {ink:?}");
    };
    for scheme in [Scheme::Light, Scheme::Dark] {
        app.desk.appearance.scheme = scheme;
        for theme in (0..theme::PRESETS.len()).chain([theme::JETBRAINS_GREY]) {
            app.desk.appearance.theme = theme;
            theme::apply(&ctx, &app.desk.appearance, &app.desk.themes);
            let c = colors();
            if theme == 0 {
                assert!(c.detail.b() > c.detail.r());
            } else if theme == 1 {
                assert!(c.detail.g() > c.detail.b());
            }
            let style = ctx.style();
            let v = &style.visuals;
            for ink in [
                c.canvas,
                c.bar,
                c.surface,
                c.bubble,
                c.select,
                c.hover,
                c.edge,
                c.border,
                c.fg,
                c.muted,
                c.faint,
                c.text_select,
                c.accent,
                c.on_accent,
                v.hyperlink_color,
                v.text_cursor.stroke.color,
                v.selection.bg_fill,
                v.selection.stroke.color,
            ] {
                neutral(ink);
            }
            assert_eq!(if c.light { c.select } else { c.accent }, Color32::WHITE);
            assert_ne!(c.select, c.surface);
            assert_ne!(c.hover, c.select);
            for state in [
                v.widgets.inactive,
                v.widgets.hovered,
                v.widgets.active,
                v.widgets.open,
            ] {
                for ink in [
                    state.bg_fill,
                    state.weak_bg_fill,
                    state.fg_stroke.color,
                    state.bg_stroke.color,
                ] {
                    neutral(ink);
                }
                // A radio dot uses the foreground and the disc uses the solid fill.
                assert!(state.fg_stroke.color.r().abs_diff(state.bg_fill.r()) > 100);
            }
        }
        let pair = theme::theme_at(0, &[]);
        neutral(theme::rgb(pair.light));
        neutral(theme::rgb(pair.dark));
    }
    Ok(())
}

pub(super) fn releases(app: &mut App) {
    let of = |provider: Provider, title: &str, page: &str, date: &str| news::Item {
        provider,
        title: title.into(),
        url: format!("https://{page}"),
        date: date.into(),
        published: 0,
        summary: String::new(),
        desktop_mention: false,
        pinned: false,
        unread: true,
        note: String::new(),
    };
    let codex = "developers.openai.com/codex/changelog/";
    let mut items = vec![
        of(Provider::Codex, "Codex CLI 0.178.0", codex, "21 Dec"),
        of(
            Provider::Claude,
            "Claude Code 2.1.0",
            "claude.com/changelog",
            "19 Dec",
        ),
        of(
            Provider::Codex,
            "Worktrees in the desktop app",
            codex,
            "16 Dec",
        ),
        of(Provider::Codex, "Codex CLI 0.177.4", codex, "12 Dec"),
    ];
    items[0].summary =
        "Resume picks up where an interrupted turn stopped, and review reads whole files.".into();
    items[2].pinned = true;
    items[2].note = "Compare with worktrees in initd.".into();
    items[2].unread = false;
    items[3].unread = false;
    app.desk.news.items = items;
    app.desk.news.changes = vec!["Codex · codex-cli 0.176.2 → codex-cli 0.177.4".into()];
}

#[test]
fn a_provider_and_its_release_notes_open_over_the_settings_and_lead_back() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    provider_versions(&mut app);
    app.setup.info[1].exe = "/opt/tools/codex".into();
    releases(&mut app);
    app.dialog = Dialog::Setup;
    let go = |app: &mut App, name: &str| {
        let t = ctx.input(|i| i.time);
        let out = settled(app, &ctx, size, t + 0.5);
        let at = label_pos(&out, name);
        click(app, &ctx, size, at);
        let t = ctx.input(|i| i.time);
        settled(app, &ctx, size, t + 0.5)
    };
    let out = settled(&mut app, &ctx, size, 0.);
    label_pos(&out, "2 new");
    let out = go(&mut app, "Codex");
    for text in ["Signed in · 0.177.4", "/opt/tools/codex", "1 new"] {
        label_pos(&out, text);
    }
    go(&mut app, "Models");
    assert!(app.page == Some(settings::Page::Provider(Provider::Codex, true)));
    let out = go(&mut app, "What’s new");
    label_pos(&out, "Codex release notes");
    // Only its own, and what changed in the installed one.
    let changed = "0.176.2 → 0.177.4 · Latest 0.178.0";
    label_pos(&out, changed);
    assert!(!shows(&out, "Claude Code 2.1.0") && !shows(&out, "Claude changelog"));
    let out = go(&mut app, "Codex CLI");
    label_pos(&out, "0.176.2");
    let out = go(&mut app, "Codex CLI 0.178.0");
    assert!(!app.desk.news.items[0].unread);
    assert!(mentions(&out, "Resume picks up"));
    label_pos(&out, "Open release notes");
    let pin = button_pos(&out, "Pin · Codex CLI 0.178.0");
    click(&mut app, &ctx, size, pin);
    assert!(app.desk.news.items[0].pinned);
    let out = go(&mut app, "Pinned only");
    label_pos(&out, "Codex CLI 0.178.0");
    assert!(!shows(&out, "Codex CLI 0.177.4") && !shows(&out, changed));
    go(&mut app, "Pinned only");
    // What is new in Claude stays new.
    go(&mut app, "Mark all read");
    assert!(app.desk.news.changes.is_empty() && app.desk.news.items[1].unread);
    let back = |app: &mut App| {
        let t = ctx.input(|i| i.time);
        frame(app, &ctx, size, t + 0.1, stroke(Key::Escape));
        settled(app, &ctx, size, t + 0.5)
    };
    let out = back(&mut app);
    assert!(app.page == Some(settings::Page::Provider(Provider::Codex, false)));
    label_pos(&out, "Program");
    let out = back(&mut app);
    assert!(app.page.is_none() && app.dialog == Dialog::Setup);
    label_pos(&out, "1 new");
    let out = go(&mut app, "Release notes");
    label_pos(&out, "Claude Code 2.1.0");
    assert!(shows(&out, "Claude changelog"));
    // Another page of the settings does not keep it open.
    app.dialog = Dialog::Chat;
    render(&mut app, &ctx, size, 90.);
    assert!(app.page.is_none());
    Ok(())
}

#[test]
fn the_keyboard_stays_on_models_and_the_version_is_checked_behind_a_picture() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    provider_versions(&mut app);
    app.dialog = Dialog::Setup;
    settled(&mut app, &ctx, size, 0.);
    let codex = Provider::Codex;
    let page = settings::Page::Provider(codex, false);
    app.open_page(page, Some(egui::Id::new("a line")), &ctx);
    let out = render(&mut app, &ctx, size, 0.2);
    let mut commands = out.viewport_output.values().flat_map(|v| &v.commands);
    let which = commands.find_map(|command| match command {
        egui::ViewportCommand::Screenshot(which) => Some(which.clone()),
        _ => None,
    });
    let window = egui::ColorImage::filled(size.map(|side| side as usize), Color32::GRAY);
    let picture = egui::Event::Screenshot {
        viewport_id: egui::ViewportId::ROOT,
        user_data: which.unwrap(),
        image: window.into(),
    };
    frame(&mut app, &ctx, size, 0.3, vec![picture]);
    let focus = |out: &egui::FullOutput| {
        let tree = out.platform_output.accesskit_update.as_ref().unwrap();
        let node = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
        let name = node.and_then(|(_, n)| n.label().map(str::to_owned));
        name.unwrap_or_default()
    };
    let mut time = 0.4;
    let mut hit = |app: &mut App, k: Key| {
        time += 0.1;
        frame(app, &ctx, size, time, vec![key(k)]);
        time += 0.1;
        render(app, &ctx, size, time)
    };
    for _ in 0..12 {
        if focus(&hit(&mut app, Key::Tab)).starts_with("Models") {
            break;
        }
    }
    for open in [true, false] {
        let out = hit(&mut app, Key::Enter);
        assert!(app.page == Some(settings::Page::Provider(codex, open)));
        assert!(focus(&out).starts_with("Models"), "{}", focus(&out));
    }
    // The list of the providers is not drawn now, so this is up to the page.
    app.setup.versions = Default::default();
    render(&mut app, &ctx, size, 9.);
    let [claude, codex] = &app.setup.versions;
    assert!(matches!(claude, VersionCheck::Unchecked));
    assert!(matches!(codex, VersionCheck::Checking));
    Ok(())
}

#[test]
fn the_updater_waits_for_running_tasks() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    provider_versions(&mut app);
    let codex = Provider::Codex;
    running(&mut app, &ctx, codex, working(), 42);
    app.dialog = Dialog::Setup;
    settled(&mut app, &ctx, size, 0.);
    app.open_page(settings::Page::Provider(codex, false), None, &ctx);
    app.setup.confirm_update = Some(codex);
    render(&mut app, &ctx, size, 0.5);
    let out = settled(&mut app, &ctx, size, 1.);
    click(&mut app, &ctx, size, label_pos(&out, "Run updater"));
    assert!(!app.setup.updating[1] && app.setup.confirm_update == Some(codex));
    // Without the task it starts. There is no such program here.
    app.jobs.clear();
    app.setup.info[1].exe = "/absent/codex".into();
    app.tell("The Codex update failed.".into(), false);
    let time = ctx.input(|i| i.time);
    let out = settled(&mut app, &ctx, size, time + 0.5);
    click(&mut app, &ctx, size, label_pos(&out, "Run updater"));
    // It may have failed already.
    let started = app.setup.updating[1] || app.setup.update_result[1].is_some();
    assert!(started && app.setup.confirm_update.is_none());
    assert!(app.notice.is_empty(), "that was the last time");
    Ok(())
}

#[test]
fn the_line_of_a_provider_says_what_is_wrong_and_has_the_button_for_it() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    provider_versions(&mut app);
    app.dialog = Dialog::Setup;
    let mut time = 0.;
    let mut look = |app: &mut App, texts: &[&str]| {
        time += 1.;
        let out = settled(app, &ctx, size, time);
        for text in texts {
            label_pos(&out, text);
        }
    };
    app.setup.info[0].signed_in = false;
    app.setup.info[0].exe = "/opt/tools/claude".into();
    app.setup.info[1].models.clear();
    look(
        &mut app,
        &[
            "Check sign-in",
            "Sign in to Claude…",
            "No models",
            "Load models…",
        ],
    );
    app.setup.info[0] = Default::default();
    app.setup.info[1].models = vec![model::Model::default()];
    app.setup.info[1].notice = "Model list unavailable".into();
    look(
        &mut app,
        &[
            "Not found",
            "Set up Claude Code…",
            "Model list unavailable",
            "Update to 0.178.0…",
        ],
    );
    app.setup.info[1].notice.clear();
    app.setup.info[1].exe = "/Applications/Codex.app/Contents/Resources/codex".into();
    look(&mut app, &["0.178.0 is out"]);
    Ok(())
}

/// Every page of the settings, with what opens over some of them.
pub(super) fn pictures(
    ctx: &Context,
    mut draw: impl FnMut(&mut App, &str, [u32; 2]) -> Result<()>,
) -> Result<()> {
    let (size, small) = ([1100, 720], [790, 570]);
    for (scheme, end) in [(Scheme::Dark, ""), (Scheme::Light, "-light")] {
        let (_dir, mut app, _clicks) = app()?;
        app.desk.appearance.scheme = scheme;
        app.changed(ctx);
        let mut shot = |app: &mut App, name: &str| -> Result<()> {
            for (size, tail) in [(size, ""), (small, "-small")] {
                // The picture behind a page is of the window in this size.
                if let Some(page) = app.page.take() {
                    let ask = app.setup.confirm_update;
                    draw(app, &format!("settings-before-{name}{end}{tail}"), size)?;
                    app.open_page(page, None, ctx);
                    app.setup.confirm_update = ask;
                }
                draw(app, &format!("settings-{name}{end}{tail}"), size)?;
            }
            Ok(())
        };
        for (name, page) in [
            ("appearance", Dialog::Appearance),
            ("chat", Dialog::Chat),
            ("notifications", Dialog::Notifications),
        ] {
            app.dialog = page;
            #[cfg(target_os = "macos")]
            notifications::attach(&mut app, false);
            shot(&mut app, name)?;
        }
        provider_versions(&mut app);
        for (info, names) in app.setup.info.iter_mut().zip([
            ["Opus", "Sonnet", "Haiku"],
            ["GPT-5.5", "GPT-5.5 Codex", "GPT-5.5 mini"],
        ]) {
            info.models = names
                .map(|name| model::Model {
                    name: name.into(),
                    ..Default::default()
                })
                .into();
        }
        for (info, cli) in app.setup.info.iter_mut().zip(["claude", "codex"]) {
            info.exe = format!("/opt/homebrew/bin/{cli}").into();
        }
        releases(&mut app);
        app.desk.news.checked = jiff::Timestamp::now().as_second() - 120;
        app.dialog = Dialog::Setup;
        shot(&mut app, "providers")?;
        let codex = Provider::Codex;
        let pages = [
            ("provider", settings::Page::Provider(codex, false)),
            ("provider-models", settings::Page::Provider(codex, true)),
            ("releases", settings::Page::Notes(None)),
        ];
        for (name, page) in pages {
            if name == "releases" {
                let first = &app.desk.news.items[0];
                app.setup.release = Some((first.url.clone(), first.title.clone()));
            }
            app.page = Some(page);
            shot(&mut app, name)?;
        }
        let page = settings::Page::Provider(codex, false);
        app.page = Some(page);
        app.setup.confirm_update = Some(codex);
        shot(&mut app, "provider-update")?;
        app.setup.confirm_update = None;
        app.setup.checking[1] = true;
        app.page = Some(page);
        shot(&mut app, "provider-busy")?;
        app.page = None;
        shot(&mut app, "providers-busy")?;
        app.setup.checking[1] = false;
        app.setup.info[0].signed_in = false;
        app.setup.info[1] = Default::default();
        shot(&mut app, "providers-setup")?;
        app.dialog = Dialog::Learning;
        shot(&mut app, "learning-off")?;
        skillopt::storefront(&mut app);
        shot(&mut app, "learning")?;
        app.edit_learning(Provider::Codex);
        app.page = Some(settings::Page::Suggestions);
        shot(&mut app, "learning-suggestions")?;
        app.page = Some(settings::Page::Learning);
        shot(&mut app, "learning-help")?;
        app.page = None;
        skillopt::storefront_idle(&mut app);
        skillopt::storefront_proposal(&mut app);
        shot(&mut app, "learning-idle")?;
        app.edit_learning(Provider::Codex);
        app.page = Some(settings::Page::Rules);
        shot(&mut app, "learning-rules")?;
        app.page = None;
        #[cfg(target_os = "macos")]
        {
            app.dialog = Dialog::Notifications;
            notifications::attach(&mut app, true);
            shot(&mut app, "notifications-blocked")?;
        }
        app.dialog = Dialog::About;
        shot(&mut app, "about")?;
        app.page = Some(settings::Page::Licenses);
        shot(&mut app, "licenses")?;
        app.page = None;
        app.desk.news.app.latest = Some("0.4.0".into());
        shot(&mut app, "about-update")?;
        app.dialog = Dialog::None;
        #[cfg(any(windows, target_os = "macos"))]
        {
            _clicks.enable_accesskit();
            app.dock.loaded_browser("https://example.org/");
            let out = settled(&mut app, &_clicks, size, 0.);
            let settings = button_pos(&out, "Browser settings");
            click(&mut app, &_clicks, size, settings);
            shot(&mut app, "browser")?;
        }
    }
    Ok(())
}
