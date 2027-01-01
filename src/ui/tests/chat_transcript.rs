use super::*;

fn prompt(text: &str, provider: Provider) -> Entry {
    asked(format!("You · {}", provider.name()), text)
}

pub(super) fn example(app: &mut App, root: &Path) {
    app.sidebar = false;
    let s = app.desk.session_mut();
    s.folders = vec![root.join("shop")];
    s.title = "Shipping rules".into();
    s.history
        .push(prompt("How does shipping work today?", Provider::Codex));
    let mut first = Entry::output(
        "Codex",
        "Every order pays a flat **€4.99**. The cart stores amounts in cents.",
    );
    first.work = Some(model::Work {
        secs: 6,
        steps: vec![
            (false, "Read cart.rs".into()),
            (false, "Read shipping.rs".into()),
        ],
        ..Default::default()
    });
    s.history.push(first);
    s.history.push(prompt(
        "Make shipping free for orders of €50 or more.",
        Provider::Claude,
    ));
    let mut answer = Entry::output(
        "Claude",
        "Shipping is now free on orders of **€50 or more**. I updated `cart.rs:42`.\n\n```rust\nconst FREE_SHIPPING_FROM: u32 = 5_000;\n```\n\n### Boundary tests\n\n- €49.99 still includes a shipping charge.\n- €50.00 ships free.",
    );
    answer.work = Some(model::Work {
        secs: 18,
        steps: [
            "Read cart.rs",
            "Edited cart.rs",
            "Edited tests.rs",
            "Ran boundary tests",
        ]
        .map(|name| (false, name.into()))
        .into(),
        ..Default::default()
    });
    s.history.push(answer);
}

pub(super) fn chapter_marks(out: &egui::FullOutput) -> Vec<egui::Pos2> {
    out.shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r)
                if r.rect.height() == 2.
                    && r.rect.width() == 9.
                    && s.clip_rect.width() <= 38.
                    && s.clip_rect.contains(r.rect.center()) =>
            {
                Some(r.rect.center())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn chapter_preview_and_jump_reach_unloaded_turns() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.sidebar = false;
    let size = [1130, 890];
    let s = app.desk.session_mut();
    for i in 0..45 {
        s.history
            .push(prompt(&format!("Prompt {i}"), Provider::Codex));
        s.note("Status", false);
        s.history.push(Entry::output(
            "Codex",
            format!("Reply **{i}** with `code`."),
        ));
    }
    let out = settled(&mut app, &ctx, size, 0.);
    let marks = chapter_marks(&out);
    assert_eq!(marks.len(), 45);
    assert!(app.stacks.at_bottom && app.show_history[&0] == 60);
    let at = marks[2];
    let out = frame(&mut app, &ctx, size, 0.2, hover(at));
    label_pos(&out, "Turn 3 of 45");
    label_pos(&out, "Prompt 2");
    label_pos(&out, "Reply 2 with code.");
    assert!(app.stacks.at_bottom);
    click(&mut app, &ctx, size, at);
    let middle = app.stacks.reading.unwrap();
    assert!(middle > 6 && middle < 130, "intermediate row {middle}");
    let out = frame(&mut app, &ctx, size, 0.6, hover(egui::pos2(350., 150.)));
    label_pos(&out, "Prompt 2");
    assert!(!app.stacks.at_bottom);
    assert!(app.show_history[&0] >= 129);
    assert_eq!(chapter_marks(&out), marks);
    // At a smaller height the rail scrolls without moving the message.
    let size = [790, 570];
    let out = settled(&mut app, &ctx, size, 0.7);
    let marks = chapter_marks(&out);
    assert!(!marks.is_empty() && marks.len() < 45);
    let at = marks[3];
    let before = label_pos(&out, "Prompt 2");
    frame(&mut app, &ctx, size, 0.9, scroll(at, egui::vec2(0., -600.)));
    for i in 1..=8 {
        render(&mut app, &ctx, size, 0.9 + i as f64 * 0.05);
    }
    let out = render(&mut app, &ctx, size, 1.4);
    assert_eq!(label_pos(&out, "Prompt 2"), before);
    let last = *chapter_marks(&out).last().unwrap();
    let out = frame(&mut app, &ctx, size, 1.5, hover(last));
    label_pos(&out, "Reply 44 with code.");
    Ok(())
}

#[test]
fn jump_to_latest_glides_to_a_moving_end_and_gives_way_to_the_wheel() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.sidebar = false;
    let size = [1130, 890];
    let add = |app: &mut App, name: &str| {
        let body = format!("{name}\n\n{}", "More text.\n\n".repeat(4));
        app.desk
            .session_mut()
            .history
            .push(Entry::output("Codex", body));
    };
    for i in 0..40 {
        add(&mut app, &format!("Reply {i}."));
    }
    // Leave the end, press the button and return the time of the release.
    let leave = |app: &mut App| {
        app.stacks.jump = Some(20);
        let time = ctx.input(|i| i.time);
        render(app, &ctx, size, time + 0.1);
        let out = render(app, &ctx, size, time + 0.4);
        assert!(!app.stacks.at_bottom);
        let at = label_pos(&out, "Jump to latest");
        tap(app, &ctx, size, at, egui::PointerButton::Primary);
        ctx.input(|i| i.time)
    };
    settled(&mut app, &ctx, size, 0.);

    let time = leave(&mut app);
    let mut rows = vec![app.stacks.reading.unwrap()];
    for step in [0.05, 0.1, 0.15] {
        let out = render(&mut app, &ctx, size, time + step);
        assert!(!app.stacks.at_bottom, "still on the way at {step}");
        assert_eq!(count(&out, "Jump to latest"), 0);
        rows.push(app.stacks.reading.unwrap());
    }
    assert!(rows.is_sorted() && rows[1] < rows[3], "{rows:?}");
    // A reply that arrives on the way is part of the end.
    add(&mut app, "Late reply.");
    let out = render(&mut app, &ctx, size, time + 0.25);
    assert!(app.stacks.at_bottom);
    label_pos(&out, "Late reply.");
    add(&mut app, "Followed reply.");
    let out = render(&mut app, &ctx, size, time + 0.3);
    label_pos(&out, "Followed reply.");

    // The wheel takes over at once.
    let time = leave(&mut app);
    render(&mut app, &ctx, size, time + 0.05);
    let up = scroll(egui::pos2(500., 300.), egui::vec2(0., 40.));
    frame(&mut app, &ctx, size, time + 0.1, up);
    render(&mut app, &ctx, size, time + 0.5);
    let out = render(&mut app, &ctx, size, time + 0.8);
    assert!(!app.stacks.at_bottom);
    label_pos(&out, "Jump to latest");

    app.desk.appearance.reduce_motion = true;
    let time = leave(&mut app);
    render(&mut app, &ctx, size, time + 0.01);
    assert!(app.stacks.at_bottom);
    Ok(())
}

#[test]
fn pending_images_stay_ordered_and_never_block_a_different_composer() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [790, 570];
    app.desk.session_mut().folders = vec![dir.path().to_owned()];
    app.desk.session_mut().draft.text = "independent draft".into();
    app.desk
        .sessions
        .push(model::Session::new(vec![], Route::Single(Provider::Codex)));
    let first = app.paint.reserve(1, None);
    let duplicate = app.paint.reserve(1, None);
    let failed = app.paint.reserve(1, None);
    let last = app.paint.reserve(1, None);
    assert!(!app.ready_to_exit());
    assert!(app.paint.saving(1) && !app.paint.saving(0));
    let a = media::store(
        &app.store.media,
        image::RgbaImage::from_pixel(4, 4, image::Rgba([255; 4])),
    )?;
    let b = media::store(
        &app.store.media,
        image::RgbaImage::from_pixel(4, 4, image::Rgba([100; 4])),
    )?;
    app.tx
        .send(Message::ImageSaved(1, last, Ok(b.clone())))
        .unwrap();
    app.tx
        .send(Message::ImageSaved(1, failed, Err("Bad PNG".into())))
        .unwrap();
    app.tx
        .send(Message::ImageSaved(1, duplicate, Ok(a.clone())))
        .unwrap();
    app.focus_prompt = true;
    settled(&mut app, &ctx, size, 0.);
    assert!(app.desk.sessions[1].draft.images.is_empty());
    frame(&mut app, &ctx, size, 0.2, vec![key(Key::Enter)]);
    // The test provider is absent. Reaching validation proves Enter was handled.
    assert!(app.notice.contains("CLI unavailable"), "{}", app.notice);
    app.tx
        .send(Message::ImageSaved(1, first, Ok(a.clone())))
        .unwrap();
    app.messages(&ctx);
    assert!(app.notice.contains("Bad PNG"));
    assert_eq!(app.desk.sessions[1].draft.images, [a, b]);
    assert!(app.desk.session().draft.images.is_empty());
    assert_eq!(app.desk.session().draft.text, "independent draft");
    assert!(app.ready_to_exit());
    Ok(())
}

#[test]
fn annotation_does_not_consume_an_import_slot_or_restore_a_removed_tile() {
    let mut images = paint::Images::default();
    let mut draft = Draft::default();
    draft
        .images
        .extend((0..7).map(|i| PathBuf::from(format!("{i}.png"))));
    let ticket = images.reserve(0, Some((1, draft.images[1].clone())));
    assert!(images.can_attach(0, &draft));
    let import = images.reserve(0, None);
    assert!(!images.can_attach(0, &draft));
    assert!(images.can_attach(1, &draft));
    draft.images.remove(1);
    assert_eq!(
        images.finish_write(0, import, Ok("last.png".into()), &mut draft),
        None
    );
    assert_eq!(
        images.finish_write(0, ticket, Ok("edited.png".into()), &mut draft),
        None
    );
    assert_eq!(draft.images.len(), 7);
    assert_eq!(draft.images.last().unwrap(), Path::new("last.png"));
    assert!(!draft.images.contains(&"edited.png".into()));
}

