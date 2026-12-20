use super::*;

fn prompt(text: &str, provider: Provider) -> Entry {
    let mut entry = Entry::output(format!("You · {}", provider.name()), text);
    entry.input = true;
    entry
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
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    let marks = chapter_marks(&out);
    assert_eq!(marks.len(), 45);
    assert!(app.stacks.at_bottom && app.show_history[&0] == 60);
    let at = marks[2];
    let hover = frame(
        &mut app,
        &ctx,
        size,
        0.2,
        vec![egui::Event::PointerMoved(at)],
    );
    label_pos(&hover, "Prompt 2");
    label_pos(&hover, "Reply 2 with code.");
    assert!(app.stacks.at_bottom);
    click(&mut app, &ctx, size, at);
    let out = frame(
        &mut app,
        &ctx,
        size,
        0.6,
        vec![egui::Event::PointerMoved(egui::pos2(350., 150.))],
    );
    label_pos(&out, "Prompt 2");
    assert!(!app.stacks.at_bottom);
    assert!(app.show_history[&0] >= 129);
    assert_eq!(chapter_marks(&out), marks);
    // At a smaller height the rail scrolls without moving the message.
    let size = [790, 570];
    render(&mut app, &ctx, size, 0.7);
    let out = render(&mut app, &ctx, size, 0.8);
    let marks = chapter_marks(&out);
    assert!(!marks.is_empty() && marks.len() < 45);
    let at = marks[3];
    let before = label_pos(&out, "Prompt 2");
    frame(
        &mut app,
        &ctx,
        size,
        0.9,
        vec![
            egui::Event::PointerMoved(at),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., -600.),
                modifiers: Default::default(),
            },
        ],
    );
    for i in 1..=8 {
        render(&mut app, &ctx, size, 0.9 + i as f64 * 0.05);
    }
    let out = render(&mut app, &ctx, size, 1.4);
    assert_eq!(label_pos(&out, "Prompt 2"), before);
    let last = *chapter_marks(&out).last().unwrap();
    let out = frame(
        &mut app,
        &ctx,
        size,
        1.5,
        vec![egui::Event::PointerMoved(last)],
    );
    label_pos(&out, "Reply 44 with code.");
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
    render(&mut app, &ctx, size, 0.);
    render(&mut app, &ctx, size, 0.1);
    assert!(app.desk.sessions[1].draft.images.is_empty());
    let enter = egui::Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    frame(&mut app, &ctx, size, 0.2, vec![enter]);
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
fn hover_and_drafting_keep_positions_and_reply_preserves_the_draft() -> Result<()> {
    let (dir, mut app, ctx) = app()?;
    example(&mut app, dir.path());
    let size = [1130, 890];
    app.desk.appearance.reduce_motion = true;
    render(&mut app, &ctx, size, 0.);
    let idle = render(&mut app, &ctx, size, 0.1);
    let heading = label_pos(&idle, "Boundary tests");
    let count = |out: &egui::FullOutput, text: &str| {
        out.shapes
            .iter()
            .filter(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == text))
            .count()
    };
    assert_eq!(count(&idle, "cart.rs:42"), 0, "already linked inline");
    assert_eq!(count(&idle, "Codex"), 1, "provider only on reply");
    assert_eq!(count(&idle, "Wrap"), 0, "short code fits on one line");
    assert_eq!(count(&idle, "Copy"), 1, "code is immediately copyable");
    let active = frame(
        &mut app,
        &ctx,
        size,
        0.2,
        vec![egui::Event::PointerMoved(heading)],
    );
    let reply = label_pos(&active, "Reply");
    let ask = label_pos(&active, "Ask Codex");
    app.desk.session_mut().draft.text = "My pending question".into();
    let editing = render(&mut app, &ctx, size, 0.3);
    assert_eq!(heading, label_pos(&editing, "Boundary tests"));
    assert_eq!(reply, label_pos(&editing, "Reply"));
    click(&mut app, &ctx, size, ask);
    assert_eq!(app.desk.session().draft.text, "My pending question");
    // Leave the caret inside the pending question before quoting a reply.
    let prompt = egui::Id::new(("prompt", 0usize));
    let mut state = TextEdit::load_state(&ctx, prompt).unwrap();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(2),
        )));
    state.store(&ctx, prompt);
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
    frame(
        &mut app,
        &ctx,
        size,
        1.1,
        vec![egui::Event::Text("One more thing".into())],
    );
    assert_eq!(app.desk.session().draft.text, expected);
    Ok(())
}

