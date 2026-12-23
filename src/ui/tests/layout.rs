use super::*;
use egui::{Event, Pos2, Rect, pos2};

fn steady(before: Pos2, after: Pos2) {
    assert!(
        before.distance(after) < 1.,
        "Control moved from {before:?} to {after:?}"
    );
}

fn popup(ctx: &Context, name: &str) -> Rect {
    ctx.memory(|m| m.area_rect(egui::Id::new(name))).unwrap()
}

#[test]
fn permissions_keep_the_same_geometry_for_every_hint() -> Result<()> {
    for scheme in [crate::store::Scheme::Dark, crate::store::Scheme::Light] {
        for p in BOTH {
            let (_dir, mut app, ctx) = app()?;
            app.desk.appearance.scheme = scheme;
            let size = [1140, 750];
            app.sidebar = false;
            app.desk.session_mut().order.route = Route::Single(p);
            let mode = p.modes().last().unwrap().0;
            app.desk.session_mut().order.profiles[p as usize].mode = mode.into();
            app.setup.info[p as usize].models.push(model::Model {
                auto: true,
                ..Default::default()
            });
            let id = "composer permissions";
            egui::Popup::open_id(&ctx, egui::Id::new(id));
            render(&mut app, &ctx, size, 0.);
            let first = render(&mut app, &ctx, size, 0.1);
            let bounds = popup(&ctx, id);
            let anchor = label_pos(&first, "Permissions");
            let modes = p.modes();
            for (i, &(key, title)) in modes.iter().enumerate() {
                let x = bounds.left()
                    + 14.
                    + (bounds.width() - 28.) * (i as f32 + 0.5) / modes.len() as f32;
                let t = 0.3 + i as f64 * 0.4;
                frame(
                    &mut app,
                    &ctx,
                    size,
                    t,
                    vec![Event::PointerMoved(pos2(x, anchor.y + 36.))],
                );
                let out = render(&mut app, &ctx, size, t + 0.1);
                steady(anchor, label_pos(&out, "Permissions"));
                let actual = popup(&ctx, id);
                steady(bounds.min, actual.min);
                steady(bounds.max, actual.max);
                assert!(
                    out.shapes
                        .iter()
                        .any(|s| matches!(&s.shape,egui::Shape::Text(t)
                    if t.galley.text()==title && bounds.contains(t.pos))),
                    "No hint for {title}"
                );
                // Exercise each provider’s two-line description, including the
                // elevated access mode, on the platform’s actual text metrics.
                let hint = match key {
                    "never" => "Work inside the workspace. Deny requests for more access.",
                    "plan" => "Explore the project and plan changes before editing.",
                    "bypassPermissions" | "danger-full-access" => {
                        "Allow commands and edits without approval prompts."
                    }
                    _ => continue,
                };
                let (text, clip) = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == hint => Some((t, s.clip_rect)),
                        _ => None,
                    })
                    .expect("permission details");
                let rect = Rect::from_min_size(text.pos, text.galley.size());
                assert_eq!(text.galley.rows.len(), 2, "{hint}");
                assert!(bounds.shrink(5.).intersect(clip).contains_rect(rect));
                assert!((rect.left() - bounds.left() - 13.).abs() < 1.);
            }
            assert_eq!(app.desk.session().order.profiles[p as usize].mode, mode);
        }
    }
    Ok(())
}

#[test]
fn model_picker_stays_anchored_when_effort_changes() -> Result<()> {
    for size in [[790, 570], [1060, 730], [1480, 840]] {
        let (_dir, mut app, ctx) = app()?;
        app.sidebar = false;
        app.setup.info[0].models.push(model::Model {
            id: "opus".into(),
            name: "Opus 5.6".into(),
            efforts: ["low", "medium", "high", "xhigh", "max"]
                .map(String::from)
                .to_vec(),
            ..Default::default()
        });
        app.desk.session_mut().order.profiles[0].model = "opus".into();
        let id = "composer models";
        egui::Popup::open_id(&ctx, egui::Id::new(id));
        render(&mut app, &ctx, size, 0.);
        let mut out = render(&mut app, &ctx, size, 0.2);
        let before = popup(&ctx, id);
        let first = label_pos(&out, "Reasoning");
        for (text, level) in [("Extra high", "xhigh"), ("Low", "low"), ("Default", "")] {
            let at = label_pos(&out, text);
            out = click(&mut app, &ctx, size, at);
            assert_eq!(app.desk.session().order.profiles[0].effort, level);
            let after = popup(&ctx, id);
            steady(before.min, after.min);
            steady(before.max, after.max);
            steady(first, label_pos(&out, "Reasoning"));
            steady(at, label_pos(&out, text));
        }
    }
    Ok(())
}

