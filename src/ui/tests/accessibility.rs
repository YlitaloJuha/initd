use super::*;
use egui::accesskit::{Action, Role};

#[test]
fn composer_announces_suggestions_and_send_availability() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    app.desk.session_mut().folders = vec![dir.path().to_owned()];
    let mut time = 0.;
    let mut tree = |app: &mut App| {
        time += 0.1;
        render(app, &ctx, [1240, 800], time)
            .platform_output
            .accesskit_update
            .unwrap()
    };
    tree(&mut app);
    let empty = tree(&mut app);
    let drafts: std::collections::HashSet<_> = empty
        .nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::Button)
        .filter_map(|(_, node)| node.label())
        .filter(|name| name.starts_with("Use this draft"))
        .collect();
    assert_eq!(drafts.len(), 3);
    app.desk.session_mut().draft.text = "Hello".into();
    for (update, enabled) in [(empty, false), (tree(&mut app), true)] {
        let send = update
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Send"))
            .unwrap();
        assert_eq!(send.1.is_disabled(), !enabled);
        for action in [Action::Click, Action::Focus] {
            assert_eq!(send.1.supports_action(action), enabled);
        }
    }
    Ok(())
}

#[test]
fn keyboard_dialog_dismissal_returns_to_message() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [1240, 800];
    render(&mut app, &ctx, size, 0.);
    let mut time = 0.;
    let mut press = |key, modifiers| {
        for pressed in [true, false] {
            time += 0.04;
            let event = key_with(key, pressed, modifiers);
            frame_at_scale(&mut app, &ctx, size, time, vec![event], 1., modifiers);
        }
        time += 0.04;
        let tree = render(&mut app, &ctx, size, time)
            .platform_output
            .accesskit_update
            .unwrap();
        tree.nodes
            .iter()
            .find(|(id, _)| *id == tree.focus)
            .map(|(_, node)| (node.role(), node.label().unwrap_or_default().to_owned()))
            .unwrap()
    };
    assert_eq!(
        press(Key::L, command()),
        (Role::MultilineTextInput, "Message".into())
    );
    assert_eq!(
        press(Key::K, command()),
        (
            Role::TextInput,
            "Search files, sessions, messages and actions".into()
        )
    );
    assert_eq!(
        press(Key::Tab, egui::Modifiers::NONE),
        (Role::Button, "Message".into())
    );
    assert_eq!(
        press(Key::Tab, egui::Modifiers::SHIFT),
        (
            Role::TextInput,
            "Search files, sessions, messages and actions".into()
        )
    );
    assert_eq!(
        press(Key::Escape, egui::Modifiers::NONE),
        (Role::MultilineTextInput, "Message".into())
    );
    press(Key::U, command());
    assert_eq!(
        press(Key::Escape, egui::Modifiers::NONE),
        (Role::MultilineTextInput, "Message".into())
    );
    Ok(())
}

