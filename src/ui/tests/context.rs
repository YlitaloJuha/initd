//! The popover about the context of a chat, and what is beside it in the message box.
use super::*;

const SIZE: [u32; 2] = [1100, 720];
fn next(
    app: &mut App,
    ctx: &Context,
    size: [u32; 2],
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    let t = ctx.input(|i| i.time);
    frame(app, ctx, size, t + 0.1, events)
}
fn chat_with_usage() -> Result<(tempfile::TempDir, App, Context)> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let thread = &mut app.desk.session_mut().threads[0];
    thread.usage = model::Usage {
        used: Some(290_000),
        limit: Some(1_000_000),
    };
    thread.id = Some("one".into());
    Ok((dir, app, ctx))
}
fn open(ctx: &Context) -> bool {
    egui::Popup::is_id_open(ctx, chat::context_id())
}
/// `/context` as a person types it.
fn by_command(app: &mut App, ctx: &Context) {
    settled(app, ctx, SIZE, 0.);
    app.focus_prompt = true;
    next(app, ctx, SIZE, vec![]);
    next(app, ctx, SIZE, vec![]);
    next(app, ctx, SIZE, typed("/context"));
    next(app, ctx, SIZE, stroke(Key::Enter));
    next(app, ctx, SIZE, vec![]);
    assert!(open(ctx));
}

#[test]
fn a_request_that_comes_closes_the_context_popover() -> Result<()> {
    let size = [790, 570];
    let (_dir, mut app, ctx) = chat_with_usage()?;
    running(&mut app, &ctx, Provider::Claude, vec![], 5);
    settled(&mut app, &ctx, size, 0.);
    egui::Popup::open_id(&ctx, chat::context_id());
    next(&mut app, &ctx, size, vec![]);
    let mut ask = provider::interaction::Request::questionnaire(vec![]);
    (ask.id, ask.action, ask.reason) = (7, "Allow once", Some(String::new()));
    ask.covers = Some("Bash(cargo test:*)".into());
    running(&mut app, &ctx, Provider::Claude, vec![Signal::Ask(ask)], 5);
    for _ in 0..6 {
        next(&mut app, &ctx, size, vec![]);
    }
    let out = next(&mut app, &ctx, size, vec![]);
    let at = button_pos(&out, "Allow for this run");
    tap(&mut app, &ctx, size, at, egui::PointerButton::Primary);
    next(&mut app, &ctx, size, vec![]);
    assert!(
        app.jobs[&0].sides[0].requests.is_empty(),
        "the popover took the click"
    );
    Ok(())
}

#[test]
fn escape_in_the_context_popover_gives_the_keyboard_back() -> Result<()> {
    let (_dir, mut app, ctx) = chat_with_usage()?;
    by_command(&mut app, &ctx);
    next(&mut app, &ctx, SIZE, stroke(Key::Escape));
    next(&mut app, &ctx, SIZE, vec![]);
    assert!(!open(&ctx));
    next(&mut app, &ctx, SIZE, typed("Go on"));
    assert_eq!(app.desk.session().draft.text, "Go on");
    Ok(())
}

#[test]
fn escape_goes_back_to_the_ring_that_the_keyboard_opened() -> Result<()> {
    let (_dir, mut app, ctx) = chat_with_usage()?;
    let out = settled(&mut app, &ctx, SIZE, 0.);
    let nodes = &out.platform_output.accesskit_update.as_ref().unwrap().nodes;
    let ring = nodes
        .iter()
        .find(|(_, n)| n.label() == Some("Context use and compaction"))
        .unwrap()
        .0;
    let focus = egui::accesskit::ActionRequest {
        action: egui::accesskit::Action::Focus,
        target: ring,
        data: None,
    };
    let focus = vec![egui::Event::AccessKitActionRequest(focus)];
    for events in [
        focus,
        vec![],
        stroke(Key::Enter),
        vec![],
        stroke(Key::Tab),
        vec![],
    ] {
        next(&mut app, &ctx, SIZE, events);
    }
    assert!(open(&ctx));
    next(&mut app, &ctx, SIZE, stroke(Key::Escape));
    let out = next(&mut app, &ctx, SIZE, vec![]);
    assert!(!open(&ctx));
    assert_eq!(out.platform_output.accesskit_update.unwrap().focus, ring);
    Ok(())
}