#[test]
fn a_project_image_keeps_its_name_even_if_it_matches_an_attachment() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [1440, 900];
    let attachment = media::store(&app.store.media, image::RgbaImage::new(2, 2))?;
    let name = file_name(&attachment);
    let project = model::normalise(dir.path())?;
    let file = project.join(&name);
    std::fs::copy(&attachment, &file)?;
    let mut entry = Entry::output("Codex", "Saved both pictures.");
    entry.files = vec![attachment, file];
    let s = app.desk.session_mut();
    s.folders = vec![project];
    s.history.push(entry);
    let out = settled(&mut app, &ctx, size, 0.);
    let (area, caption) = text_rect(&out, "Files and media");
    assert!(caption.contains(&name[..8]), "{caption}");
    click(&mut app, &ctx, size, area.center());
    let out = settled(&mut app, &ctx, size, 1.);
    assert_eq!(count(&out, &name), 1);
    assert_eq!(count(&out, &format!("Image · {}", &name[..8])), 1);
    Ok(())
}

#[test]
fn hover_and_drafting_keep_positions_and_reply_preserves_the_draft() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    example(&mut app, dir.path());
    let size = [1130, 890];
    app.desk.appearance.reduce_motion = true;
    let idle = settled(&mut app, &ctx, size, 0.);
    let heading = label_pos(&idle, "Boundary tests");
    assert_eq!(count(&idle, "cart.rs:42"), 0, "already linked inline");
    assert_eq!(count(&idle, "Codex"), 1, "provider only on reply");
    assert_eq!(count(&idle, "Wrap"), 0, "short code fits on one line");
    assert_eq!(count(&idle, "Copy"), 1, "code is immediately copyable");
    let active = frame(&mut app, &ctx, size, 0.2, hover(heading));
    let reply = label_pos(&active, "Reply");
    let ask = label_pos(&active, "Ask Codex");
    app.desk.session_mut().draft.text = "My pending question".into();
    let editing = render(&mut app, &ctx, size, 0.3);
    assert_eq!(heading, label_pos(&editing, "Boundary tests"));
    assert_eq!(reply, label_pos(&editing, "Reply"));
    click(&mut app, &ctx, size, ask);
    assert_eq!(app.desk.session().draft.text, "My pending question");
    // Leave the caret inside the pending question before quoting a reply.
    set_caret(&ctx, 2);
    click(&mut app, &ctx, size, reply);
    let s = app.desk.session();
    assert!(
        s.draft
            .text
            .starts_with("My pending question\n\n> Shipping")
    );
    assert!(s.draft.text.contains("> ### Boundary tests"));
    assert!(s.queue.is_empty() && app.jobs.is_empty());
    let expected = format!("{}One more thing", s.draft.text);
    frame(&mut app, &ctx, size, 1.1, typed("One more thing"));
    assert_eq!(app.desk.session().draft.text, expected);
    // With nothing to lose, the reply becomes a draft for the other provider.
    app.desk.session_mut().draft.text.clear();
    let empty = frame(&mut app, &ctx, size, 1.4, hover(heading));
    click(&mut app, &ctx, size, label_pos(&empty, "Ask Codex"));
    let s = app.desk.session();
    assert_eq!(s.order.route, Route::Single(Provider::Codex));
    assert_eq!(s.draft.text, s.history.last().unwrap().body);
    assert!(s.queue.is_empty() && app.jobs.is_empty());
    Ok(())
}

#[test]
fn a_suggested_answer_never_replaces_a_started_draft() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let mut entry = Entry::output("Codex", "One question before I start.");
    entry.questions.push(model::FollowUp {
        title: "Which folder?".into(),
        options: vec!["Tests".into()],
    });
    let s = app.desk.session_mut();
    s.history.push(entry);
    for (draft, after) in [
        ("My own words", "My own words"),
        ("", "Which folder?\nTests"),
    ] {
        app.desk.session_mut().draft.text = draft.into();
        let time = ctx.input(|i| i.time);
        let out = settled(&mut app, &ctx, size, time + 0.1);
        click(&mut app, &ctx, size, label_pos(&out, "Tests"));
        assert_eq!(app.desk.session().draft.text, after);
    }
    Ok(())
}

pub(super) fn text_rect(out: &egui::FullOutput, part: &str) -> (egui::Rect, String) {
    let t = texts(out)
        .rfind(|t| t.galley.text().contains(part))
        .unwrap_or_else(|| panic!("Missing text {part}"));
    let rect = egui::Rect::from_min_size(t.pos, t.galley.size());
    (rect, t.galley.text().to_owned())
}

// Drag from one point to another like a mouse selecting text.
pub(super) fn select(
    app: &mut App,
    ctx: &Context,
    size: [u32; 2],
    from: egui::Pos2,
    to: egui::Pos2,
) -> egui::FullOutput {
    let t = ctx.input(|i| i.time);
    let steps = [
        hover(from),
        vec![primary(from, true)],
        hover(from.lerp(to, 0.5)),
        hover(to),
        vec![primary(to, false)],
        vec![],
    ];
    let mut last = None;
    for (n, events) in steps.into_iter().enumerate() {
        let out = frame(app, ctx, size, t + 0.05 * (n + 1) as f64, events);
        assert!(
            copied(&out).is_none(),
            "selecting never writes the clipboard"
        );
        last = Some(out);
    }
    last.unwrap()
}

pub(super) fn set_caret(ctx: &Context, at: usize) {
    let prompt = egui::Id::new(("prompt", 0usize));
    let mut state = TextEdit::load_state(ctx, prompt).unwrap();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(at),
        )));
    state.store(ctx, prompt);
}

#[test]
fn selected_text_from_replies_and_prompts_is_quoted_into_the_draft() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    example(&mut app, dir.path());
    let size = [1130, 890];
    app.desk.appearance.reduce_motion = true;
    let out = settled(&mut app, &ctx, size, 0.);
    assert!(
        !shows(&out, "Quote"),
        "no Quote control without a selection"
    );

    // A Codex reply, quoted with the Quote control by the selection.
    let (rect, codex) = text_rect(&out, "Every order pays");
    let out = select(
        &mut app,
        &ctx,
        size,
        rect.left_top() + egui::vec2(0.5, 4.),
        rect.right_bottom() - egui::vec2(0.5, 4.),
    );
    let pill = label_pos(&out, "Quote");
    assert!(
        pill.y > rect.bottom(),
        "the control sits below the selection"
    );
    let out = click(&mut app, &ctx, size, pill);
    assert!(copied(&out).is_none());
    assert!(app.desk.session().draft.text.is_empty(), "asks first");
    let t = ctx.input(|i| i.time);
    let out = settled(&mut app, &ctx, size, t + 0.1);
    assert!(shows(&out, "Add an optional comment…") && !shows(&out, "Quote"));
    let out = click(&mut app, &ctx, size, label_pos(&out, "Add"));
    assert!(copied(&out).is_none());
    assert_eq!(app.desk.session().draft.text, format!("> {codex}\n\n"));
    let t = ctx.input(|i| i.time);
    let out = frame(&mut app, &ctx, size, t + 0.1, typed("Agreed"));
    let codex_quote = format!("> {codex}\n\n");
    assert_eq!(
        app.desk.session().draft.text,
        format!("{codex_quote}Agreed"),
        "the caret waits after the quote"
    );

    // A Claude reply across several blocks, quoted with the shortcut at
    // the caret in the existing draft.
    set_caret(&ctx, codex_quote.chars().count());
    let (first, _) = text_rect(&out, "Shipping is now free");
    let (last, _) = text_rect(&out, "€50.00 ships free.");
    select(
        &mut app,
        &ctx,
        size,
        first.left_top() + egui::vec2(0.5, 4.),
        last.right_bottom() - egui::vec2(0.5, 4.),
    );
    let t = ctx.input(|i| i.time);
    let shortcut = key_with(Key::R, true, command() | egui::Modifiers::SHIFT);
    let out = frame(&mut app, &ctx, size, t + 0.1, vec![shortcut]);
    assert!(copied(&out).is_none());
    render(&mut app, &ctx, size, t + 0.15);
    frame(&mut app, &ctx, size, t + 0.2, vec![key(Key::Enter)]);
    render(&mut app, &ctx, size, t + 0.25);
    let draft = app.desk.session().draft.text.clone();
    let claude = draft
        .strip_prefix(&codex_quote)
        .and_then(|rest| rest.strip_suffix("\n\nAgreed"))
        .unwrap_or_else(|| panic!("draft kept around the quote: {draft:?}"));
    assert!(claude.starts_with("> Shipping is now free"), "{claude:?}");
    assert!(claude.contains("FREE_SHIPPING_FROM") && claude.ends_with("€50.00 ships free."));
    assert!(
        claude.lines().all(|line| line.starts_with('>')),
        "{claude:?}"
    );

    // The user's own prompt, quoted into an empty draft.
    app.desk.session_mut().draft.text.clear();
    let out = render(&mut app, &ctx, size, t + 0.3);
    let (rect, prompt) = text_rect(&out, "Make shipping free");
    let out = select(
        &mut app,
        &ctx,
        size,
        rect.left_top() + egui::vec2(0.5, 4.),
        rect.right_bottom() - egui::vec2(0.5, 4.),
    );
    click(&mut app, &ctx, size, label_pos(&out, "Quote"));
    let t = ctx.input(|i| i.time);
    render(&mut app, &ctx, size, t + 0.1);
    frame(&mut app, &ctx, size, t + 0.2, typed("Only in Europe?"));
    assert!(app.desk.session().draft.text.is_empty());
    frame(&mut app, &ctx, size, t + 0.3, vec![key(Key::Enter)]);
    let out = render(&mut app, &ctx, size, t + 0.4);
    assert_eq!(
        app.desk.session().draft.text,
        format!("> {prompt}\n\nOnly in Europe?\n\n")
    );
    assert!(!shows(&out, "Add an optional comment…"));
    assert!(app.desk.session().queue.is_empty() && app.jobs.is_empty());
    Ok(())
}

