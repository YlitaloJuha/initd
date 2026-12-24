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
    ctx.enable_accesskit();
    app.focus_prompt = true;
    send(&mut app, &ctx, vec![]);
    send(&mut app, &ctx, typed("draft"));
    label_pos(
        &press(&mut app, &ctx, Key::F, command()),
        "Find in this chat",
    );
    let out = send(&mut app, &ctx, typed("åland isl"));
    label_pos(&out, "1 / 3");
    let next = button_pos(&out, "Next match · Enter");
    assert!(next.x < button_pos(&out, "Previous match · Shift+Enter").x);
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
    app.hide_chat = true;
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
    press(&mut app, &ctx, Key::Enter, egui::Modifiers::SHIFT);
    let mut other = app.desk.session().history.clone();
    other.iter_mut().for_each(|e| e.body = "Nothing".into());
    app.desk.new_session(true);
    app.desk.session_mut().history = other;
    app.activate(&ctx, 1);
    let out = send(&mut app, &ctx, vec![]);
    label_pos(&out, "No results");
    assert!(marked(&out).is_empty());
    assert!(app.desk.sessions.iter().all(|s| s.draft.text.is_empty()));
    Ok(())
}

/// Draw until the search shows what is expected, or fail with what it shows.
fn until(
    app: &mut App,
    ctx: &Context,
    done: impl Fn(&egui::FullOutput) -> bool,
) -> egui::FullOutput {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let out = send(app, ctx, vec![]);
        if done(&out) {
            return out;
        }
        let shown: Vec<_> = texts(&out).map(|t| t.galley.text()).collect();
        assert!(Instant::now() < deadline, "{shown:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The rows that were found by their text, from the top.
fn found(out: &egui::FullOutput) -> Vec<String> {
    let row = |t: &&egui::epaint::TextShape| {
        let mut parts = t.galley.job.sections.iter();
        parts.any(|s| s.format.background != Color32::TRANSPARENT && !s.byte_range.is_empty())
    };
    let mut rows: Vec<_> = texts(out).filter(row).collect();
    rows.sort_by(|a, b| a.pos.y.total_cmp(&b.pos.y));
    rows.iter().map(|t| t.galley.text().to_owned()).collect()
}

fn palette(app: &mut App, ctx: &Context, text: &str) -> egui::FullOutput {
    press(app, ctx, Key::K, command());
    send(app, ctx, typed(text));
    until(app, ctx, |out| !mentions(out, "Searching"))
}

#[test]
fn the_palette_finds_what_was_said_and_opens_an_old_message() -> Result<()> {
    let (dir, mut app, ctx) = chat()?;
    let root = model::normalise(dir.path())?.join("shop");
    std::fs::create_dir(&root)?;
    std::fs::write(root.join("Åland.csv"), "")?;
    app.desk.session_mut().title = "Island rates".into();
    for (title, sent, author, text) in [
        ("Newest", 300, "Codex", "Post to Åland\n\ntakes *two* days."),
        ("Oldest", 100, "Codex", "Åland is an archipelago."),
        (
            "Open",
            200,
            "initd",
            "Codex context cleared. The next prompt starts a new conversation.",
        ),
    ] {
        app.desk.new_session(true);
        let s = app.desk.session_mut();
        s.title = title.into();
        s.folders = vec![root.clone()];
        s.history.push(asked("You  ·  Codex", "Which islands?"));
        let mut reply = Entry::output(author, text);
        reply.exchanges.push(model::Exchange {
            from: Provider::Codex,
            to: Provider::Claude,
            request: "Look up Åland".into(),
            reply: "Åland has 16 municipalities.".into(),
        });
        s.history.push(reply);
        for entry in &mut s.history {
            entry.sent = Some(sent);
        }
    }
    for entry in &mut app.desk.sessions[0].history {
        entry.sent = Some(250);
    }
    let last = app.desk.sessions.len() - 1;
    app.activate(&ctx, last);
    app.refresh(&ctx, last);
    wait_while(&mut app, &ctx, |app| app.explorer[&last].loading);
    label_pos(&palette(&mut app, &ctx, "zz"), "No matches");
    send(&mut app, &ctx, vec![key(Key::Escape)]);
    // Two letters only look at names. Nothing was said about context by a person or an agent.
    assert!(found(&palette(&mut app, &ctx, "ål")).is_empty());
    send(&mut app, &ctx, vec![key(Key::Escape)]);
    label_pos(&palette(&mut app, &ctx, "context cl"), "No matches");
    send(&mut app, &ctx, vec![key(Key::Escape)]);

    app.desk.session_mut().draft.text.clear();
    let entry = asked("You  ·  Codex", "And ÅLAND?");
    app.desk.session_mut().history.push(entry);
    let rows = [
        "This chat · YouAnd ÅLAND?",
        "Newest · CodexPost to Åland takes *two* days.",
        "Island rates · ClaudeThe Åland islands are done.",
        "Island rates · ClaudeOnly **ÅLAND ISLANDS** parcels pay duty.",
        "Island rates · You…we ship to the Åland Islands?",
        "Oldest · CodexÅland is an archipelago.",
    ];
    let out = palette(&mut app, &ctx, "åland");
    assert_eq!(found(&out), rows);
    assert!(label_pos(&out, "shop/Åland.csv").y < label_pos(&out, rows[0]).y);
    // Files that change meanwhile neither remove nor repeat them.
    app.refresh(&ctx, last);
    wait_while(&mut app, &ctx, |app| app.explorer[&last].loading);
    assert_eq!(found(&send(&mut app, &ctx, vec![])), rows);

    for _ in 0..5 {
        press(&mut app, &ctx, Key::ArrowDown, egui::Modifiers::NONE);
    }
    let out = press(&mut app, &ctx, Key::Enter, egui::Modifiers::NONE);
    assert_eq!(app.desk.active, 0);
    let question = "Do we ship to the Åland Islands?";
    assert!(
        marked(&out).contains(&question.into()),
        "{:?}",
        marked(&out)
    );
    let later = ctx.input(|i| i.time) + 3.;
    let out = render(&mut app, &ctx, SIZE, later);
    assert!(marked(&out).is_empty());
    label_pos(&out, question);
    Ok(())
}

#[test]
fn a_word_that_is_everywhere_lists_a_few_messages_from_each_chat() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.sidebar = false;
    for n in 0..6 {
        app.desk.new_session(true);
        let s = app.desk.session_mut();
        s.title = format!("Chat {n}");
        for m in 0..40 {
            let text = format!("{}parcel {m}", "Long story. ".repeat(20));
            s.history.push(Entry::output("Claude", text));
        }
    }
    // Messages that take a while to search are spread over several frames.
    let long = Entry::output("Claude", "Pitkä tarina. ".repeat(90_000));
    app.desk.sessions[2].history = vec![long; 25];
    app.desk.sessions[2].history[0]
        .body
        .push_str("Näin loppui.");
    app.activate(&ctx, 1);
    press(&mut app, &ctx, Key::K, command());
    let now = ctx.input(|i| i.time) + 0.1;
    let out = frame(&mut app, &ctx, SIZE, now, typed("LOPPUI"));
    label_pos(&out, "Searching…");
    let out = until(&mut app, &ctx, |out| !mentions(out, "Searching"));
    assert_eq!(found(&out), ["Chat 1 · Claude…tarina. Näin loppui."]);
    send(&mut app, &ctx, vec![key(Key::Escape)]);
    palette(&mut app, &ctx, "parcel");
    // Down to the last row, then round to the first.
    let mut seen = vec![];
    for _ in 0..15 {
        let out = press(&mut app, &ctx, Key::ArrowUp, egui::Modifiers::NONE);
        seen.extend(found(&out));
    }
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 15, "{seen:?}");
    let from = |lead: &str| seen.iter().filter(|row| row.starts_with(lead)).count();
    assert_eq!(
        (from("This chat · Claude"), from("Chat 5 · Claude")),
        (5, 5)
    );
    assert!(
        seen.iter()
            .all(|row| row.contains("…") && row.contains("parcel 3"))
    );
    Ok(())
}