#[test]
fn the_context_bar_has_a_track_in_both_themes() -> Result<()> {
    use crate::store::Scheme::{Dark, Light};
    for scheme in [Dark, Light] {
        let (_dir, mut app, ctx) = chat_with_usage()?;
        app.desk.appearance.scheme = scheme;
        egui::Popup::open_id(&ctx, chat::context_id());
        let out = settled(&mut app, &ctx, SIZE, 0.);
        let area = ctx.memory(|m| m.area_rect(chat::context_id())).unwrap();
        let track = out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Rect(r)
                if (r.rect.height() - 5.).abs() < 0.1 && area.contains_rect(r.rect) =>
            {
                Some(r.fill)
            }
            _ => None,
        });
        assert_ne!(track, Some(colors().bar), "{scheme:?}");
    }
    Ok(())
}

#[test]
fn a_draft_under_the_info_button_has_the_whole_width() -> Result<()> {
    for (both, text) in [
        (false, "Round the rate."),
        (true, ""),
        (true, "Round the rate."),
    ] {
        let (_dir, mut app, ctx) = chat_with_usage()?;
        app.setup.info[0].signed_in = true;
        app.setup.info[1].signed_in = both;
        app.desk.session_mut().draft.text = text.into();
        let out = settled(&mut app, &ctx, SIZE, 0.);
        let right = |name: &str| {
            let nodes = &out.platform_output.accesskit_update.as_ref().unwrap().nodes;
            let node = nodes.iter().find(|(_, n)| n.label() == Some(name));
            node.unwrap().1.bounds().unwrap().x1
        };
        assert!(
            right("Message") > right("Send") - 2.,
            "{both} {text:?}: {}",
            right("Message")
        );
    }
    Ok(())
}

#[test]
fn compact_now_says_why_it_is_off() -> Result<()> {
    let (_dir, mut app, ctx) = chat_with_usage()?;
    app.desk.session_mut().threads[0].id = None;
    egui::Popup::open_id(&ctx, chat::context_id());
    let out = settled(&mut app, &ctx, SIZE, 0.);
    next(&mut app, &ctx, SIZE, hover(label_pos(&out, "Compact now")));
    let said = (0..20).any(|_| {
        shows(
            &next(&mut app, &ctx, SIZE, vec![]),
            "There is no conversation to compact yet.",
        )
    });
    assert!(said);
    Ok(())
}

#[test]
fn the_compact_limit_has_a_name() -> Result<()> {
    let (_dir, mut app, ctx) = chat_with_usage()?;
    app.desk.session_mut().order.profiles[0].compact = Some(800_000);
    egui::Popup::open_id(&ctx, chat::context_id());
    let out = settled(&mut app, &ctx, SIZE, 0.);
    named_pos(&out, "Compact at", |role| {
        role == egui::accesskit::Role::SpinButton
    });
    Ok(())
}

#[test]
fn typing_closes_the_popover_that_lies_on_the_draft() -> Result<()> {
    let (_dir, mut app, ctx) = chat_with_usage()?;
    by_command(&mut app, &ctx);
    next(&mut app, &ctx, SIZE, typed("/co"));
    next(&mut app, &ctx, SIZE, vec![]);
    assert!(
        !open(&ctx),
        "it lies on the draft and under the suggestions"
    );
    Ok(())
}

#[cfg(unix)]
#[test]
fn compact_now_gives_the_keyboard_back() -> Result<()> {
    let f = crate::engine::tests::Fixture::new()?;
    let (_dir, mut app, ctx) = chat_with_usage()?;
    app.setup.info = f.providers.clone();
    app.desk.session_mut().folders = vec![f.root.clone()];
    by_command(&mut app, &ctx);
    let on = (0..80).any(|_| {
        next(&mut app, &ctx, SIZE, stroke(Key::Tab));
        let out = next(&mut app, &ctx, SIZE, vec![]);
        let update = out.platform_output.accesskit_update.as_ref().unwrap();
        let node = update.nodes.iter().find(|(id, _)| *id == update.focus);
        node.and_then(|(_, n)| n.label()) == Some("Compact now")
    });
    assert!(on);
    next(&mut app, &ctx, SIZE, stroke(Key::Enter));
    next(&mut app, &ctx, SIZE, vec![]);
    assert!(!open(&ctx));
    next(&mut app, &ctx, SIZE, typed("Go on"));
    assert_eq!(app.desk.session().draft.text, "Go on");
    Ok(())
}