#[test]
fn a_comment_on_a_quote_is_kept_until_it_is_added_or_cancelled() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    example(&mut app, dir.path());
    let size = [1130, 890];
    app.desk.appearance.reduce_motion = true;
    let hint = "Add an optional comment…";
    let quote = |app: &mut App| {
        let t = ctx.input(|i| i.time);
        let out = settled(app, &ctx, size, t + 0.1);
        let (rect, _) = text_rect(&out, "Every order pays");
        let from = rect.left_top() + egui::vec2(0.5, 4.);
        let to = rect.right_bottom() - egui::vec2(0.5, 4.);
        let out = select(app, &ctx, size, from, to);
        click(app, &ctx, size, label_pos(&out, "Quote"));
        let t = ctx.input(|i| i.time);
        (settled(app, &ctx, size, t + 0.1), rect)
    };
    // The quoted text stays marked, and the box leaves it readable.
    let (out, rect) = quote(&mut app);
    let marked = |out: &egui::FullOutput| {
        let fill = ctx.style().visuals.selection.bg_fill;
        out.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Vec(v) if matches!(&v[..],
                [egui::Shape::Rect(r), egui::Shape::Text(_)]
                    if r.fill == fill && rect.expand(1.).contains_rect(r.rect)))
        })
    };
    assert!(marked(&out));
    assert!(label_pos(&out, hint).y > rect.bottom());

    // Escape and a click elsewhere close an empty box.
    let t = ctx.input(|i| i.time);
    frame(&mut app, &ctx, size, t + 0.1, vec![key(Key::Escape)]);
    let out = render(&mut app, &ctx, size, t + 0.2);
    assert!(!shows(&out, hint) && !marked(&out));
    quote(&mut app);
    let away = rect.left_top() - egui::vec2(12., 30.);
    click(&mut app, &ctx, size, away);
    let t = ctx.input(|i| i.time);
    assert!(!shows(&render(&mut app, &ctx, size, t + 0.1), hint));

    // A written comment stays through a click elsewhere, until Cancel.
    quote(&mut app);
    let t = ctx.input(|i| i.time);
    frame(&mut app, &ctx, size, t + 0.1, typed("Why flat?"));
    click(&mut app, &ctx, size, away);
    let t = ctx.input(|i| i.time);
    let out = render(&mut app, &ctx, size, t + 0.1);
    assert!(shows(&out, "Why flat?") && marked(&out));
    click(&mut app, &ctx, size, label_pos(&out, "Cancel"));
    let t = ctx.input(|i| i.time);
    let out = render(&mut app, &ctx, size, t + 0.1);
    assert!(!shows(&out, "Why flat?") && !marked(&out));
    assert!(app.desk.session().draft.text.is_empty());
    Ok(())
}

#[test]
fn a_written_comment_on_a_quote_outlives_another_selection_and_scrolls_with_its_text() -> Result<()>
{
    let (dir, mut app, ctx) = app()?;
    let size = [1130, 890];
    app.desk.appearance.reduce_motion = true;
    let p = Provider::Claude;
    let s = app.desk.session_mut();
    s.folders = vec![dir.path().to_owned()];
    s.history.push(prompt("Check the cart", p));
    let lines = (1..=60).map(|n| format!("Line {n} of the answer.\n\n"));
    let text = lines.collect::<String>();
    s.history.push(Entry::output(p.name(), text));
    let rest = |app: &mut App| {
        let t = ctx.input(|i| i.time);
        settled(app, &ctx, size, t + 0.1)
    };
    let mark = |app: &mut App, line: egui::Rect| {
        let inside = egui::vec2(0.5, 4.);
        let ends = (line.left_top() + inside, line.right_bottom() - inside);
        select(app, &ctx, size, ends.0, ends.1)
    };
    // Next to the message box there is only room above the text.
    let out = rest(&mut app);
    let (low, _) = text_rect(&out, "Line 59 ");
    let out = mark(&mut app, low);
    click(&mut app, &ctx, size, label_pos(&out, "Quote"));
    let out = rest(&mut app);
    let marked = out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Vec(v) if matches!(v.last(), Some(egui::Shape::Text(_))) => {
            Some(v[0].visual_bounding_rect())
        }
        _ => None,
    });
    let bottom = label_pos(&out, "Cancel").y + 24.;
    assert!(bottom < marked.unwrap().top(), "{bottom} {marked:?}");
    let t = ctx.input(|i| i.time);
    frame(&mut app, &ctx, size, t + 0.1, vec![key(Key::Escape)]);

    let wheel = |app: &mut App, by: f32| {
        let t = ctx.input(|i| i.time);
        let events = scroll(low.center() - egui::vec2(0., 300.), egui::vec2(0., by));
        frame(app, &ctx, size, t + 0.1, events);
        let t = ctx.input(|i| i.time);
        settled(app, &ctx, size, t + 0.1);
        settled(app, &ctx, size, t + 2.)
    };
    // Shift+Enter starts another line, also if Shift is up again when the frame begins.
    let (line, name) = text_rect(&wheel(&mut app, 700.), "Line 30 ");
    let out = mark(&mut app, line);
    click(&mut app, &ctx, size, label_pos(&out, "Quote"));
    rest(&mut app);
    let t = ctx.input(|i| i.time);
    frame(&mut app, &ctx, size, t + 0.1, typed("Why?"));
    let enter = vec![key_with(Key::Enter, true, egui::Modifiers::SHIFT)];
    frame(&mut app, &ctx, size, t + 0.2, enter);
    frame(&mut app, &ctx, size, t + 0.3, typed("Really?"));
    let note = "Why?\nReally?";
    let out = rest(&mut app);
    let before = label_pos(&out, note).y;
    assert!(before > line.bottom() && app.desk.session().draft.text.is_empty());

    // Another selection does not throw it away.
    let (other, _) = text_rect(&out, "Line 26 ");
    mark(&mut app, other);
    let out = rest(&mut app);
    assert!(shows(&out, note) && !shows(&out, "Quote"));

    // Out of view, its text leaves the box at that edge.
    let hint = "Ask anything. @ files, / skills and commands";
    let edge = label_pos(&out, hint).y;
    for (by, from, to) in [(-900., 0., 200.), (1400., edge - 200., edge)] {
        let out = wheel(&mut app, by);
        let at = label_pos(&out, note).y;
        assert!(!shows(&out, &name) && at > from && at < to, "{at}");
    }
    let out = rest(&mut app);
    click(&mut app, &ctx, size, label_pos(&out, "Add"));
    let draft = &app.desk.session().draft.text;
    assert_eq!(*draft, format!("> {name}\n\n{note}\n\n"));
    assert!(!shows(&rest(&mut app), "Cancel"));
    Ok(())
}

#[test]
fn every_stop_of_the_keyboard_in_the_box_for_a_quote_has_a_name() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    example(&mut app, dir.path());
    let size = [1130, 890];
    let out = settled(&mut app, &ctx, size, 0.);
    let (rect, _) = text_rect(&out, "Every order pays");
    let ends = (rect.left_top(), rect.right_bottom());
    let inside = egui::vec2(0.5, 4.);
    let out = select(&mut app, &ctx, size, ends.0 + inside, ends.1 - inside);
    click(&mut app, &ctx, size, label_pos(&out, "Quote"));
    // From the field forward to Cancel and Add, and back to what is before it.
    let mut names = vec![];
    for back in [false, false, true, true, true] {
        let shift = egui::Modifiers {
            shift: back,
            ..Default::default()
        };
        let t = ctx.input(|i| i.time);
        let tab = vec![key_with(Key::Tab, true, shift)];
        frame_at_scale(&mut app, &ctx, size, t + 0.1, tab, 1., shift);
        let out = render(&mut app, &ctx, size, t + 0.2);
        let tree = out.platform_output.accesskit_update.unwrap();
        let focus = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
        names.push(focus.unwrap().1.label().unwrap_or_default().to_owned());
    }
    assert!(names.iter().all(|name| !name.is_empty()), "{names:?}");
    Ok(())
}

#[test]
fn expanded_activity_stays_in_view_below_a_long_streaming_reply() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let s = app.desk.session_mut();
    s.folders = vec![dir.path().to_owned()];
    let p = Provider::Claude;
    s.order.route = Route::Single(p);
    s.history.push(prompt("Check the cart", p));
    let mut signals = working();
    signals.push(Signal::Delta("More details.\n\n".repeat(45)));
    running(&mut app, &ctx, p, signals, 8);
    let out = settled(&mut app, &ctx, size, 0.);
    let step = label_pos(&out, "Ran the cart tests");
    let status = label_pos(&out, "1 failed");
    assert!(step.y > 0. && (0.0..140.).contains(&(status.y - step.y)));
    assert!(app.stacks.at_bottom);
    Ok(())
}

#[test]
fn folded_prompts_expand_without_changing_the_original() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let text = "Keep **literal** `source` and € amounts.\n".repeat(12);
    app.desk
        .session_mut()
        .history
        .push(prompt(&text, Provider::Claude));
    let out = settled(&mut app, &ctx, size, 0.);
    click(&mut app, &ctx, size, label_pos(&out, "Show full message"));
    // Keep the text being read in view, even when the expanded footer
    // no longer fits. Jumping down makes the collapse control reachable.
    let out = render(&mut app, &ctx, size, 0.7);
    assert!(!app.stacks.at_bottom);
    click(&mut app, &ctx, size, label_pos(&out, "Jump to latest"));
    let time = ctx.input(|i| i.time);
    let out = render(&mut app, &ctx, size, time + 0.2);
    assert!(app.stacks.at_bottom);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Show less"));
    label_pos(&out, "Show full message");
    assert_eq!(app.desk.session().history[0].body, text);
    Ok(())
}

