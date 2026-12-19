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
            let event = egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            };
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
        (Role::TextInput, "Search files, sessions and actions".into())
    );
    assert_eq!(
        press(Key::Tab, egui::Modifiers::NONE),
        (Role::Button, "Message".into())
    );
    assert_eq!(
        press(Key::Tab, egui::Modifiers::SHIFT),
        (Role::TextInput, "Search files, sessions and actions".into())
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
    render(&mut app, &ctx, size, 0.);
    let update = render(&mut app, &ctx, size, 0.1)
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