#[test]
fn appearance_controls_have_accessible_names() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    app.dialog = Dialog::Appearance;
    let size = [1240, 880];
    let update = settled(&mut app, &ctx, size, 0.)
        .platform_output
        .accesskit_update
        .unwrap();
    for role in [Role::ComboBox, Role::Slider, Role::SpinButton] {
        let controls = update
            .nodes
            .iter()
            .filter(|(_, node)| node.role() == role)
            .collect::<Vec<_>>();
        assert!(!controls.is_empty(), "Missing {role:?}");
        for (_, node) in controls {
            assert!(
                node.label().is_some_and(|s| !s.is_empty())
                    || node
                        .labelled_by()
                        .iter()
                        .any(|label| update
                            .nodes
                            .iter()
                            .any(|(id, text)| id == label
                                && text.value().is_some_and(|s| !s.is_empty()))),
                "Unnamed {role:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn keyboard_focus_and_unicode_paste_survive_dpi_and_zoom_changes() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    app.desk.session_mut().folders = vec![dir.path().to_owned()];
    let mut time = 0.;
    app.desk.appearance.chat_size = 24;
    app.desk.appearance.code_size = 22;
    let mut expected = String::new();
    for (scale, zoom, scheme) in [
        (1., 100, crate::store::Scheme::Dark),
        (1.25, 125, crate::store::Scheme::Light),
        (2., 150, crate::store::Scheme::Dark),
        (1., 100, crate::store::Scheme::Light),
    ] {
        app.desk.appearance.scale = zoom;
        app.desk.appearance.scheme = scheme;
        let mut frame = |events| {
            time += 0.1;
            frame_at_scale(
                &mut app,
                &ctx,
                [1240, 800],
                time,
                events,
                scale,
                egui::Modifiers::NONE,
            )
        };
        frame(vec![]);
        frame(vec![]);
        for pressed in [true, false] {
            frame(vec![key_with(Key::L, pressed, command())]);
        }
        let text = "Ää Ω 日本語 🦊\n";
        expected.push_str(text);
        let out = frame(vec![egui::Event::Paste(text.into())]);
        let tree = out.platform_output.accesskit_update.unwrap();
        assert!(
            tree.nodes
                .iter()
                .any(|(id, node)| *id == tree.focus && node.label() == Some("Message"))
        );
        assert!((out.pixels_per_point - scale * 1.1 * f32::from(zoom) / 100.).abs() < 0.01);
        assert_eq!(app.desk.session().draft.text, expected);
        assert!(app.jobs.is_empty());
        // Letting go of the key after a text paste does not also attach the
        // clipboard's picture.
        time += 0.1;
        let release = vec![key_with(Key::V, false, command())];
        frame_at_scale(&mut app, &ctx, [1240, 800], time, release, scale, command());
        assert!(!app.paint.saving(0));
    }
    Ok(())
}

#[test]
fn action_text_keeps_contrast_on_saturated_custom_themes() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let mut custom = theme::theme_at(0, &[]);
    app.desk.appearance.theme = theme::PRESETS.len();
    for scheme in [crate::store::Scheme::Dark, crate::store::Scheme::Light] {
        app.desk.appearance.scheme = scheme;
        for rgb in [
            [255, 255, 255],
            [0, 255, 0],
            [255, 0, 0],
            [255, 0, 255],
            [0, 0, 0],
            [0, 255, 255],
        ] {
            custom.accent = rgb;
            app.desk.themes = vec![custom.clone()];
            theme::apply(&ctx, &app.desk.appearance, &app.desk.themes);
            let _ = ctx.run(Default::default(), |ctx| theme::frame_glow(ctx, &app.desk));
            let luminance = |color| {
                let c = egui::Rgba::from(color);
                0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b()
            };
            let bg = luminance(colors().accent);
            let fg = luminance(colors().on_accent);
            let contrast = (bg.max(fg) + 0.05) / (bg.min(fg) + 0.05);
            assert!(contrast >= 4.5, "{rgb:?} contrast {contrast}");
        }
    }
    Ok(())
}

#[test]
fn worktree_completion_does_not_restore_the_previous_tabs_composer() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [1240, 800];
    app.add_folders(vec![model::normalise(dir.path())?], &ctx);
    render(&mut app, &ctx, size, 0.);
    app.focus_prompt = true;
    render(&mut app, &ctx, size, 0.1);
    let previous = ctx
        .memory(|m| m.focused())
        .context("missing composer focus")?;
    app.open_trees();
    app.dialog_return_focus = Some(previous);
    render(&mut app, &ctx, size, 0.2);
    ctx.memory_mut(|m| m.surrender_focus(previous));
    app.tx
        .send(Message::Trees(Ok(trees::Outcome::Created(
            crate::store::SessionTemplate {
                folders: app.desk.session().folders.clone(),
                ..Default::default()
            },
            vec![],
        ))))
        .unwrap();
    for time in [0.3, 0.4] {
        let tree = render(&mut app, &ctx, size, time)
            .platform_output
            .accesskit_update
            .unwrap();
        assert!(
            tree.nodes.iter().any(|(id, _)| *id == tree.focus),
            "missing accessibility focus {:?}",
            tree.focus
        );
    }
    Ok(())
}