#[test]
fn saved_chat_details_expand_page_and_copy_without_changing_the_answer() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [1130, 890];
    let p = Provider::Codex;
    let s = app.desk.session_mut();
    s.folders = vec![dir.path().to_owned()];
    s.order.route = Route::Single(p);
    s.history.push(prompt("Run the tests", p));
    let full = format!("{}last page", "a".repeat(8192));
    let signals = vec![
        Signal::SummaryDelta("Checked the failing case.".into()),
        Signal::Step(StepUpdate {
            id: "1".into(),
            doing: "Testing".into(),
            done: "Ran tests".into(),
            detail: "cargo test".into(),
            result: Some((true, full.clone())),
            ..Default::default()
        }),
        Signal::Delta("One test failed.".into()),
    ];
    running(&mut app, &ctx, p, signals, 8);
    let out = settled(&mut app, &ctx, size, 0.);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Reasoning summary"));
    label_pos(&out, "Checked the failing case.");
    let mut job = app.jobs.remove(&0).unwrap();
    assert!(job.end(p, app.desk.session_mut(), &ctx));
    assert!(app.save_now());
    let mut app = restart(app)?;
    let entry = app.desk.session().history.last().unwrap();
    assert_eq!(entry.body, "One test failed.");
    let steps = format!(
        "1 step · {}",
        model::span(entry.work.as_ref().unwrap().secs)
    );
    app.explorer.entry(0).or_default();
    let out = settled(&mut app, &ctx, size, 1.);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Reasoning summary"));
    label_pos(&out, "Checked the failing case.");
    let out = click(&mut app, &ctx, size, label_pos(&out, &steps));
    let out = click(&mut app, &ctx, size, label_pos(&out, "Ran tests"));
    let out = click(&mut app, &ctx, size, label_pos(&out, "Next"));
    label_pos(&out, "last page");
    let pos = label_pos(&out, "Copy output");
    let out = tap(&mut app, &ctx, size, pos, egui::PointerButton::Primary);
    assert_eq!(copied(&out), Some(full.as_str()));
    Ok(())
}

#[test]
fn messages_show_when_they_were_sent_and_older_ones_show_nothing() -> Result<()> {
    use jiff::civil::Date as NaiveDate;
    let (_dir, mut app, ctx) = app()?;
    let size = [1130, 890];
    let today = Local::now().date();
    let at = |day: NaiveDate, h, m| {
        let time = jiff::tz::TimeZone::system().to_timestamp(day.at(h, m, 0, 0));
        Some(time.unwrap().as_second())
    };
    let last_year = NaiveDate::new(today.year() - 1, 3, 2).unwrap();
    let mut old_prompt = prompt("Saved before times", Provider::Claude);
    let mut old_reply = Entry::output("Claude", "Old answer");
    let mut earlier = Entry::output("Claude", "Last year's answer");
    let mut ask = prompt("Check the totals", Provider::Codex);
    let mut answer = Entry::output("Codex", "Totals match.");
    (old_prompt.sent, old_reply.sent) = (None, None);
    earlier.sent = at(last_year, 14, 30);
    ask.sent = at(today, 9, 5);
    answer.sent = at(today, 9, 6);
    answer.work = Some(model::Work {
        secs: 12,
        steps: vec![(false, "Ran the cart tests".into())],
        ..Default::default()
    });
    app.desk
        .session_mut()
        .history
        .extend([old_prompt, old_reply, earlier, ask, answer]);
    let out = settled(&mut app, &ctx, size, 0.);
    let times: Vec<_> = texts(&out)
        .map(|t| t.galley.text())
        .filter(|t| {
            let digits = t.chars().filter(char::is_ascii_digit).count();
            t.contains(':') && digits + 1 == t.len()
        })
        .collect();
    assert_eq!(times, ["09:05", "09:06"], "only today's messages, no date");
    let year = format!("2 Mar {} 14:30", today.year() - 1);
    let dated = label_pos(&out, &year);
    assert!(dated.y > label_pos(&out, "Old answer").y);
    assert!(dated.y < label_pos(&out, "Last year's answer").y);
    let header = label_pos(&out, "1 step · 12s");
    let reply_time = label_pos(&out, "09:06");
    assert!(
        (reply_time.y - header.y).abs() < 4. && reply_time.x > header.x,
        "{reply_time:?} {header:?}"
    );
    let bubble = label_pos(&out, "Check the totals");
    let prompt_time = label_pos(&out, "09:05");
    assert!(
        (prompt_time.y - bubble.y).abs() < 4. && prompt_time.x < bubble.x,
        "{prompt_time:?} {bubble:?}"
    );
    let muted = texts(&out)
        .filter(|t| t.galley.text() == "09:05" || t.galley.text() == year)
        .all(|t| t.galley.rows[0].visuals.mesh.vertices[0].color == colors().muted);
    assert!(muted, "times use the muted theme colour");
    Ok(())
}

#[test]
fn flick_greets_once_then_idles_and_respects_reduce_motion() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [1100, 720];
    let sheet = |out: &egui::FullOutput| {
        out.textures_delta.set.iter().find_map(|(id, delta)| {
            (delta.image.size() == [480, 240]).then(|| {
                assert_eq!(delta.options, egui::TextureOptions::NEAREST);
                *id
            })
        })
    };
    let origin = |out: &egui::FullOutput, id| {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id == id => Some(mesh.vertices[0].uv),
                _ => None,
            })
            .expect("visible Flick frame")
    };
    let first = render(&mut app, &ctx, size, 0.);
    let wave = sheet(&first).expect("wave sheet");
    assert_eq!(origin(&first, wave), egui::Pos2::ZERO);
    let next = render(&mut app, &ctx, size, 0.41);
    assert_eq!(sheet(&next), None, "reuse the uploaded sheet");
    assert_eq!(origin(&next, wave), egui::pos2(0.5, 0.));
    // The window sleeps until the next pose is due.
    render(&mut app, &ctx, size, 0.42);
    let still = render(&mut app, &ctx, size, 0.43);
    let wait = still.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    let woken = render(&mut app, &ctx, size, 0.431 + wait.as_secs_f64());
    assert_eq!(origin(&woken, wave), egui::pos2(0.6, 0.));
    let idle = render(&mut app, &ctx, size, 4.1);
    let resting = sheet(&idle).expect("idle sheet");
    assert_ne!(wave, resting);
    assert_eq!(
        origin(&render(&mut app, &ctx, size, 8.1), resting),
        egui::pos2(0.1, 0.)
    );
    app.desk.appearance.reduce_motion = true;
    for t in [8.2, 9.5] {
        assert_eq!(
            origin(&render(&mut app, &ctx, size, t), resting),
            egui::Pos2::ZERO
        );
    }
    Ok(())
}

#[test]
fn flick_uses_spare_space_after_a_reply_and_yields_to_work() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [1100, 720];
    let p = Provider::Codex;
    let s = app.desk.session_mut();
    s.history.push(prompt("Test shipping", p));
    s.history.push(Entry::output("Codex", "Tests passed."));
    let asleep = settled(&mut app, &ctx, size, 0.);
    let reply = label_pos(&asleep, "Tests passed.");
    let caption = "No agents running";
    assert!(label_pos(&asleep, caption).y > reply.y + 72.);
    let awake = |out: &egui::FullOutput| assert!(!shows(out, caption));
    app.desk.session_mut().draft.text = "Follow up".into();
    let draft = render(&mut app, &ctx, size, 0.2);
    awake(&draft);
    assert_eq!(label_pos(&draft, "Tests passed."), reply);
    app.desk.session_mut().draft.text.clear();
    running(&mut app, &ctx, p, working(), 2);
    let working = render(&mut app, &ctx, size, 0.3);
    awake(&working);
    assert!(
        working
            .textures_delta
            .set
            .iter()
            .any(|(_, d)| d.image.size() == [480, 240])
    );
    app.jobs.clear();
    app.desk
        .session_mut()
        .history
        .push(Entry::output("Codex", "Long answer\n".repeat(90)));
    awake(&render(&mut app, &ctx, size, 0.4));
    Ok(())
}

pub(super) fn collaboration(app: &mut App, root: &Path) {
    app.sidebar = false;
    for setup in &mut app.setup.info {
        setup.exe = root.join("preview-cli");
        setup.signed_in = true;
    }
    let s = app.desk.session_mut();
    s.title = "Shipping".into();
    s.folders = vec![root.join("web"), root.join("api")];
    s.order.route = Route::Single(Provider::Claude);
    for (provider, question, answer) in [
        (
            Provider::Claude,
            "Can we offer free shipping from €50 in both the cart and checkout?",
            "Yes. I’d calculate shipping once in the **API** and have both screens show the fee it returns.",
        ),
        (
            Provider::Codex,
            "Claude suggests one API rule for free shipping from €50. What could go wrong?",
            "A €55 cart with a €10 coupon drops to **€45**. Should we check the threshold before or after discounts?",
        ),
        (
            Provider::Claude,
            "After discounts. Update both screens and test the coupon case Codex flagged.",
            "Both screens now use the discounted subtotal. **€49.99** still incurs shipping, **€50.00** ships free, and the €45 cart pays shipping. All three tests pass.",
        ),
    ] {
        let mut ask = prompt(question, provider);
        let mut reply = Entry::output(provider.name(), answer);
        ask.freehand = provider == Provider::Codex;
        reply.freehand = ask.freehand;
        s.history.extend([ask, reply]);
    }
}

#[test]
fn saved_replies_show_their_provider_and_original_freehand_mode() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    collaboration(&mut app, dir.path());
    render(&mut app, &ctx, [820, 900], 0.);
    let out = render(&mut app, &ctx, [820, 900], 0.3);
    let tag = label_pos(&out, "FreeHand mode");
    // The composer now begins with the same provider marks as the feed.
    let composer = label_pos(&out, "@Claude").y;
    assert!(!shows(&out, "Group chat"));
    assert_eq!(count(&out, "FreeHand mode"), 1);
    for (mark, expected) in [("Claude mark", 2), ("OpenAI mark", 1)] {
        let texture = ctx
            .data(|d| d.get_temp::<egui::TextureHandle>(egui::Id::new(mark)))
            .unwrap();
        let marks: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Mesh(m)
                    if m.texture_id == texture.id()
                        && m.calc_bounds().left() < 120.
                        && m.calc_bounds().bottom() < composer =>
                {
                    Some(m.calc_bounds().center())
                }
                _ => None,
            })
            .collect();
        assert_eq!(marks.len(), expected, "{mark}");
        if expected == 1 {
            assert!((marks[0].y - tag.y).abs() < 3.);
        }
    }
    Ok(())
}