fn text_rect(out: &egui::FullOutput, part: &str) -> (egui::Rect, String) {
    out.shapes
        .iter()
        .rev()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().contains(part) => Some((
                egui::Rect::from_min_size(t.pos, t.galley.size()),
                t.galley.text().to_owned(),
            )),
            _ => None,
        })
        .unwrap_or_else(|| panic!("Missing text {part}"))
}

fn copied(out: &egui::FullOutput) -> bool {
    out.platform_output
        .commands
        .iter()
        .any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(_)))
}

// Drag from one point to another like a mouse selecting text.
fn select(
    app: &mut App,
    ctx: &Context,
    size: [u32; 2],
    from: egui::Pos2,
    to: egui::Pos2,
) -> egui::FullOutput {
    let t = ctx.input(|i| i.time);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let steps = [
        vec![egui::Event::PointerMoved(from)],
        vec![button(from, true)],
        vec![egui::Event::PointerMoved(from.lerp(to, 0.5))],
        vec![egui::Event::PointerMoved(to)],
        vec![button(to, false)],
        vec![],
    ];
    let mut last = None;
    for (n, events) in steps.into_iter().enumerate() {
        let out = frame(app, ctx, size, t + 0.05 * (n + 1) as f64, events);
        assert!(!copied(&out), "selecting never writes the clipboard");
        last = Some(out);
    }
    last.unwrap()
}