#[test]
fn checking_installed_and_latest_versions_keeps_settings_still() -> Result<()> {
    for size in [[790, 570], [1127, 727], [1564, 1230]] {
        let (_dir, mut app, ctx) = app()?;
        provider_versions(&mut app);
        app.dialog = Dialog::Setup;
        render(&mut app, &ctx, size, 0.);
        let idle = render(&mut app, &ctx, size, 0.15);
        let marks = [
            "Check again",
            "Codex",
            "Provider updates",
            "Check daily while open",
        ];
        let anchor = marks.map(|label| label_pos(&idle, label));
        let footer = (size[1] > 600).then(|| {
            (
                label_pos(&idle, "Check now"),
                label_pos(&idle, "Mark all read"),
            )
        });
        for (i, state) in [(true, true), (false, true), (true, false), (false, false)]
            .into_iter()
            .enumerate()
        {
            app.setup.checking = [state.0; 2];
            app.setup.feed_busy = [state.1; 2];
            for version in &mut app.setup.versions {
                *version = if state.1 {
                    VersionCheck::Checking
                } else {
                    VersionCheck::Checked(Instant::now())
                };
            }
            let out = render(&mut app, &ctx, size, 0.3 + i as f64 * 0.15);
            for (name, pos) in marks.iter().zip(anchor) {
                steady(pos, label_pos(&out, name));
            }
            if let Some((check, read)) = footer {
                steady(read, label_pos(&out, "Mark all read"));
                steady(
                    check,
                    label_pos(&out, if state.1 { "Checking…" } else { "Check now" }),
                );
            }
        }
        let out = click(&mut app, &ctx, size, label_pos(&idle, "Update to 0.178.0…"));
        assert!(app.dialog == Dialog::Setup);
        steady(anchor[1], label_pos(&out, "Codex"));
        let out = click(&mut app, &ctx, size, label_pos(&out, "Cancel"));
        assert!(app.dialog == Dialog::Setup && app.setup.confirm_update.is_none());
        steady(anchor[2], label_pos(&out, "Provider updates"));
    }
    Ok(())
}

#[test]
fn folders_fit_then_resize_and_reset() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let roots: Vec<_> = (0..12)
        .map(|i| {
            let root = dir.path().join(format!("folder-{i}"));
            std::fs::create_dir(&root)?;
            std::fs::write(root.join("example.txt"), "test")?;
            model::normalise(&root)
        })
        .collect::<Result<_>>()?;
    app.desk.session_mut().folders = roots.clone();
    app.explorer.get_mut(&0).unwrap().workspace = workspace::scan(roots);
    app.explorer.get_mut(&0).unwrap().repo = 11;
    let size = [1100, 900];
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    let at = button_pos(&out, "Resize folder list");
    for i in 0..12 {
        assert!(label_pos(&out, &format!("folder-{i}")).y < at.y);
    }
    assert!(label_pos(&out, "example.txt").y > at.y);
    let to = at - egui::vec2(0., 180.);
    let press = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::NONE,
    };
    for (i, events) in [
        vec![Event::PointerMoved(at), press(at, true)],
        vec![Event::PointerMoved(to)],
        vec![press(to, false)],
    ]
    .into_iter()
    .enumerate()
    {
        frame(&mut app, &ctx, size, 0.3 + i as f64 * 0.1, events);
    }
    let out = render(&mut app, &ctx, size, 0.7);
    steady(to, button_pos(&out, "Resize folder list"));
    assert!(label_pos(&out, "folder-11").y < to.y);
    assert!(label_pos(&out, "example.txt").y > to.y);
    click(&mut app, &ctx, size, to);
    let out = click(&mut app, &ctx, size, to);
    steady(at, button_pos(&out, "Resize folder list"));
    let small = [790, 570];
    render(&mut app, &ctx, small, 1.8);
    let out = render(&mut app, &ctx, small, 2.);
    assert!(button_pos(&out, "Resize folder list").y < 440.);
    label_pos(&out, "folder-11");
    label_pos(&out, "example.txt");
    let out = render(&mut app, &ctx, size, 2.2);
    steady(at, button_pos(&out, "Resize folder list"));
    Ok(())
}

