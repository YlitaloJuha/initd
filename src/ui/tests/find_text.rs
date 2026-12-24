//! Searching what was said and what the project files say.
use super::*;

const SIZE: [u32; 2] = [1130, 740];

fn send(app: &mut App, ctx: &Context, events: Vec<egui::Event>) -> egui::FullOutput {
    let t = ctx.input(|i| i.time);
    let mods = events.iter().find_map(|e| match e {
        egui::Event::Key { modifiers, .. } => Some(*modifiers),
        _ => None,
    });
    frame_at_scale(
        app,
        ctx,
        SIZE,
        t + 0.05,
        events,
        1.,
        mods.unwrap_or_default(),
    );
    render(app, ctx, SIZE, t + 0.1);
    render(app, ctx, SIZE, t + 0.15)
}

fn press(app: &mut App, ctx: &Context, k: Key, modifiers: egui::Modifiers) -> egui::FullOutput {
    send(app, ctx, vec![key_with(k, true, modifiers)])
}

/// The texts on the marked message.
fn marked(out: &egui::FullOutput) -> Vec<String> {
    let ink = mix(colors().canvas, colors().accent, 0.05);
    let mark = out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Vec(shapes) => match &shapes[..] {
            [egui::Shape::Rect(r), _] if r.fill == ink => Some(r.rect.intersect(s.clip_rect)),
            _ => None,
        },
        _ => None,
    });
    let inside = |t: &&egui::epaint::TextShape| mark.is_some_and(|r| r.contains(t.pos));
    let found = texts(out).filter(inside);
    found.map(|t| t.galley.text().to_owned()).collect()
}

// A long chat that names the islands in three messages.
fn chat() -> Result<(tempfile::TempDir, App, Context)> {
    let (dir, mut app, ctx) = app()?;
    app.sidebar = false;
    let s = app.desk.session_mut();
    for n in 0..200 {
        let question = match n {
            2 => "Do we ship to the Åland Islands?".into(),
            _ => format!("Question {n}"),
        };
        s.history.push(asked("You  ·  Claude", question));
        let mut reply = Entry::output("Claude", format!("Answer {n}"));
        if n == 150 {
            reply.body = "Only **ÅLAND ISLANDS** parcels pay duty.".into();
        }
        reply.work = Some(model::Work {
            steps: vec![(false, "Read rates.csv".into())],
            details: vec![model::StepDetail {
                input: "rates.csv".into(),
                output: "åland islands;4.90".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        s.history.push(reply);
    }
    s.history
        .push(Entry::output("Claude", "The Åland islands are done."));
    settled(&mut app, &ctx, SIZE, 0.);
    Ok((dir, app, ctx))
}

#[test]
fn find_in_chat_goes_up_from_the_newest_message_to_ones_not_loaded() -> Result<()> {
    let (_dir, mut app, ctx) = chat()?;
    app.focus_prompt = true;
    send(&mut app, &ctx, vec![]);
    send(&mut app, &ctx, typed("draft"));
    label_pos(
        &press(&mut app, &ctx, Key::F, command()),
        "Find in this chat",
    );
    let out = send(&mut app, &ctx, typed("åland isl"));
    label_pos(&out, "1 / 3");
    assert!(marked(&out).contains(&"The Åland islands are done.".into()));
    for (mods, count, text) in [
        (
            egui::Modifiers::NONE,
            "2 / 3",
            "Only ÅLAND ISLANDS parcels pay duty.",
        ),
        (
            egui::Modifiers::NONE,
            "3 / 3",
            "Do we ship to the Åland Islands?",
        ),
        (
            egui::Modifiers::NONE,
            "1 / 3",
            "The Åland islands are done.",
        ),
        (
            egui::Modifiers::SHIFT,
            "3 / 3",
            "Do we ship to the Åland Islands?",
        ),
    ] {
        let out = press(&mut app, &ctx, Key::Enter, mods);
        label_pos(&out, count);
        assert!(marked(&out).contains(&text.into()), "{:?}", marked(&out));
    }
    let out = press(&mut app, &ctx, Key::Escape, egui::Modifiers::NONE);
    assert!(!shows(&out, "3 / 3") && marked(&out).is_empty());
    // The message that was found stays where it is.
    label_pos(&out, "Do we ship to the Åland Islands?");
    send(&mut app, &ctx, typed(" kept"));
    assert_eq!(app.desk.session().draft.text, "draft kept");
    Ok(())
}

#[test]
fn the_palette_opens_find_in_chat_beside_an_open_file() -> Result<()> {
    let (dir, mut app, ctx) = chat()?;
    let root = model::normalise(dir.path())?;
    std::fs::write(root.join("a.txt"), "Åland")?;
    app.desk.session_mut().folders = vec![root.clone()];
    app.open_file(&ctx, root.join("a.txt"));
    wait_while(&mut app, &ctx, |app| app.explorer[&0].docs.is_empty());
    press(&mut app, &ctx, Key::L, command());
    label_pos(&press(&mut app, &ctx, Key::F, command()), "Find in file");
    press(&mut app, &ctx, Key::L, command());
    press(&mut app, &ctx, Key::K, command());
    send(&mut app, &ctx, typed("this chat"));
    press(&mut app, &ctx, Key::Enter, egui::Modifiers::NONE);
    let out = send(&mut app, &ctx, typed("duty"));
    label_pos(&out, "1 / 1");
    label_pos(&out, "Only ÅLAND ISLANDS parcels pay duty.");
    // A new message and another chat change what there is to find.
    let entry = Entry::output("Codex", "No duty on letters.");
    app.desk.session_mut().history.push(entry);
    label_pos(&send(&mut app, &ctx, vec![]), "2 / 2");
    app.desk.new_session(true);
    app.activate(&ctx, 1);
    let out = send(&mut app, &ctx, vec![]);
    label_pos(&out, "No results");
    assert!(marked(&out).is_empty());
    assert!(app.desk.sessions.iter().all(|s| s.draft.text.is_empty()));
    Ok(())
}

type Draw<'a> = &'a mut dyn FnMut(&mut App, &str, [u32; 2]) -> Result<()>;

// Rendered by `previews` with INITD_SHOTS=text-….
pub(super) fn shots(app: &mut App, root: &Path, draw: Draw) -> Result<()> {
    use crate::store::Scheme::{Dark, Light};
    chat_transcript::example(app, root);
    app.find_in_chat();
    for (name, scheme, size) in [
        ("text-chat-dark", Dark, [1100, 720]),
        ("text-chat-light", Light, [1100, 720]),
        ("text-chat-small", Dark, [790, 570]),
    ] {
        app.desk.appearance.scheme = scheme;
        app.chat_find = None;
        app.find_in_chat();
        draw(app, name, size)?;
    }
    Ok(())
}
