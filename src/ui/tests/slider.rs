//! The slider where the app uses it: the reasoning of a model, the sizes in
//! Settings and the width of the pen.
use super::*;
use egui::accesskit::{Node, Role};

const SIZE: [u32; 2] = [1060, 730];

fn node<'a>(out: &'a egui::FullOutput, name: &str) -> Option<&'a Node> {
    let tree = out.platform_output.accesskit_update.as_ref().unwrap();
    let mut nodes = tree.nodes.iter().map(|(_, node)| node);
    nodes.find(|node| node.role() == Role::Slider && node.label() == Some(name))
}

/// Where a step of a slider is, counted from zero.
pub(super) fn step(out: &egui::FullOutput, name: &str, n: usize, steps: usize) -> egui::Pos2 {
    let node = node(out, name).unwrap_or_else(|| panic!("no slider {name}"));
    let r = node.bounds().unwrap();
    // The handle keeps its radius from the ends.
    let track = r.x0 + 8. ..=r.x1 - 8.;
    let part = n as f64 / (steps - 1) as f64;
    let x = track.start() + part * (track.end() - track.start());
    egui::pos2(x as f32, ((r.y0 + r.y1) / 2.) as f32)
}

fn offer(app: &mut App, p: Provider, name: &str, efforts: &[&str], default: Option<&str>) {
    app.setup.info[p as usize].models.push(model::Model {
        id: name.to_lowercase(),
        name: name.into(),
        efforts: efforts.iter().map(|e| (*e).to_owned()).collect(),
        default_effort: default.map(String::from),
        fast: Some("fast".into()),
        ..Default::default()
    });
    app.desk.session_mut().order.profiles[p as usize].model = name.to_lowercase();
}

const CLAUDE: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
const CODEX: [&str; 4] = ["minimal", "low", "medium", "high"];

fn chooser(ctx: &Context) -> egui::Id {
    let id = egui::Id::new("composer models");
    egui::Popup::open_id(ctx, id);
    id
}

#[test]
fn reasoning_is_set_once_on_release_for_the_provider_in_view() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    offer(&mut app, Provider::Codex, "GPT-6.3", &CODEX, Some("medium"));
    offer(&mut app, Provider::Claude, "Opus", &CLAUDE, None);
    app.desk.session_mut().order.profiles[1].effort = "low".into();
    let effort = |app: &App, i: usize| app.desk.session().order.profiles[i].effort.clone();
    chooser(&ctx);
    let mut out = settled(&mut app, &ctx, SIZE, 0.);
    app.save_at = None;
    label_pos(&out, "Choose a level");
    assert_eq!(node(&out, "Reasoning").unwrap().value(), Some("Default"));
    let at = |out: &egui::FullOutput, n| step(out, "Reasoning", n, 5);
    let press = [hover(at(&out, 0)), vec![primary(at(&out, 0), true)]].concat();
    out = frame(&mut app, &ctx, SIZE, 0.3, press);
    for (time, n, name) in [(0.4, 1, "Medium"), (0.5, 3, "Extra high"), (0.6, 2, "High")] {
        let to = hover(at(&out, n));
        out = frame(&mut app, &ctx, SIZE, time, to);
        label_pos(&out, name);
        assert_eq!(node(&out, "Reasoning").unwrap().value(), Some(name));
        assert_eq!(effort(&app, 0), "", "not before the release");
        assert!(app.save_at.is_none());
    }
    let to = at(&out, 2);
    out = frame(&mut app, &ctx, SIZE, 0.7, vec![primary(to, false)]);
    assert_eq!(
        (effort(&app, 0), effort(&app, 1)),
        ("high".into(), "low".into())
    );
    assert!(app.save_at.is_some());
    label_pos(&out, "3 / 5");
    let out = click(&mut app, &ctx, SIZE, label_pos(&out, "Default"));
    assert_eq!(effort(&app, 0), "");
    // The other provider keeps its own level and its own steps.
    let out = click(&mut app, &ctx, SIZE, button_pos(&out, "Codex models"));
    label_pos(&out, "Default · Medium");
    label_pos(&out, "2 / 4");
    let codex = node(&out, "Reasoning").unwrap();
    assert_eq!(codex.value(), Some("Low"));
    assert_eq!(codex.max_numeric_value(), Some(3.));
    // The command makes the same choice.
    let models = app.setup.info[1].models.clone();
    let profile = &mut app.desk.session_mut().order.profiles[1];
    profile.set(model::Setting::Effort, "HIGH", &models)?;
    let out = settled(&mut app, &ctx, SIZE, 3.);
    assert_eq!(node(&out, "Reasoning").unwrap().value(), Some("High"));
    Ok(())
}