#[test]
fn command_categories_keep_the_tabs_in_place() -> Result<()> {
    for size in [[790, 570], [1360, 900]] {
        let (_dir, mut app, ctx) = app()?;
        app.dialog = Dialog::Help;
        let mut out = settled(&mut app, &ctx, size, 0.);
        label_pos(&out, "/permissions");
        let anchor = label_pos(&out, "Tools");
        for (tab, cmd) in [("Sessions", "/same"), ("Tools", "/usage-limits")] {
            out = click(&mut app, &ctx, size, label_pos(&out, tab));
            label_pos(&out, cmd);
            let after = label_pos(&out, "Tools");
            assert!(
                anchor.distance(after) < 1.,
                "{size:?} {tab} moved Tools from {anchor:?} to {after:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn viewer_annotates_a_new_copy_and_keeps_tools_in_place() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let original = image::RgbaImage::from_pixel(240, 140, image::Rgba([255; 4]));
    let path = media::store(&app.store.media, original.clone())?;
    app.preview(&ctx, path.clone(), None);
    loaded(&mut app, &ctx, &path, true)?;
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.2);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Annotate"));
    let undo = label_pos(&out, "Undo");
    let out = click(&mut app, &ctx, size, label_pos(&out, "Erase"));
    let after = label_pos(&out, "Undo");
    assert!(
        undo.distance(after) < 1.,
        "Undo moved from {undo:?} to {after:?}"
    );
    click(&mut app, &ctx, size, label_pos(&out, "Marker"));
    let mark = egui::pos2(395., 300.);
    let out = click(&mut app, &ctx, size, mark);
    click(&mut app, &ctx, size, label_pos(&out, "Apply"));
    wait_while(&mut app, &ctx, |app| app.paint.busy());
    assert_eq!(media::load(&path)?, original);
    assert_eq!(app.desk.session().draft.images.len(), 1);
    assert_ne!(app.desk.session().draft.images[0], path);
    Ok(())
}

#[test]
fn eraser_removes_a_quick_stroke_between_its_samples() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [790, 570];
    let original = image::RgbaImage::from_pixel(240, 140, image::Rgba([255; 4]));
    let path = media::store(&app.store.media, original)?;
    app.preview(&ctx, path.clone(), Some(0));
    loaded(&mut app, &ctx, &path, true)?;
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.2);
    click(&mut app, &ctx, size, label_pos(&out, "Marker"));
    // A flick across the picture covers about 60 points between two frames.
    for (i, x) in [270., 330., 390., 450., 450.].into_iter().enumerate() {
        let pos = egui::pos2(x, 300.);
        let mut events = hover(pos);
        if i == 0 || i == 4 {
            events.push(primary(pos, i == 0));
        }
        frame(&mut app, &ctx, size, 1. + i as f64 / 60., events);
    }
    let out = render(&mut app, &ctx, size, 1.5);
    assert_eq!(app.paint.editor.as_ref().unwrap().lines.len(), 1);
    click(&mut app, &ctx, size, label_pos(&out, "Erase"));
    click(&mut app, &ctx, size, egui::pos2(360., 330.));
    assert_eq!(app.paint.editor.as_ref().unwrap().lines.len(), 1);
    click(&mut app, &ctx, size, egui::pos2(360., 300.));
    assert!(app.paint.editor.as_ref().unwrap().lines.is_empty());
    Ok(())
}

#[test]
fn a_caret_in_chat_does_not_offer_or_insert_a_quote() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    example(&mut app, dir.path());
    let size = [1130, 890];
    let out = settled(&mut app, &ctx, size, 0.);
    for line in ["Every order pays", "Shipping is now free"] {
        let pos = text_rect(&out, line).0.center();
        let pressed = click(&mut app, &ctx, size, pos);
        let t = ctx.input(|i| i.time);
        let settled = render(&mut app, &ctx, size, t + 0.12);
        let shortcut = key_with(Key::R, true, command() | egui::Modifiers::SHIFT);
        let keyed = frame(&mut app, &ctx, size, t + 0.2, vec![shortcut]);
        for frame in [pressed, settled, keyed] {
            assert!(copied(&frame).is_none());
            assert!(!shows(&frame, "Quote"));
        }
        assert!(app.desk.session().draft.text.is_empty());
    }
    Ok(())
}

#[test]
fn live_steps_hold_the_reply_in_place_and_animate_unless_disabled() -> Result<()> {
    for reduce in [true, false] {
        let (dir, mut app, ctx) = app()?;
        app.desk.appearance.reduce_motion = reduce;
        let size = [1130, 890];
        let p = Provider::Claude;
        let s = app.desk.session_mut();
        s.folders = vec![dir.path().to_owned()];
        s.order.route = Route::Single(p);
        s.history.push(prompt("Test", p));
        let mut baseline = None;
        for count in [0, 1, 6, 9, 80] {
            let mut steps = vec![Signal::Delta("Progress here".into())];
            for i in 1..=count {
                steps.push(Signal::Step(StepUpdate {
                    id: i.to_string(),
                    doing: format!("Working on {i}"),
                    done: format!("Finished {i}"),
                    detail: format!("Details for {i}"),
                    ..Default::default()
                }));
            }
            running(&mut app, &ctx, p, steps, 8);
            let t = ctx.input(|i| i.time);
            render(&mut app, &ctx, size, t + 0.1);
            let early = render(&mut app, &ctx, size, t + 0.14);
            let out = render(&mut app, &ctx, size, t + 0.4);
            let pos = label_pos(&out, "Progress here");
            assert!(pos.distance(*baseline.get_or_insert(pos)) < 1.);
            if count > 0 {
                let title = format!("Working on {count}");
                let after = label_pos(&out, &title);
                let before = label_pos(&early, &title);
                if reduce {
                    assert!(before.distance(after) < 0.5);
                } else {
                    assert!(before.y > after.y + 1., "{before:?} {after:?}");
                }
                if count == 80 {
                    let open = click(&mut app, &ctx, size, after);
                    label_pos(&open, &title);
                    label_pos(&open, "Details for 80");
                }
            }
        }
    }
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn html_messages_offer_both_preview_targets() -> Result<()> {
    for body in [
        "```html\n<h1>Test</h1>\n```",
        "[Page](page.html) and `page.html`",
    ] {
        let (dir, mut app, ctx) = app()?;
        let root = model::normalise(dir.path())?;
        std::fs::write(root.join("page.html"), "<h1>Test</h1>")?;
        let s = app.desk.session_mut();
        s.folders = vec![root];
        s.history.push(Entry::output("Claude", body));
        let size = [1130, 890];
        let out = settled(&mut app, &ctx, size, 0.);
        assert!(app.html.is_none() && !app.dock.open);
        let out = click(&mut app, &ctx, size, label_pos(&out, "Preview here"));
        assert!(app.html.is_some() && !app.dock.open);
        assert!(!shows(&out, "Preview here"));
        // The page gets the keyboard from the user only.
        assert!(!app.html.as_ref().unwrap().away);
        let prompt = egui::Id::new(("prompt", app.desk.active));
        ctx.memory_mut(|m| m.request_focus(prompt));
        assert!(shows(&settled(&mut app, &ctx, size, 1.), "Close preview"));
        assert!(app.html.as_ref().unwrap().away);
        let out = click(&mut app, &ctx, size, label_pos(&out, "Close preview"));
        assert!(app.html.is_none());
        click(&mut app, &ctx, size, label_pos(&out, "Show as web page"));
        assert!(app.dock.browser_selected(), "{}", app.notice);
    }
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn html_file_urls_are_limited_to_session_files() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let root = model::normalise(dir.path())?;
    let project = root.join("project");
    std::fs::create_dir(&project)?;
    app.desk.session_mut().folders = vec![project.clone()];
    let size = [1130, 890];
    for folder in [&root, &project] {
        let path = folder.join("A page.html");
        std::fs::write(&path, "<p>Example</p>")?;
        let url = url::Url::from_file_path(path).unwrap();
        let body = format!(
            "Paste this address in your browser.

`{url}`"
        );
        app.desk.session_mut().history = vec![Entry::output("Claude", &body)];
        let time = ctx.input(|i| i.time);
        let out = settled(&mut app, &ctx, size, time + 0.1);
        click(&mut app, &ctx, size, label_pos(&out, "Preview here"));
        assert_eq!(app.html.is_some(), folder == &project, "{}", app.notice);
        assert!(!app.dock.open);
        app.notice.clear();
    }
    app.new_chat(&ctx, false);
    assert!(app.html.is_none());
    Ok(())
}

#[test]
fn only_actual_index_calls_earn_the_database_summary() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [1130, 890];
    let mut entry = Entry::output("Claude", "Check cart.rs");
    entry.locations.push(crate::locations::Location {
        path: "cart.rs".into(),
        line: 2,
        column: 1,
    });
    entry.work = Some(model::Work {
        steps: vec![(false, "Read cart.rs".into())],
        ..Default::default()
    });
    app.desk.session_mut().history.push(entry);
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.2);
    label_pos(&out, "File links   ·   1 location in 1 file");
    assert!(!mentions(&out, "1 lookup"));
    app.desk.session_mut().history[0]
        .work
        .as_mut()
        .unwrap()
        .steps
        .push((false, "Used initd_code · explore_code".into()));
    let out = render(&mut app, &ctx, size, 0.4);
    label_pos(&out, "Code index   ·   1 lookup");
    Ok(())
}