#[test]
fn current_step_follows_the_stream_and_steer_failure_restores_order() -> Result<()> {
    use crate::provider::{Signal, StepUpdate};
    for p in BOTH {
        let (dir, mut app, ctx) = app()?;
        let s = app.desk.session_mut();
        s.folders = vec![dir.path().to_owned()];
        s.order.route = Route::Single(p);
        let mut input = Entry::output("You", "Find the requirements");
        input.input = true;
        s.history.push(input);
        let reply = "Checking the project files.";
        let tool = "Using ToolSearch";
        let job = Job::replay(
            s.order.route,
            vec![
                (p, Signal::Delta(reply.into())),
                (
                    p,
                    Signal::Step(StepUpdate {
                        id: "one".into(),
                        doing: tool.into(),
                        ..Default::default()
                    }),
                ),
                (p, Signal::SteerReady("test".into())),
            ],
            Duration::from_secs(8),
            s,
            &ctx,
        );
        app.jobs.insert(0, job);
        let size = [1100, 900];
        render(&mut app, &ctx, size, 0.);
        let out = render(&mut app, &ctx, size, 0.2);
        let y = label_pos(&out, reply).y;
        let mut positions = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == tool => Some(t.pos.y),
                _ => None,
            })
            .collect::<Vec<_>>();
        positions.sort_by(f32::total_cmp);
        assert!(
            positions.len() == 2
                && (0.0..55.).contains(&(positions[0] - y))
                && positions[1] > y + 200.,
            "{p:?} {y} {positions:?}"
        );
        let s = app.desk.session_mut();
        for text in ["first", "correction", "last"] {
            s.queue.push_back(Pending {
                order: s.order.clone(),
                draft: Draft {
                    text: text.into(),
                    ..Default::default()
                },
            });
        }
        s.draft.text = "not queued".into();
        assert!(app.jobs[&0].steer_input(s, Some(1)).is_ok());
        // Replay has a disconnected control channel.
        assert!(app.steer_input(Some(1)).is_err());
        let s = app.desk.session();
        assert_eq!(s.draft.text, "not queued");
        assert!(s.steering.is_none());
        assert_eq!(
            s.queue
                .iter()
                .map(|q| q.draft.text.as_str())
                .collect::<Vec<_>>(),
            ["first", "correction", "last"]
        );
    }
    Ok(())
}

#[test]
fn unrestricted_prompt_stays_compact_and_cancel_keeps_permissions() -> Result<()> {
    for scheme in [crate::store::Scheme::Dark, crate::store::Scheme::Light] {
        for p in BOTH {
            let (_dir, mut app, ctx) = app()?;
            app.desk.appearance.scheme = scheme;
            let old = app.desk.session().order.profiles[p as usize].mode.clone();
            for size in [[790, 570], [1150, 1440]] {
                app.dialog = Dialog::Unsafe(p, p.modes().last().unwrap().0.into());
                let t = ctx.input(|i| i.time);
                render(&mut app, &ctx, size, t + 0.1);
                let out = render(&mut app, &ctx, size, t + 0.2);
                let rect = ctx
                    .memory(|m| {
                        m.area_rect(egui::Id::new(("dialog", "Allow unrestricted access?")))
                    })
                    .unwrap();
                assert!(rect.height() < 325., "{rect:?}");
                let cancel = label_pos(&out, "Cancel");
                let allow = label_pos(&out, "Allow in this session");
                assert!((allow.y - cancel.y).abs() < 2. && rect.bottom() - cancel.y < 48.);
                click(&mut app, &ctx, size, cancel);
                assert!(app.dialog == Dialog::None);
                assert_eq!(app.desk.session().order.profiles[p as usize].mode, old);
            }
        }
    }
    Ok(())
}

#[test]
fn visible_agent_arc_rotates_and_honours_reduced_motion() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    app.tab = Tab::Agents;
    app.sidebar = true;
    let s = app.desk.session_mut();
    let p = Provider::Claude;
    s.folders = vec![dir.path().to_owned()];
    let job = Job::replay(
        Route::Single(p),
        vec![(
            p,
            crate::provider::Signal::Agent {
                id: "a".into(),
                description: "Validate".into(),
                status: "running".into(),
            },
        )],
        Duration::from_secs(4),
        s,
        &ctx,
    );
    app.jobs.insert(0, job);
    let arc = |out: egui::FullOutput| {
        out.shapes.into_iter().find_map(|s| match s.shape {
            egui::Shape::Path(path)
                if path.points.len() == 25 && (path.stroke.width - 1.8).abs() < 0.01 =>
            {
                Some(path.points[0])
            }
            _ => None,
        })
    };
    let size = [1130, 890];
    render(&mut app, &ctx, size, 0.);
    let first = arc(render(&mut app, &ctx, size, 0.2)).unwrap();
    let later = arc(render(&mut app, &ctx, size, 0.45)).unwrap();
    assert!(later.distance(first) > 5.);
    app.desk.appearance.reduce_motion = true;
    assert!(arc(render(&mut app, &ctx, size, 0.6)).is_none());
    Ok(())
}