#[test]
fn the_keyboard_sets_the_reasoning_and_leaves_the_draft_alone() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    offer(&mut app, Provider::Claude, "Opus", &CLAUDE, None);
    app.desk.session_mut().draft.text = "Stay".into();
    chooser(&ctx);
    let out = settled(&mut app, &ctx, SIZE, 0.);
    let nodes = out.platform_output.accesskit_update.unwrap().nodes;
    let slider = nodes.iter().find(|(_, n)| n.role() == Role::Slider);
    let focus = egui::accesskit::ActionRequest {
        action: egui::accesskit::Action::Focus,
        target: slider.unwrap().0,
        data: None,
    };
    let focus = vec![egui::Event::AccessKitActionRequest(focus)];
    frame(&mut app, &ctx, SIZE, 0.2, focus);
    let mut time = 0.3;
    render(&mut app, &ctx, SIZE, time);
    for (press, level) in [
        (Key::ArrowRight, "low"),
        (Key::ArrowRight, "medium"),
        (Key::End, "max"),
        (Key::ArrowLeft, "xhigh"),
        (Key::Home, "low"),
    ] {
        for pressed in [true, false] {
            time += 0.1;
            let event = key_with(press, pressed, egui::Modifiers::NONE);
            frame(&mut app, &ctx, SIZE, time, vec![event]);
        }
        let s = app.desk.session();
        assert_eq!(s.order.profiles[0].effort, level, "{press:?}");
        assert_eq!(s.draft.text, "Stay");
    }
    Ok(())
}

#[test]
fn reasoning_with_few_steps_or_a_level_that_is_gone_can_still_be_set() -> Result<()> {
    for efforts in [&[][..], &["high"], &CLAUDE] {
        let (_dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        offer(&mut app, Provider::Claude, "Opus", efforts, None);
        app.desk.session_mut().order.profiles[0].effort = "ultra".into();
        chooser(&ctx);
        let out = settled(&mut app, &ctx, SIZE, 0.);
        let gone = "Ultra is no longer available for this model.";
        label_pos(&out, gone);
        let slider = node(&out, "Reasoning");
        assert_eq!(slider.is_some(), efforts.len() > 1);
        let (at, level) = match efforts {
            [] => (label_pos(&out, "Default"), ""),
            [_] => (label_pos(&out, "High"), "high"),
            _ => (step(&out, "Reasoning", 4, 5), "max"),
        };
        let out = click(&mut app, &ctx, SIZE, at);
        assert_eq!(app.desk.session().order.profiles[0].effort, level);
        assert!(!shows(&out, gone));
    }
    Ok(())
}

#[test]
fn a_level_that_is_gone_does_not_pass_for_the_default() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    offer(&mut app, Provider::Claude, "Opus", &CLAUDE, Some("medium"));
    app.desk.session_mut().order.profiles[0].effort = "ultra".into();
    chooser(&ctx);
    let out = settled(&mut app, &ctx, SIZE, 0.);
    label_pos(&out, "Default · Medium");
    label_pos(&out, "Ultra");
    assert!(!shows(&out, "Medium"));
    let slider = node(&out, "Reasoning").unwrap();
    assert_eq!(
        (slider.value(), slider.numeric_value()),
        (Some("Ultra"), None)
    );
    // No level is near one without a place, so it starts from the lowest.
    let nodes = out.platform_output.accesskit_update.unwrap().nodes;
    let slider = nodes.iter().find(|(_, n)| n.role() == Role::Slider);
    let next = egui::accesskit::ActionRequest {
        action: egui::accesskit::Action::Increment,
        target: slider.unwrap().0,
        data: None,
    };
    let next = vec![egui::Event::AccessKitActionRequest(next)];
    frame(&mut app, &ctx, SIZE, 0.2, next);
    assert_eq!(app.desk.session().order.profiles[0].effort, "low");
    Ok(())
}