#[test]
fn flick_recolors_the_cached_tail_when_the_theme_changes() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    for scheme in [crate::store::Scheme::Dark, crate::store::Scheme::Light] {
        app.desk.appearance.scheme = scheme;
        for theme in [0, 1, 3] {
            app.desk.appearance.theme = theme;
            let out = render(&mut app, &ctx, [1100, 720], 0.1);
            let (_, delta) = out
                .textures_delta
                .set
                .iter()
                .find(|(_, d)| d.image.size() == [480, 240])
                .expect("recolored wave sheet");
            let ImageData::Color(sheet) = &delta.image;
            assert!(sheet.pixels.contains(&colors().detail));
        }
    }
    Ok(())
}

#[test]
fn consultation_disclosures_are_local_to_each_reply_in_both_schemes() -> Result<()> {
    for (scheme, from) in [
        (crate::store::Scheme::Dark, Provider::Codex),
        (crate::store::Scheme::Light, Provider::Claude),
    ] {
        let (_dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        app.sidebar = false;
        app.desk.appearance.scheme = scheme;
        let to = crate::model::other(from);
        let size = [910, 720];
        let body = format!("I asked {} to check the threshold.", to.name());
        app.desk
            .session_mut()
            .history
            .push(Entry::output(from.name(), &body));
        let out = render(&mut app, &ctx, size, 0.);
        assert!(!mentions(&out, "View transcript"));
        let entry = &mut app.desk.session_mut().history[0];
        entry.exchanges.push(model::Exchange {
            from,
            to,
            request: "Check discounted totals".into(),
            reply: "Only the subtotal counts.".into(),
        });
        entry.exchanges.push(model::Exchange {
            from,
            to,
            request: "Test the boundary".into(),
            reply: "Exactly fifty qualifies.".into(),
        });
        *entry = serde_json::from_str(&serde_json::to_string(entry)?)?;
        let out = render(&mut app, &ctx, size, 0.3);
        assert!(!mentions(&out, "Exactly fifty"));
        let open = click(&mut app, &ctx, size, label_pos(&out, "View transcript"));
        assert!(mentions(&open, "Exactly fifty") && !mentions(&open, "Only the subtotal"));
        label_pos(&open, "Request");
        label_pos(&open, "Reply");
        for (name, text) in [
            ("Copy Request", "Test the boundary"),
            ("Copy Reply", "Exactly fifty qualifies."),
        ] {
            let at = button_pos(&open, name);
            let tapped = tap(&mut app, &ctx, size, at, egui::PointerButton::Primary);
            assert_eq!(copied(&tapped), Some(text));
        }
        let closed = click(&mut app, &ctx, size, label_pos(&open, "Hide transcript"));
        assert!(!mentions(&closed, "Exactly fifty"));
        assert_eq!(app.desk.session().history[0].body, body);
    }
    Ok(())
}

#[test]
fn cli_exchange_opens_the_saved_command_and_model_output() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.sidebar = false;
    let size = [840, 700];
    let mut entry = Entry::output("Codex", "I checked with Claude.");
    entry.work = Some(model::Work {
        steps: vec![(false, "Ran claude -p …".into())],
        details: vec![model::StepDetail {
            input: "claude -p 'Check the threshold'".into(),
            output: r#"{"type":"result","is_error":false,"result":"Confirmed the boundary."}"#
                .into(),
            secs: Some(2),
            ..Default::default()
        }],
        ..Default::default()
    });
    app.desk.session_mut().history.push(entry);
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.2);
    let out = click(&mut app, &ctx, size, label_pos(&out, "View output"));
    for key in [
        "Check the threshold",
        "Confirmed the boundary.",
        "Original CLI output",
    ] {
        label_pos(&out, key);
    }
    click(&mut app, &ctx, size, label_pos(&out, "Ask Claude directly"));
    let draft = &app.desk.session().draft;
    assert_eq!(draft.text, "@Claude ");
    let (to, context) = draft.group.as_ref().unwrap();
    assert_eq!(*to, Provider::Claude);
    assert!(context.contains("Check the threshold") && context.contains("Confirmed the boundary."));
    // The excerpt goes with this mention, never with a later one.
    app.desk.session_mut().draft.text = "Something else".into();
    render(&mut app, &ctx, size, 1.);
    assert!(app.desk.session().draft.group.is_none());
    Ok(())
}

#[test]
fn repeating_a_background_command_shows_the_run_still_without_a_reply() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.sidebar = false;
    let size = [840, 700];
    let mut entry = Entry::output("Claude", "Fixed the finding and asked Codex again.");
    let mut work = model::Work::default();
    let mut step = |failed: bool, name: &str, input: &str, output: String| {
        work.steps.push((failed, name.into()));
        work.details.push(model::StepDetail {
            input: input.into(),
            output,
            ..Default::default()
        });
    };
    let launched = |id: &str| {
        format!(
            "Command running in background with ID: {id}. Output is being written to: /tmp/tasks/{id}.output. You will be notified when it completes."
        )
    };
    let command = "codex exec 'Review the diff'";
    step(
        false,
        "Started Codex CLI · Review",
        command,
        launched("one"),
    );
    step(
        false,
        "Read one.output",
        "/tmp/tasks/one.output",
        "One finding.".into(),
    );
    step(
        false,
        "Started Codex CLI · Review",
        command,
        launched("two"),
    );
    // A failed look at the second run returned no reply either.
    step(
        true,
        "Read two.output",
        "/tmp/tasks/two.output",
        "File does not exist.".into(),
    );
    entry.work = Some(work);
    app.desk.session_mut().history.push(entry);
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.2);
    assert_eq!(count(&out, "View output"), 1);
    assert_eq!(count(&out, "Background"), 1);

    // Both runs later report completion without output, in reverse order.
    // Only the run that Claude actually read can lose its status-only notice.
    let p = Provider::Claude;
    let notices = ["two", "one"].map(|id| {
        let report = crate::provider::runtime::Report {
            name: format!("Codex CLI · Review {id}"),
            text: format!("Finished {id}.\n\nClaude reported the command status only. No Codex transcript was returned to initd."),
            step: Some(Box::new(crate::provider::StepUpdate {
                id: id.into(),
                doing: "Running Codex CLI".into(),
                done: "Codex CLI output".into(),
                detail: command.into(),
                result: Some((false, String::new())),
                ..Default::default()
            })),
            ..Default::default()
        };
        (p, crate::provider::Signal::Report(report))
    });
    let s = app.desk.session_mut();
    crate::engine::Job::replay(Route::Single(p), notices.into(), Duration::ZERO, s, &ctx);
    s.history = serde_json::from_slice(&serde_json::to_vec(&s.history)?)?;
    let out = settled(&mut app, &ctx, [980, 1050], 0.6);
    assert_eq!(count(&out, "No output"), 1);
    let notice = label_pos(
        &out,
        "Claude reported the command status only. No Codex transcript was returned to initd.",
    );
    assert!(notice.y > label_pos(&out, "Finished two.").y);
    assert!(notice.y < label_pos(&out, "Finished one.").y);
    Ok(())
}

// Controls that share a name, from the top left.
pub(super) fn controls(
    out: &egui::FullOutput,
    role: egui::accesskit::Role,
    name: &str,
) -> Vec<egui::Pos2> {
    let tree = out.platform_output.accesskit_update.as_ref().unwrap();
    let named = tree.nodes.iter().map(|(_, node)| node);
    let named = named.filter(|n| n.role() == role && n.label() == Some(name));
    let mut found: Vec<_> = named
        .map(|node| {
            let r = node.bounds().unwrap();
            egui::pos2((r.x0 + r.x1) as f32 * 0.5, (r.y0 + r.y1) as f32 * 0.5)
        })
        .collect();
    found.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    found
}

// Click and check, before a later frame can write it, that the change is due
// to be saved and not only shown.
fn change(app: &mut App, ctx: &Context, at: egui::Pos2) -> egui::FullOutput {
    let size = [790, 570];
    assert!(app.save_at.take().is_none());
    tap(app, ctx, size, at, egui::PointerButton::Primary);
    assert!(app.save_at.take().is_some());
    // The next click is one of its own, and not the second of a double-click.
    render(app, ctx, size, ctx.input(|i| i.time) + 0.4)
}

#[test]
fn waiting_prompts_are_edited_removed_and_released_from_their_rows() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    // A turn at work keeps released prompts in the queue.
    running(&mut app, &ctx, Provider::Codex, vec![], 5);
    let s = app.desk.session_mut();
    s.folders = vec![dir.path().to_owned()];
    for text in ["First prompt", "Second prompt", "Third prompt"] {
        s.queue.push_back(Pending::plain(s.order.clone(), text));
    }
    s.staged = true;
    let remove =
        |out: &egui::FullOutput| controls(out, egui::accesskit::Role::Button, "Remove from queue");
    let waiting = |app: &App| {
        let queue = &app.desk.session().queue;
        queue
            .iter()
            .map(|p| p.draft.text.clone())
            .collect::<Vec<_>>()
    };
    let out = settled(&mut app, &ctx, size, 0.);
    click(&mut app, &ctx, size, label_pos(&out, "First prompt"));
    let time = ctx.input(|i| i.time);
    let out = frame(&mut app, &ctx, size, time + 0.1, typed(", revised"));
    assert_eq!(waiting(&app)[0], "First prompt");
    let out = change(&mut app, &ctx, label_pos(&out, "Save"));
    let expected = ["First prompt, revised", "Second prompt", "Third prompt"];
    assert_eq!(waiting(&app), expected);
    let out = change(&mut app, &ctx, remove(&out)[0]);
    assert_eq!(waiting(&app), expected[1..]);
    assert!(app.desk.session().staged);
    // Sending one takes it to the front, and the rest follow.
    let last = controls(&out, egui::accesskit::Role::Button, "Send")[1];
    let out = change(&mut app, &ctx, last);
    assert_eq!(waiting(&app), ["Third prompt", "Second prompt"]);
    assert!(!app.desk.session().staged);
    app.desk.session_mut().staged = true;
    let out = change(&mut app, &ctx, remove(&out)[0]);
    change(&mut app, &ctx, remove(&out)[0]);
    // An emptied queue holds nothing back.
    let s = app.desk.session();
    assert!(s.queue.is_empty() && !s.staged);
    Ok(())
}

