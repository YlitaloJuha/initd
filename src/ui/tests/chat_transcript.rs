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
    label_pos(&hover, "Turn 3 of 45");
    label_pos(&hover, "Prompt 2");
    label_pos(&hover, "Reply 2 with code.");
    assert!(app.stacks.at_bottom);
    click(&mut app, &ctx, size, at);
    let middle = app.stacks.reading.unwrap();
    assert!(middle > 6 && middle < 130, "intermediate row {middle}");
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
    // The composer now begins with the same provider marks as the feed.
    let composer = label_pos(&out, "@Claude").y;
    assert!(
        !out.shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Group chat"))
    );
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
        render(&mut app, &ctx, size, 0.);
        let mut out = render(&mut app, &ctx, size, 0.1);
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
    app.paint.loaded(
        &ctx,
        path.clone(),
        true,
        Ok(original.clone()),
        &mut app.notice,
    );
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
    let deadline = Instant::now() + Duration::from_secs(3);
    while app.paint.busy() {
        app.messages(&ctx);
        ensure!(Instant::now() < deadline, "Image save stalled");
        thread::sleep(Duration::from_millis(2));
    }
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
    let path = media::store(&app.store.media, original.clone())?;
    app.preview(&ctx, path.clone(), Some(0));
    app.paint
        .loaded(&ctx, path, true, Ok(original), &mut app.notice);
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.2);
    click(&mut app, &ctx, size, label_pos(&out, "Marker"));
    // A flick across the picture covers about 60 points between two frames.
    for (i, x) in [270., 330., 390., 450., 450.].into_iter().enumerate() {
        let pos = egui::pos2(x, 300.);
        let mut events = vec![egui::Event::PointerMoved(pos)];
        if i == 0 || i == 4 {
            events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: i == 0,
                modifiers: Default::default(),
            });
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
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.1);
    for line in ["Every order pays", "Shipping is now free"] {
        let pos = text_rect(&out, line).0.center();
        let pressed = click(&mut app, &ctx, size, pos);
        let t = ctx.input(|i| i.time);
        let settled = render(&mut app, &ctx, size, t + 0.12);
        let keyed = frame(
            &mut app,
            &ctx,
            size,
            t + 0.2,
            vec![egui::Event::Key {
                key: Key::R,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    shift: true,
                    ..command()
                },
            }],
        );
        for frame in [pressed, settled, keyed] {
            assert!(!copied(&frame));
            assert!(
                !frame.shapes.iter().any(
                    |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Quote")
                )
            );
        }
        assert!(app.desk.session().draft.text.is_empty());
    }
    Ok(())
}

#[test]
fn live_steps_hold_the_reply_in_place_and_animate_unless_disabled() -> Result<()> {
    use crate::provider::{Signal, StepUpdate};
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
            let s = app.desk.session_mut();
            let mut steps = vec![(p, Signal::Delta("Progress here".into()))];
            for i in 1..=count {
                steps.push((
                    p,
                    Signal::Step(StepUpdate {
                        id: i.to_string(),
                        doing: format!("Working on {i}"),
                        done: format!("Finished {i}"),
                        detail: format!("Details for {i}"),
                        ..Default::default()
                    }),
                ));
            }
            app.jobs.insert(
                0,
                Job::replay(s.order.route, steps, Duration::from_secs(8), s, &ctx),
            );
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
        render(&mut app, &ctx, size, 0.);
        let out = render(&mut app, &ctx, size, 0.1);
        assert!(app.html.is_none() && !app.dock.open);
        let out = click(&mut app, &ctx, size, label_pos(&out, "Preview here"));
        assert!(app.html.is_some() && !app.dock.open);
        assert!(
            !out.shapes.iter().any(
                |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Preview here")
            )
        );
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
        render(&mut app, &ctx, size, time + 0.1);
        let out = render(&mut app, &ctx, size, time + 0.2);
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
    assert!(
        !out.shapes.iter().any(
            |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains("1 lookup"))
        )
    );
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
        let has = |out: &egui::FullOutput, part: &str| {
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains(part)))
        };
        assert!(!has(&out, "View transcript"));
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
        assert!(!has(&out, "Exactly fifty"));
        let open = click(&mut app, &ctx, size, label_pos(&out, "View transcript"));
        assert!(has(&open, "Exactly fifty") && !has(&open, "Only the subtotal"));
        label_pos(&open, "Request");
        label_pos(&open, "Reply");
        let closed = click(&mut app, &ctx, size, label_pos(&open, "Hide transcript"));
        assert!(!has(&closed, "Exactly fifty"));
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
    Ok(())
}

#[test]
fn repeating_a_background_command_shows_the_run_still_without_a_reply() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.sidebar = false;
    let size = [840, 700];
    let mut entry = Entry::output("Claude", "Fixed the finding and asked Codex again.");
    let mut work = model::Work::default();
    let mut step = |name: &str, input: &str, output: String| {
        work.steps.push((false, name.into()));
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
    step("Started Codex CLI · Review", command, launched("one"));
    step(
        "Read one.output",
        "/tmp/tasks/one.output",
        "One finding.".into(),
    );
    step("Started Codex CLI · Review", command, launched("two"));
    entry.work = Some(work);
    app.desk.session_mut().history.push(entry);
    render(&mut app, &ctx, size, 0.);
    let out = render(&mut app, &ctx, size, 0.2);
    let rows = |status: &str| {
        let texts = out
            .shapes
            .iter()
            .filter(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == status));
        texts.count()
    };
    assert_eq!((rows("View output"), rows("Background")), (1, 1));
    Ok(())
}