#[test]
fn a_held_handle_does_not_go_on_with_another_provider_or_model() -> Result<()> {
    for other in ["Codex models", "Sonnet"] {
        let (_dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        offer(
            &mut app,
            Provider::Codex,
            "GPT-6.3",
            &CLAUDE,
            Some("medium"),
        );
        offer(&mut app, Provider::Claude, "Sonnet", &CLAUDE, None);
        offer(&mut app, Provider::Claude, "Opus", &CLAUDE, None);
        chooser(&ctx);
        let out = settled(&mut app, &ctx, SIZE, 0.);
        let at = |n| step(&out, "Reasoning", n, 5);
        let nodes = &out.platform_output.accesskit_update.as_ref().unwrap().nodes;
        let button = nodes.iter().find(|(_, n)| n.label() == Some(other));
        let press = egui::accesskit::ActionRequest {
            action: egui::accesskit::Action::Click,
            target: button.unwrap().0,
            data: None,
        };
        let hold = [hover(at(1)), vec![primary(at(1), true)]].concat();
        frame(&mut app, &ctx, SIZE, 0.2, hold);
        let out = frame(&mut app, &ctx, SIZE, 0.3, hover(at(2)));
        assert_eq!(node(&out, "Reasoning").unwrap().value(), Some("High"));
        let press = vec![egui::Event::AccessKitActionRequest(press)];
        frame(&mut app, &ctx, SIZE, 0.4, press);
        let out = frame(&mut app, &ctx, SIZE, 0.5, hover(at(3)));
        assert_eq!(node(&out, "Reasoning").unwrap().value(), Some("Default"));
        frame(&mut app, &ctx, SIZE, 0.6, vec![primary(at(3), false)]);
        render(&mut app, &ctx, SIZE, 0.7);
        let order = &app.desk.session().order;
        assert_ne!(
            (order.primary(), order.profiles[0].model.as_str()),
            (Provider::Claude, "opus")
        );
        assert!(
            order.profiles.iter().all(|p| p.effort.is_empty()),
            "{other}"
        );
    }
    Ok(())
}

#[test]
fn dragging_a_size_shows_it_at_once_and_saves_it_after_the_release() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [1100, 1070];
    app.dialog = Dialog::Appearance;
    let out = settled(&mut app, &ctx, size, 0.);
    assert_eq!(node(&out, "Chat text").unwrap().value(), Some("15 px"));
    // A second layout pass can collect a fast save in the very frame that
    // started it. Keep publication observable until we check the release.
    let (started, resume) = app.store.hold_publication();
    let at = |n| step(&out, "Chat text", n, 14);
    let due = |app: &mut App| app.save_at = Some(Instant::now());
    frame(
        &mut app,
        &ctx,
        size,
        0.3,
        [hover(at(4)), vec![primary(at(4), true)]].concat(),
    );
    for n in 5..9 {
        frame(&mut app, &ctx, size, 0.3 + n as f64 * 0.02, hover(at(n)));
        assert_eq!(app.desk.appearance.chat_size, 11 + n as u8);
        assert!(app.save_at.is_some(), "the edit must schedule a save");
        due(&mut app);
        app.save_due(&ctx);
        assert!(
            app.save_at.is_some() && !app.store.saving(),
            "saved while held"
        );
    }
    // The release can come with a last move. One save has both.
    let end = [hover(at(9)), vec![primary(at(9), false)]].concat();
    frame(&mut app, &ctx, size, 0.6, end);
    assert_eq!(app.desk.appearance.chat_size, 20);
    assert!(
        app.save_at.is_some() && !app.store.saving(),
        "saved too soon"
    );
    render(&mut app, &ctx, size, 0.62);
    assert!(app.save_at.is_none() && app.store.saving());
    started.recv_timeout(Duration::from_secs(10))?;
    resume.send(())?;
    app.store.finish(&mut app.desk)?;
    let index = std::fs::read(app.store.dir.join("sessions.json"))?;
    let saved: serde_json::Value = serde_json::from_slice(&index)?;
    assert_eq!(saved["appearance"]["chat_size"], 20);
    Ok(())
}