#[test]
fn waiting_prompts_are_reordered_by_dragging_or_with_the_arrows() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [790, 570];
    let s = app.desk.session_mut();
    s.folders = vec![dir.path().to_owned()];
    s.paused = true;
    for text in ["one", "two", "three", "four", "five"] {
        s.queue.push_back(Pending::plain(s.order.clone(), text));
    }
    let order = |app: &App| {
        let texts = app.desk.session().queue.iter();
        texts.map(|p| p.draft.text.clone()).collect::<Vec<_>>()
    };
    let name = "Drag to reorder · or press ↑ and ↓";
    let grips = |out: &egui::FullOutput| controls(out, egui::accesskit::Role::Button, name);
    let out = settled(&mut app, &ctx, size, 0.);
    let at = grips(&out);
    let drag = |app: &mut App, from: egui::Pos2, to: egui::Pos2, release: bool| {
        let button = egui::PointerButton::Primary;
        let mut t = ctx.input(|i| i.time);
        let mut step = |events| {
            t += 0.05;
            frame(app, &ctx, size, t, events)
        };
        step(vec![egui::Event::PointerMoved(from)]);
        step(vec![pointer(from, button, true)]);
        step(vec![egui::Event::PointerMoved(from.lerp(to, 0.5))]);
        step(vec![egui::Event::PointerMoved(to)]);
        if release {
            step(vec![pointer(to, button, false)]);
        }
    };
    let below = egui::vec2(0., 10.);
    drag(&mut app, at[0], at[2] + below, true);
    assert_eq!(order(&app), ["two", "three", "one", "four", "five"]);
    assert!(app.save_at.is_some());
    drag(&mut app, at[2], at[0] - below, true);
    assert_eq!(order(&app), ["one", "two", "three", "four", "five"]);
    // Let go where it was, or after the queue moved on, it changes nothing.
    drag(&mut app, at[1], at[1] + below, true);
    drag(&mut app, at[0], at[2] + below, false);
    app.desk.session_mut().queue.pop_front();
    let t = ctx.input(|i| i.time);
    render(&mut app, &ctx, size, t + 0.05);
    let up = pointer(at[2], egui::PointerButton::Primary, false);
    frame(&mut app, &ctx, size, t + 0.1, vec![up]);
    assert_eq!(order(&app), ["two", "three", "four", "five"]);

    // The focus stays with the prompt that moves.
    let out = settled(&mut app, &ctx, size, t + 0.2);
    let update = out.platform_output.accesskit_update.unwrap();
    let grips = update.nodes.iter().filter(|(_, n)| n.label() == Some(name));
    let top = |n: &egui::accesskit::Node| n.bounds().unwrap().y0;
    let first = grips.min_by(|a, b| top(&a.1).total_cmp(&top(&b.1)));
    let focus = egui::accesskit::ActionRequest {
        action: egui::accesskit::Action::Focus,
        target: first.unwrap().0,
        data: None,
    };
    let focus = vec![egui::Event::AccessKitActionRequest(focus)];
    frame(&mut app, &ctx, size, t + 0.8, focus);
    let press = |app: &mut App, k| {
        let t = ctx.input(|i| i.time);
        render(app, &ctx, size, t + 0.05);
        frame(app, &ctx, size, t + 0.1, vec![key(k)]);
    };
    press(&mut app, Key::ArrowUp);
    for _ in 0..2 {
        press(&mut app, Key::ArrowDown);
    }
    assert_eq!(order(&app), ["three", "four", "two", "five"]);
    press(&mut app, Key::ArrowUp);
    assert_eq!(order(&app), ["three", "two", "four", "five"]);
    Ok(())
}

#[test]
fn removing_an_attached_image_keeps_the_others() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let images = ["a.png", "b.png"].map(|name| dir.path().join(name));
    let s = app.desk.session_mut();
    s.folders = vec![dir.path().to_owned()];
    s.draft.images = images.to_vec();
    let out = settled(&mut app, &ctx, [790, 570], 0.);
    let marks = controls(&out, egui::accesskit::Role::Button, "Remove image");
    change(&mut app, &ctx, marks[0]);
    assert_eq!(app.desk.session().draft.images, images[1..]);
    Ok(())
}

#[cfg(unix)]
#[test]
fn the_context_panel_sets_a_limit_and_compacts_on_request() -> Result<()> {
    let (_f, _dir, mut app, ctx) = background::stand_in()?;
    let s = app.desk.session_mut();
    let p = s.order.primary();
    s.thread_mut(p, false).id = Some("saved".into());
    // A turn at work keeps the request in the queue.
    running(&mut app, &ctx, p, vec![], 5);
    egui::Popup::open_id(&ctx, chat::context_id());
    let out = settled(&mut app, &ctx, [790, 570], 0.);
    for limit in [Some(100_000), None] {
        change(&mut app, &ctx, label_pos(&out, "Auto-compact limit"));
        let profile = &app.desk.session().order.profiles[p as usize];
        assert_eq!(profile.compact, limit);
    }
    change(&mut app, &ctx, label_pos(&out, "Compact now"));
    let queue = &app.desk.session().queue;
    assert!(queue.len() == 1 && queue[0].order.compact, "{}", app.notice);
    Ok(())
}

#[test]
fn another_model_or_provider_starts_without_the_last_ones_choices() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    ctx.enable_accesskit();
    let size = [1060, 730];
    app.setup.info[0].models = ["Opus", "Sonnet"]
        .map(|name| model::Model {
            id: name.to_lowercase(),
            name: name.into(),
            efforts: vec!["high".into()],
            ..Default::default()
        })
        .into();
    let s = app.desk.session_mut();
    s.order.route = Route::Single(Provider::Claude);
    s.draft.text = "@Claude Check the totals".into();
    let profile = &mut s.order.profiles[0];
    profile.model = "opus".into();
    profile.effort = "high".into();
    profile.steering = "Written for Opus.".into();
    egui::Popup::open_id(&ctx, egui::Id::new("composer models"));
    let out = settled(&mut app, &ctx, size, 0.);
    let out = click(&mut app, &ctx, size, button_pos(&out, "Sonnet"));
    let profile = &app.desk.session().order.profiles[0];
    assert_eq!(profile.model, "sonnet");
    assert!(profile.effort.is_empty() && profile.steering.is_empty());
    click(&mut app, &ctx, size, button_pos(&out, "Codex models"));
    let s = app.desk.session();
    assert_eq!(s.order.route, Route::Single(Provider::Codex));
    assert_eq!(s.draft.text, "@Codex Check the totals");
    Ok(())
}

#[cfg(unix)]
#[test]
fn deny_and_allow_answer_the_request_in_front() -> Result<()> {
    use crate::engine::tests::{Fixture, wait_for};
    let f = Fixture::new()?;
    let (_dir, mut app, ctx) = app()?;
    let size = [1220, 760];
    let p = Provider::Codex;
    let s = app.desk.session_mut();
    s.folders = vec![f.root.clone()];
    s.order.route = Route::Single(p);
    let mut job = f.launch(s, Route::Single(p), "approvals", &ctx)?;
    assert!(!wait_for(&mut job, s, &ctx, |j| j.sides[1].requests.len() == 2)?);
    app.jobs.insert(0, job);
    // The stand-in ends its turn only if second.txt was declined and
    // first.txt accepted.
    for (n, (file, button)) in [("second.txt", "Deny"), ("first.txt", "Allow once")]
        .into_iter()
        .enumerate()
    {
        let front = app.jobs[&0].sides[1].requests.front();
        assert!(front.is_some_and(|r| r.detail.contains(file)));
        settled(&mut app, &ctx, size, 2. * n as f64);
        let out = settled(&mut app, &ctx, size, 2. * n as f64 + 1.);
        // No frame after the click, which could already take in the end.
        let at = label_pos(&out, button);
        tap(&mut app, &ctx, size, at, egui::PointerButton::Primary);
        assert_eq!(app.jobs[&0].sides[1].requests.len(), 1 - n);
    }
    let mut job = app.jobs.remove(&0).unwrap();
    let s = app.desk.session_mut();
    assert!(wait_for(&mut job, s, &ctx, |_| false)?);
    let line = s.history.last().unwrap();
    assert!(!line.failed, "{}", line.body);
    assert_eq!(line.files, [PathBuf::from("first.md")]);
    Ok(())
}