fn set_caret(ctx: &Context, at: usize) {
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
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    assert!(
        !out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Quote")),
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
    assert!(!copied(&out));
    assert_eq!(app.desk.session().draft.text, format!("> {codex}\n\n"));
    let t = ctx.input(|i| i.time);
    let out = frame(
        &mut app,
        &ctx,
        size,
        t + 0.1,
        vec![egui::Event::Text("Agreed".into())],
    );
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
    let shortcut = egui::Event::Key {
        key: Key::R,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers {
            shift: true,
            ..command()
        },
    };
    let out = frame(&mut app, &ctx, size, t + 0.1, vec![shortcut]);
    assert!(!copied(&out));
    render(&mut app, &ctx, size, t + 0.2);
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
    assert_eq!(app.desk.session().draft.text, format!("> {prompt}\n\n"));
    assert!(app.desk.session().queue.is_empty() && app.jobs.is_empty());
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
    let mut signals = working(p);
    signals.push((
        p,
        crate::provider::Signal::Delta("More details.\n\n".repeat(45)),
    ));
    let job = Job::replay(s.order.route, signals, Duration::from_secs(8), s, &ctx);
    app.jobs.insert(0, job);
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    let out = click(&mut app, &ctx, size, label_pos(&out, "1 failed"));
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
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    click(&mut app, &ctx, size, label_pos(&out, "Show full message"));
    // Keep the text being read in view, even when the expanded footer
    // no longer fits. Jumping down makes the collapse control reachable.
    let out = render(&mut app, &ctx, size, 0.7);
    assert!(!app.stacks.at_bottom);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Jump to latest"));
    assert!(app.stacks.at_bottom);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Show less"));
    label_pos(&out, "Show full message");
    assert_eq!(app.desk.session().history[0].body, text);
    Ok(())
}

#[test]
fn saved_chat_details_expand_page_and_copy_without_changing_the_answer() -> Result<()> {
    use crate::provider::{Signal, StepUpdate};
    let (dir, mut app, ctx) = app()?;
    let size = [1130, 890];
    let p = Provider::Codex;
    let s = app.desk.session_mut();
    s.folders = vec![dir.path().to_owned()];
    s.order.route = Route::Single(p);
    s.history.push(prompt("Run the tests", p));
    let full = format!("{}last page", "a".repeat(8192));
    let signals = vec![
        (p, Signal::SummaryDelta("Checked the failing case.".into())),
        (
            p,
            Signal::Step(StepUpdate {
                id: "1".into(),
                doing: "Testing".into(),
                done: "Ran tests".into(),
                detail: "cargo test".into(),
                result: Some((true, full.clone())),
            }),
        ),
        (p, Signal::Delta("One test failed.".into())),
    ];
    let job = Job::replay(s.order.route, signals, Duration::from_secs(8), s, &ctx);
    app.jobs.insert(0, job);
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Reasoning summary"));
    label_pos(&out, "Checked the failing case.");
    let mut job = app.jobs.remove(&0).unwrap();
    assert!(job.end(p, app.desk.session_mut(), &ctx));
    assert!(app.save_now());
    drop(app);
    let (store, desk) = Store::open(dir.path().join("store"))?;
    let entry = desk.session().history.last().unwrap();
    assert_eq!(entry.body, "One test failed.");
    let steps = format!(
        "1 step · {}",
        model::span(entry.work.as_ref().unwrap().secs)
    );
    let mut app = App::new(store, desk);
    app.setup.next_poll = Instant::now() + Duration::from_secs(3600);
    app.explorer.entry(0).or_default();
    render(&mut app, &ctx, size, 1.);
    let out = render(&mut app, &ctx, size, 1.1);
    let out = click(&mut app, &ctx, size, label_pos(&out, "Reasoning summary"));
    label_pos(&out, "Checked the failing case.");
    let out = click(&mut app, &ctx, size, label_pos(&out, &steps));
    let out = click(&mut app, &ctx, size, label_pos(&out, "Ran tests"));
    let out = click(&mut app, &ctx, size, label_pos(&out, "Next"));
    label_pos(&out, "last page");
    let pos = label_pos(&out, "Copy output");
    let mut copied = false;
    let time = ctx.input(|i| i.time);
    for (n, pressed) in [true, false].into_iter().enumerate() {
        let out = frame(
            &mut app,
            &ctx,
            size,
            time + 0.1 * (n + 1) as f64,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        copied |= out
            .platform_output
            .commands
            .iter()
            .any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(text) if text == &full));
    }
    assert!(copied);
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
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    let times: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().contains(':') => {
                let text = t.galley.text();
                let digits = text.chars().filter(char::is_ascii_digit).count();
                (digits + 1 == text.len()).then(|| text.to_owned())
            }
            _ => None,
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
    let muted = out.shapes.iter().all(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == "09:05" || t.galley.text() == year => {
            t.galley.rows[0].visuals.mesh.vertices[0].color == colors().muted
        }
        _ => true,
    });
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
    render(&mut app, &ctx, size, 0.);
    let asleep = render(&mut app, &ctx, size, 0.1);
    let reply = label_pos(&asleep, "Tests passed.");
    let caption = "No agents running";
    assert!(label_pos(&asleep, caption).y > reply.y + 72.);
    let awake = |out: &egui::FullOutput| {
        assert!(
            !out.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text()==caption))
        );
    };
    app.desk.session_mut().draft.text = "Follow up".into();
    let draft = render(&mut app, &ctx, size, 0.2);
    awake(&draft);
    assert_eq!(label_pos(&draft, "Tests passed."), reply);
    let s = app.desk.session_mut();
    s.draft.text.clear();
    let job = Job::replay(
        Route::Single(p),
        working(p),
        Duration::from_secs(2),
        s,
        &ctx,
    );
    app.jobs.insert(0, job);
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
    assert_eq!(
        out.shapes
            .iter()
            .filter(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="FreeHand mode"))
            .count(),
        1
    );
    for (mark, expected) in [("Claude mark", 2), ("OpenAI mark", 1)] {
        let texture = ctx
            .data(|d| d.get_temp::<egui::TextureHandle>(egui::Id::new(mark)))
            .unwrap();
        let marks: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Mesh(m)
                    if m.texture_id == texture.id() && m.calc_bounds().left() < 120. =>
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