// Rendered by `previews` with INITD_SHOTS=slider-….
pub(super) fn shots(
    ctx: &Context,
    draw: &mut impl FnMut(&mut App, &str, [u32; 2]) -> Result<()>,
) -> Result<()> {
    use crate::store::Scheme::{Dark, Light};
    let (_dir, mut app, _) = app()?;
    offer(&mut app, Provider::Codex, "GPT-6.3", &CODEX, Some("medium"));
    offer(&mut app, Provider::Claude, "Haiku", &[], None);
    offer(&mut app, Provider::Claude, "Sonnet", &["high"], None);
    offer(&mut app, Provider::Claude, "Opus", &CLAUDE, Some("medium"));
    let picture = media::store(
        &app.store.media,
        image::RgbaImage::from_pixel(420, 240, image::Rgba([225, 232, 240, 255])),
    )?;
    for (theme, scheme) in [("dark", Dark), ("light", Light)] {
        app.desk.appearance.scheme = scheme;
        for (name, p, model, effort) in [
            ("claude", Provider::Claude, "opus", "xhigh"),
            ("claude-low", Provider::Claude, "opus", "low"),
            ("claude-high", Provider::Claude, "opus", "high"),
            ("claude-max", Provider::Claude, "opus", "max"),
            ("claude-default", Provider::Claude, "opus", ""),
            ("claude-gone", Provider::Claude, "opus", "ultra"),
            ("claude-one", Provider::Claude, "sonnet", "high"),
            ("claude-none", Provider::Claude, "haiku", ""),
            ("codex", Provider::Codex, "gpt-6.3", "low"),
            ("codex-default", Provider::Codex, "gpt-6.3", ""),
        ] {
            let order = &mut app.desk.session_mut().order;
            order.set_primary(p);
            order.profiles[p as usize].model = model.into();
            order.profiles[p as usize].effort = effort.into();
            chooser(ctx);
            draw(&mut app, &format!("slider-{name}-{theme}"), SIZE)?;
            if name == "claude" {
                draw(&mut app, &format!("slider-small-{theme}"), [520, 460])?;
            }
        }
        let s = app.desk.session_mut();
        s.order.set_primary(Provider::Claude);
        s.draft.text = "How do the totals add up?".into();
        for (name, used, compact) in [
            ("", Some(290_000), None),
            ("-new", None, None),
            ("-full", Some(940_000), Some(800_000)),
        ] {
            let s = app.desk.session_mut();
            let limit = used.map(|_| 1_000_000);
            s.threads[0].usage = model::Usage { used, limit };
            s.threads[0].id = used.map(|_| "one".into());
            s.order.profiles[0].compact = compact;
            egui::Popup::open_id(ctx, chat::context_id());
            draw(&mut app, &format!("slider-context{name}-{theme}"), SIZE)?;
        }
        app.desk.session_mut().draft.text.clear();
        egui::Popup::close_all(ctx);
        app.dialog = Dialog::Appearance;
        draw(&mut app, &format!("slider-sizes-{theme}"), [1100, 1070])?;
        app.dialog = Dialog::None;
        app.desk.session_mut().draft.images = vec![picture.clone()];
        app.preview(ctx, picture.clone(), Some(0));
        loaded(&mut app, ctx, &picture, true)?;
        app.paint.editor.as_mut().unwrap().editing = true;
        draw(&mut app, &format!("slider-pen-{theme}"), [790, 570])?;
        app.paint.editor = None;
        app.desk.session_mut().draft.images.clear();
    }
    Ok(())
}