type Draw<'a> = &'a mut dyn FnMut(&mut App, &str, [u32; 2]) -> Result<()>;

// Rendered by `previews` with INITD_SHOTS=text-….
pub(super) fn shots(app: &mut App, root: &Path, draw: Draw) -> Result<()> {
    use crate::store::Scheme::{Dark, Light};
    chat_transcript::example(app, root);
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
    app.chat_find = None;
    for (title, author, text) in [
        (
            "Island rates",
            "Codex",
            "Parcels to the Åland Islands ship on Tuesdays and Fridays.",
        ),
        (
            "Checkout page with a rather long name",
            "Claude",
            "The total now shows below the list of items, and the note says when we ship an order that was placed after noon.",
        ),
    ] {
        app.desk.new_session(true);
        let s = app.desk.session_mut();
        s.title = title.into();
        s.history.push(asked("You  ·  Claude", "When do we ship?"));
        s.history.push(Entry::output(author, text));
    }
    app.desk.active = 0;
    for (name, scheme, size) in [
        ("text-said-dark", Dark, [1100, 720]),
        ("text-said-light", Light, [1100, 720]),
        ("text-said-small", Dark, [500, 400]),
    ] {
        app.desk.appearance.scheme = scheme;
        app.open_palette();
        draw(app, name, size)?;
    }
    Ok(())
}