#[test]
fn unrestricted_access_is_confirmed_before_it_applies() -> Result<()> {
    use egui::accesskit::Role;
    for p in BOTH {
        let (_dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        let size = [1140, 750];
        let i = p as usize;
        app.desk.session_mut().order.route = Route::Single(p);
        // Auto is only offered for a model that supports it.
        let modes = p.modes().iter().filter(|(id, _)| *id != "auto");
        for &(id, title) in modes {
            let before = app.desk.session().order.profiles[i].mode.clone();
            egui::Popup::open_id(&ctx, egui::Id::new("composer permissions"));
            let time = ctx.input(|i| i.time);
            let out = settled(&mut app, &ctx, size, time + 0.1);
            assert!(controls(&out, Role::RadioButton, "Auto").is_empty());
            let choice = controls(&out, Role::RadioButton, title);
            click(&mut app, &ctx, size, choice[0]);
            let mode = &app.desk.session().order.profiles[i].mode;
            if matches!(id, "danger-full-access" | "bypassPermissions") {
                assert!(matches!(&app.dialog, Dialog::Unsafe(to, m) if *to == p && m == id));
                assert_eq!(*mode, before);
            } else {
                assert!(app.dialog == Dialog::None);
                assert_eq!(mode, id);
            }
        }
        assert!(matches!(app.dialog, Dialog::Unsafe(..)), "{p:?}");
    }
    Ok(())
}

#[test]
fn stop_ends_the_invited_provider_and_leaves_other_background_work() -> Result<()> {
    for invited in [true, false] {
        let (dir, mut app, ctx) = app()?;
        ctx.enable_accesskit();
        let size = [790, 570];
        let (lead, guest) = (Provider::Codex, Provider::Claude);
        let s = app.desk.session_mut();
        s.folders = vec![dir.path().to_owned()];
        s.order.route = Route::Single(lead);
        running(&mut app, &ctx, guest, working(), 5);
        let other = app.jobs.remove(&0).unwrap();
        app.background_jobs.insert((0, guest), other);
        running(&mut app, &ctx, lead, working(), 5);
        app.jobs.get_mut(&0).unwrap().paired = invited;
        let out = settled(&mut app, &ctx, size, 0.);
        let stop = button_pos(&out, "Stop Codex and its agents in this session");
        click(&mut app, &ctx, size, stop);
        assert!(app.jobs[&0].stopping());
        assert_eq!(app.background_jobs[&(0, guest)].stopping(), invited);
    }
    Ok(())
}

// A screen reader needs every message, so its window is drawn in full. The
// other one skips what is out of view and must look and act the same.
#[test]
fn skipping_messages_out_of_view_changes_nothing_to_see_or_reach() -> Result<()> {
    let window = |reader: bool| -> Result<_> {
        let (dir, mut app, ctx) = app()?;
        if reader {
            ctx.enable_accesskit();
        }
        app.sidebar = false;
        let history = &mut app.desk.session_mut().history;
        for i in 0..24 {
            history.push(prompt(&format!("Prompt {i}"), Provider::Claude));
            let text = format!("`cart_{i}.rs` has **more**.\n\n").repeat(1 + i % 5);
            history.push(Entry::output("Claude", text));
        }
        Ok((dir, app, ctx))
    };
    let mut windows = [window(false)?, window(true)?];
    let mut time = 0.;
    let mut both = |step: &str, change: fn(&mut App), events: Vec<egui::Event>| {
        let mut last = None;
        for (n, events) in [events, vec![], vec![]].into_iter().enumerate() {
            time += 0.3;
            let [ours, all] = windows.each_mut().map(|(_, app, ctx)| {
                if n == 0 {
                    change(app);
                }
                let size = [if step == "narrower" { 520 } else { 760 }, 620];
                let out = frame(app, ctx, size, time, events.clone());
                let seen = out
                    .shapes
                    .iter()
                    .filter(|s| s.clip_rect.intersects(s.shape.visual_bounding_rect()));
                let shown = seen.filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some((t.galley.text().to_owned(), t.pos.round())),
                    // This includes the scroll bar.
                    egui::Shape::Rect(r) => {
                        Some((format!("{:?}", r.rect.size().round()), r.rect.min.round()))
                    }
                    _ => None,
                });
                let focus = ctx.memory(|m| m.focused());
                let focus = focus.and_then(|id| ctx.read_response(id)).map(|r| r.rect);
                (shown.collect::<Vec<_>>(), focus)
            });
            assert_eq!(ours, all, "{step}");
            last = Some(ours);
        }
        let layer = egui::LayerId::background();
        let drawn = |ctx: &Context| ctx.viewport(|v| v.prev_pass.widgets.get_layer(layer).count());
        let [ours, all] = windows.each_ref().map(|(_, _, ctx)| drawn(ctx));
        let (shown, focus) = last.unwrap();
        (shown, focus, ours * 2 < all)
    };
    let wheel = |y| scroll(egui::pos2(300., 250.), egui::vec2(0., y));
    assert!(both("open", |_| {}, vec![]).2, "nothing was skipped");
    both("scroll", |_| {}, wheel(900.));
    let edit = |app: &mut App| app.desk.session_mut().history[5].body = "Edited\n\n".repeat(9);
    both("edit above", edit, vec![]);
    let reply = |app: &mut App| {
        let reply = Entry::output("Claude", "A later reply");
        app.desk.session_mut().history.push(reply);
    };
    both("new reply", reply, vec![]);
    both("narrower", |_| {}, vec![]);
    both(
        "larger text",
        |app| app.desk.appearance.chat_size = 19,
        vec![],
    );
    both("first message", |app| app.stacks.jump = Some(0), vec![]);
    // A menu and the focus stay when their message leaves the view.
    let link = egui::pos2(90., 192.);
    both("point at a file", |_| {}, hover(link));
    let menu = [true, false].map(|p| pointer(link, egui::PointerButton::Secondary, p));
    both("file menu", |_| {}, menu.into());
    let shown = both("scroll away", |_| {}, wheel(-900.)).0;
    assert!(shown.iter().any(|(text, _)| text == "Copy path"));
    both("close the menu", |_| {}, vec![key(Key::Escape)]);
    for _ in 0..26 {
        both("next control", |_| {}, vec![key(Key::Tab)]);
    }
    both("leave the focus", |_| {}, wheel(3000.));
    assert!(
        both("next control", |_| {}, vec![key(Key::Tab)])
            .1
            .is_some()
    );
    Ok(())
}

#[test]
fn the_button_to_the_end_names_a_new_reply_only_when_there_is_one() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let size = [1130, 890];
    app.desk.appearance.reduce_motion = true;
    let p = Provider::Codex;
    app.desk.session_mut().order.route = Route::Single(p);
    let said = |lines: usize| vec![Signal::Delta("A line.\n\n".repeat(lines))];
    running(&mut app, &ctx, p, said(60), 9);
    let step = |app: &mut App, events| {
        let t = ctx.input(|i| i.time);
        frame(app, &ctx, size, t + 0.1, events);
        settled(app, &ctx, size, t + 0.3);
        settled(app, &ctx, size, t + 2.)
    };
    let up = || scroll(egui::pos2(600., 400.), egui::vec2(0., 400.));
    step(&mut app, vec![]);
    let out = step(&mut app, up());
    label_pos(&out, "Jump to latest");
    // It goes on being written, and then it is complete.
    running(&mut app, &ctx, p, said(70), 9);
    let out = step(&mut app, vec![]);
    let at = label_pos(&out, "New reply");
    tap(&mut app, &ctx, size, at, egui::PointerButton::Primary);
    let out = step(&mut app, up());
    label_pos(&out, "Jump to latest");
    app.jobs.clear();
    let body = "A line.\n\n".repeat(70);
    let history = &mut app.desk.session_mut().history;
    history.push(Entry::output(p.name(), body));
    label_pos(&step(&mut app, vec![]), "New reply");
    Ok(())
}

#[test]
fn a_quote_holds_its_place_in_a_growing_reply_and_stays_clear_of_the_jump_button() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    let size = [1130, 890];
    app.sidebar = false;
    app.desk.appearance.reduce_motion = true;
    let p = Provider::Claude;
    let s = app.desk.session_mut();
    s.folders = vec![dir.path().to_owned()];
    s.order.route = Route::Single(p);
    s.history.push(prompt("Check the cart", p));
    let text = "Orders pay a flat fee until the cart reaches the limit, ".repeat(8);
    let said = |more: &str| {
        let mut signals = working();
        let before = "An earlier line.\n\n".repeat(30);
        signals.push(Signal::Delta(format!("{before}Start here. {text}{more}")));
        signals
    };
    running(&mut app, &ctx, p, said(""), 9);
    let out = settled(&mut app, &ctx, size, 0.);
    let (rect, _) = text_rect(&out, "Start here.");
    let from = rect.left_top() + egui::vec2(0.5, 4.);
    let out = select(&mut app, &ctx, size, from, from + egui::vec2(400., 26.));
    click(&mut app, &ctx, size, label_pos(&out, "Quote"));
    let marks = |app: &mut App| {
        let t = ctx.input(|i| i.time);
        let out = settled(app, &ctx, size, t + 0.1);
        let marks = out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Vec(v) if matches!(v.last(), Some(egui::Shape::Text(_))) => Some(
                v.iter()
                    .map(|s| s.visual_bounding_rect())
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        });
        let mut marks = marks.expect("the quoted text is marked");
        marks.pop();
        marks
    };
    let before = marks(&mut app);
    assert_eq!(before.len(), 2, "one for each row");
    // The paragraph itself goes on, and more follows it.
    let more = "and more words. ".repeat(20) + &"\n\nA later line.".repeat(40);
    running(&mut app, &ctx, p, said(&more), 12);
    assert_eq!(marks(&mut app), before);
    let t = ctx.input(|i| i.time);
    frame(&mut app, &ctx, size, t + 0.1, vec![key(Key::Enter)]);
    assert!(
        app.desk
            .session()
            .draft
            .text
            .starts_with("> Start here. Orders")
    );

    // Away from the end, the control stays above the button at the bottom.
    let t = ctx.input(|i| i.time);
    let down = scroll(egui::pos2(560., 400.), egui::vec2(0., -400.));
    frame(&mut app, &ctx, size, t + 0.1, down);
    for n in 0..20 {
        render(&mut app, &ctx, size, t + 0.2 + 0.05 * f64::from(n));
    }
    let out = settled(&mut app, &ctx, size, t + 2.);
    let jump = label_pos_any(&out, &["Jump to latest", "New reply"]);
    let low = texts(&out)
        .filter(|t| t.galley.text() == "A later line.")
        .map(|t| t.pos)
        .filter(|at| at.y < jump.y - 30.)
        .max_by(|a, b| a.y.total_cmp(&b.y))
        .expect("a line above the button");
    let to = egui::pos2(low.x + 60., low.y + 8.);
    let out = select(&mut app, &ctx, size, low + egui::vec2(0.5, 4.), to);
    let pill = label_pos(&out, "Quote");
    assert!(pill.y + 15. <= jump.y - 15., "{pill:?} {jump:?}");
    Ok(())
}

fn label_pos_any(out: &egui::FullOutput, names: &[&str]) -> egui::Pos2 {
    let name = names.iter().find(|name| shows(out, name));
    label_pos(out, name.expect("a button to the end"))
}