#[test]
fn jetbrains_grey_changes_surfaces_without_renumbering_custom_themes() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let mut pair = theme::theme_at(0, &[]);
    pair.name = "Original".into();
    app.desk.themes.push(pair);
    assert_eq!(theme::theme_at(8, &app.desk.themes).name, "Original");
    app.dialog = Dialog::Appearance;
    let size = [1170, 900];
    for (scheme, canvas) in [
        (crate::store::Scheme::Light, [255, 255, 255]),
        (crate::store::Scheme::Dark, [31; 3]),
    ] {
        app.desk.appearance.scheme = scheme;
        let t = ctx.input(|i| i.time);
        render(&mut app, &ctx, size, t + 0.1);
        let out = render(&mut app, &ctx, size, t + 0.2);
        click(&mut app, &ctx, size, label_pos(&out, "JetBrains Grey"));
        assert_eq!(app.desk.appearance.theme, theme::JETBRAINS_GREY);
        assert_eq!(colors().canvas, theme::rgb(canvas));
    }
    Ok(())
}

#[test]
fn permission_button_fits_the_current_caption_and_keeps_its_right_edge() -> Result<()> {
    for scheme in [crate::store::Scheme::Dark, crate::store::Scheme::Light] {
        let (_dir, mut app, ctx) = app()?;
        app.desk.appearance.scheme = scheme;
        app.sidebar = false;
        let size = [1140, 750];
        render(&mut app, &ctx, size, 0.);
        let mut edge = None;
        for provider in BOTH {
            app.desk.session_mut().order.route = Route::Single(provider);
            app.setup.info[provider as usize].models.push(model::Model {
                auto: true,
                ..Default::default()
            });
            for (i, &(mode, label)) in provider.modes().iter().enumerate() {
                app.desk.session_mut().order.profiles[provider as usize].mode = mode.into();
                let out = render(
                    &mut app,
                    &ctx,
                    size,
                    0.1 + provider as usize as f64 + i as f64 * 0.1,
                );
                let caption = if mode == "never" {
                    "Workspace · deny"
                } else {
                    label
                };
                let center = label_pos(&out, caption);
                let button = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Rect(r)
                            if r.rect.contains(center) && (r.rect.height() - 23.).abs() < 1. =>
                        {
                            Some(r.rect)
                        }
                        _ => None,
                    })
                    .expect("permission trigger");
                let text = out
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t)
                            if t.galley.text() == caption && button.contains(t.pos) =>
                        {
                            Some(t.galley.size().x)
                        }
                        _ => None,
                    })
                    .expect("visible caption");
                assert!(
                    (button.width() - text - 45.).abs() < 1.,
                    "{caption} {button:?}"
                );
                steady(
                    *edge.get_or_insert(button.right_center()),
                    button.right_center(),
                );
            }
        }
    }
    Ok(())
}

#[test]
fn installer_diagnostics_stay_out_of_provider_cards() -> Result<()> {
    for scheme in [crate::store::Scheme::Light, crate::store::Scheme::Dark] {
        let (_dir, mut app, ctx) = app()?;
        provider_versions(&mut app);
        app.desk.appearance.scheme = scheme;
        app.dialog = Dialog::Setup;
        let size = [790, 570];
        let log = "example terminal output";
        render(&mut app, &ctx, size, 0.);
        let idle = render(&mut app, &ctx, size, 0.1);
        let anchor = label_pos(&idle, "Codex");
        for (i, (status, result)) in [
            ("Installing update…", None),
            ("Up to date", Some(Ok(log.to_owned()))),
            ("Update failed", Some(Err(log.to_owned()))),
        ]
        .into_iter()
        .enumerate()
        {
            app.setup.updating[0] = result.is_none();
            app.setup.update_result[0] = result;
            let out = render(&mut app, &ctx, size, 0.3 + i as f64 * 0.2);
            steady(anchor, label_pos(&out, "Codex"));
            label_pos(&out, status);
            assert!(
                !out.shapes.iter().any(
                    |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains(log))
                )
            );
            if i == 2 {
                let opened = click(&mut app, &ctx, size, label_pos(&out, "Details"));
                label_pos(&opened, log);
            }
        }
    }
    Ok(())
}
