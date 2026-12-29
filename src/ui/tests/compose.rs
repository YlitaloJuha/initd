//! What reaches the draft from the editor, from dropped files and from earlier
//! prompts, driven with keys, clicks and drops in the whole window.
use super::find::{opened, send};
use super::*;

const SIZE: [u32; 2] = [1240, 800];

fn draft(app: &App) -> &str {
    &app.desk.session().draft.text
}

fn go_to(app: &mut App, ctx: &Context, file: usize, line: usize) -> egui::FullOutput {
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.active = Some(file);
    ex.jump = Some(crate::locations::Location {
        path: ex.docs[file].path.clone(),
        line,
        column: 1,
    });
    send(app, ctx, vec![])
}

fn select_down(app: &mut App, ctx: &Context, lines: usize) {
    let down = key_with(Key::ArrowDown, true, egui::Modifiers::SHIFT);
    send(app, ctx, vec![down; lines]);
}

// The start of a line in the open file, as it was drawn.
pub(super) fn line_at(out: &egui::FullOutput, line: &str) -> egui::Pos2 {
    let (text, at) = texts(out)
        .find_map(|t| Some((t, t.galley.text().find(line)?)))
        .unwrap();
    let at = text.galley.text()[..at].chars().count();
    let cursor = egui::text::CCursor::new(at + 1);
    text.pos + text.galley.pos_from_cursor(cursor).center().to_vec2()
}

#[test]
fn selected_lines_collect_in_the_draft_with_their_place_in_the_file() -> Result<()> {
    let rows = (1..9000)
        .map(|i| format!("const row{i} = {i};\n"))
        .collect::<String>();
    let guide = "# Run\n\n```sh\nnpm test # @Codex\n```\nDone\n";
    let (_dir, mut app, ctx) = opened(&[("rows.ts", &rows), ("guide", guide)])?;
    ctx.enable_accesskit();
    let out = go_to(&mut app, &ctx, 0, 7000);
    let ask = button_pos(&out, "Ask in Chat");
    // The caret ends up at the start of line 7002.
    select_down(&mut app, &ctx, 2);
    click(&mut app, &ctx, SIZE, ask);
    let first = "`rows.ts#L7000-L7001`\n```ts\nconst row7000 = 7000;\nconst row7001 = 7001;\n```\n";
    assert_eq!(draft(&app), first);
    send(&mut app, &ctx, typed("Why both?"));

    // The right button keeps the selection, in a file the code index skips.
    app.explorer.get_mut(&0).unwrap().docs[1].edit(|s| s.push_str("More\n"));
    go_to(&mut app, &ctx, 1, 3);
    select_down(&mut app, &ctx, 3);
    let out = render(&mut app, &ctx, SIZE, ctx.input(|i| i.time) + 0.1);
    let at = line_at(&out, "Done");
    let out = click_with(&mut app, &ctx, SIZE, at, egui::PointerButton::Secondary);
    assert!(!shows(&out, "Find definition"));
    click(&mut app, &ctx, SIZE, label_pos(&out, "Add to chat"));
    let second = "`guide#L3-L5` (unsaved edits, the saved file differs)\n````\n```sh\nnpm test # @Codex\n```\n````\n";
    assert_eq!(draft(&app), format!("{first}Why both?\n\n{second}"));

    let links = crate::locations::find(draft(&app), None);
    let lines = links.iter().map(|l| l.line).collect::<Vec<_>>();
    assert_eq!(lines, [7000, 3]);
    for (link, doc) in links.iter().zip(&app.explorer[&0].docs) {
        assert_eq!(app.session_file(link.path.clone())?, doc.path);
    }
    // Quoted code never brings the other provider into the chat.
    let s = app.desk.session();
    assert!(s.chat_draft(&s.order).peer.is_none());
    assert!(s.queue.is_empty() && app.jobs.is_empty());

    // Nothing is highlighted any more, so the button means the file again.
    app.desk.session_mut().draft = Draft::default();
    let out = send(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, SIZE, button_pos(&out, "Ask in Chat"));
    assert_eq!(draft(&app), "`guide` ");
    Ok(())
}

#[test]
fn a_very_long_selection_leaves_only_its_lines() -> Result<()> {
    let text = format!("{}\nlast\n", "x".repeat(20_000));
    let (_dir, mut app, ctx) = opened(&[("a b.min.js", &text)])?;
    ctx.enable_accesskit();
    go_to(&mut app, &ctx, 0, 1);
    let out = send(&mut app, &ctx, vec![key_with(Key::A, true, command())]);
    click(&mut app, &ctx, SIZE, button_pos(&out, "Ask in Chat"));
    assert_eq!(draft(&app), "`a b.min.js#L1-L2`\n");
    Ok(())
}

#[test]
fn unusual_names_still_link_to_the_selected_line() -> Result<()> {
    let names = ["shop/[id].ts", "example.com/src/cart.ts", "old/shop/a.ts"];
    let (_dir, mut app, ctx) = opened(&names.map(|name| (name, "one\ntwo\n")))?;
    ctx.enable_accesskit();
    let base = app.desk.session().folders[0].clone();
    app.desk.session_mut().folders = ["shop", "example.com", "old/shop"]
        .map(|name| base.join(name))
        .into();
    std::fs::write(base.join("shop/a.ts"), "")?;
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    for (n, name) in names.iter().enumerate() {
        app.desk.session_mut().draft = Draft::default();
        go_to(&mut app, &ctx, n, 2);
        select_down(&mut app, &ctx, 1);
        let out = render(&mut app, &ctx, SIZE, ctx.input(|i| i.time) + 0.1);
        click(&mut app, &ctx, SIZE, button_pos(&out, "Ask in Chat"));
        let link = crate::locations::find(draft(&app), None).remove(0);
        let opened = app.session_file(link.path)?;
        assert_eq!((opened, link.line), (base.join(name), 2));
    }
    Ok(())
}

// One frame while files are dragged over the window, or as they are dropped.
pub(super) fn files(
    app: &mut App,
    ctx: &Context,
    size: [u32; 2],
    paths: &[PathBuf],
    drop: bool,
) -> egui::FullOutput {
    let size = egui::vec2(size[0] as f32, size[1] as f32);
    let mut input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        time: Some(ctx.input(|i| i.time) + 0.1),
        ..Default::default()
    };
    for path in paths.iter().cloned().map(Some) {
        if drop {
            input.dropped_files.push(egui::DroppedFile {
                path,
                ..Default::default()
            });
        } else {
            input.hovered_files.push(egui::HoveredFile {
                path,
                ..Default::default()
            });
        }
    }
    ctx.run(input, |ctx| app.render(ctx))
}

const DROP: &str = "Drop to add to this message";

#[test]
fn dropped_files_join_the_draft_as_from_the_paperclip() -> Result<()> {
    let (dir, mut app, ctx) = opened(&[("shop/src/cart.rs", ""), ("shop/plan.csv", "a,b")])?;
    let base = model::normalise(dir.path())?;
    app.desk.session_mut().folders = vec![base.join("shop")];
    app.desk.session_mut().draft.text = "Compare".into();
    let picture = base.join("shot.png");
    image::RgbaImage::new(4, 4).save(&picture)?;
    std::fs::write(base.join("report.pdf"), "")?;
    std::fs::write(base.join("secret.txt"), "")?;
    let paths = [
        "shop/src",
        "secret.txt",
        "shot.png",
        "shop/src/cart.rs",
        "report.pdf",
        "shop/plan.csv",
    ]
    .map(|name| base.join(name));

    chat::focus_at(&ctx, 0, 0);
    send(&mut app, &ctx, vec![]);
    app.hide_chat = true;
    let t = ctx.input(|i| i.time);
    assert!(!shows(&render(&mut app, &ctx, SIZE, t + 0.1), DROP));
    files(&mut app, &ctx, SIZE, &paths, true);
    wait_while(&mut app, &ctx, |app| app.paint.busy());
    let folder = Path::new("src").display();
    let file = Path::new("src").join("cart.rs");
    let report = base.join("report.pdf");
    let text = format!(
        "Compare `{folder}/` `{}` `{}` `plan.csv` ",
        file.display(),
        report.display()
    );
    assert_eq!(draft(&app), text);
    let s = app.desk.session();
    assert_eq!(s.draft.documents(), [report, base.join("shop/plan.csv")]);
    assert_eq!(s.draft.images.len(), 1);
    assert_eq!(app.notice, "Choose a file inside the working folders");
    // The chat is back, with the caret after what was added.
    send(&mut app, &ctx, typed("now"));
    assert_eq!(draft(&app), format!("{text}now"));

    app.desk.session_mut().draft.images = vec!["old.png".into(); 7];
    files(&mut app, &ctx, SIZE, &[picture.clone(), picture], true);
    assert_eq!(app.notice, "Maximum of eight images per prompt.");
    wait_while(&mut app, &ctx, |app| app.paint.busy());
    assert_eq!(app.desk.session().draft.images.len(), 8);
    assert!(app.desk.session().queue.is_empty() && app.jobs.is_empty());
    Ok(())
}

#[test]
fn a_drop_stays_out_of_dialogs_the_viewer_and_a_queued_prompt() -> Result<()> {
    let (dir, mut app, ctx) = opened(&[("cart.rs", "")])?;
    let path = [model::normalise(dir.path())?.join("cart.rs")];
    let refused = |app: &mut App, what: &str| {
        assert!(!shows(&files(app, &ctx, SIZE, &path, false), DROP));
        files(app, &ctx, SIZE, &path, true);
        assert_eq!(app.desk.session().draft, Draft::default(), "{what}");
    };
    app.dialog = Dialog::Help;
    refused(&mut app, "dialog");
    app.dialog = Dialog::None;
    let image = path[0].with_file_name("image.png");
    image::RgbaImage::new(4, 4).save(&image)?;
    app.preview(&ctx, image, None);
    refused(&mut app, "viewer");
    app.paint.editor = None;
    let s = app.desk.session_mut();
    let order = s.order.clone();
    let waiting = Draft {
        text: "Waiting".into(),
        ..Default::default()
    };
    s.queue.push_back(Pending {
        order,
        draft: waiting.clone(),
    });
    s.staged = true;
    let out = send(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, SIZE, label_pos(&out, "Waiting"));
    refused(&mut app, "queued prompt");
    assert_eq!(app.desk.session().queue[0].draft, waiting);
    let out = send(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, SIZE, label_pos(&out, "Cancel"));

    label_pos(&files(&mut app, &ctx, SIZE, &path, false), DROP);
    files(&mut app, &ctx, SIZE, &path, true);
    assert_eq!(draft(&app), "`cart.rs` ");
    assert!(!shows(&send(&mut app, &ctx, vec![]), DROP));
    Ok(())
}

#[test]
fn arrows_bring_back_earlier_prompts_until_one_is_edited() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let s = app.desk.session_mut();
    for body in [
        "Oldest",
        "/compact",
        "Two\nlines",
        "",
        "Two\nlines",
        "See this",
    ] {
        let answer = Entry::output("Claude", "Answer");
        s.history.extend([asked("You · Claude", body), answer]);
    }
    s.history[10].files = vec!["shot.png".into()];
    app.focus_prompt = true;
    render(&mut app, &ctx, SIZE, 0.);
    let press = |app: &mut App, k| send(app, &ctx, vec![key(k)]);
    let note = "Attachments not included";
    let (up, down) = (Key::ArrowUp, Key::ArrowDown);
    for (k, body) in [
        (up, "See this"),
        (up, "Two\nlines"),
        (up, "/compact"),
        (up, "Oldest"),
        (up, "Oldest"),
        (down, "/compact"),
        (down, "Two\nlines"),
        (down, "See this"),
        (down, ""),
        (down, ""),
        (up, "See this"),
        (up, "Two\nlines"),
    ] {
        let out = press(&mut app, k);
        assert_eq!(draft(&app), body);
        assert_eq!(shows(&out, note), body == "See this");
        assert!(
            !shows(&out, "Compact context"),
            "a menu would take the arrows"
        );
    }
    assert!(app.desk.session().draft.images.is_empty());
    // Selecting text is not a step, and an edited prompt is a draft like any other.
    let select = key_with(up, true, egui::Modifiers::SHIFT);
    send(&mut app, &ctx, vec![select, key(Key::ArrowRight)]);
    assert_eq!(draft(&app), "Two\nlines");
    send(&mut app, &ctx, typed("!"));
    press(&mut app, up);
    send(&mut app, &ctx, typed("?"));
    assert_eq!(draft(&app), "Two?\nlines!");

    // The arrows still belong to an open menu, and Alt+Up to a waiting prompt.
    app.desk.session_mut().draft.text.clear();
    send(&mut app, &ctx, typed("/com"));
    assert!(shows(&press(&mut app, up), "Compact context"));
    assert_eq!(draft(&app), "/com");
    let s = app.desk.session_mut();
    s.draft.text.clear();
    s.queue.push_back(Pending {
        order: s.order.clone(),
        draft: Draft {
            text: "Waiting".into(),
            ..Default::default()
        },
    });
    s.staged = true;
    render(&mut app, &ctx, SIZE, ctx.input(|i| i.time) + 0.1);
    let edit = vec![key_with(up, true, egui::Modifiers::ALT)];
    let out = send(&mut app, &ctx, edit);
    assert!(mentions(&out, "Editing queued prompt"));
    assert!(draft(&app).is_empty() && app.jobs.is_empty());
    Ok(())
}

#[test]
fn recalling_a_shared_prompt_selects_its_first_provider_and_their_settings() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    let prompt = "@Codex check this with @Claude";
    let s = app.desk.session_mut();
    s.order.route = Route::Single(Provider::Claude);
    s.history.push(asked("You · Codex", prompt));
    app.focus_prompt = true;
    settled(&mut app, &ctx, SIZE, 0.);
    let out = send(&mut app, &ctx, vec![key(Key::ArrowUp)]);
    let s = app.desk.session();
    assert_eq!(s.draft.text, prompt);
    assert_eq!(s.order.primary(), Provider::Codex);
    assert!(mentions(&out, "Codex + Claude"));
    let order = app.desk.chat_order(s);
    let pending = s.chat_draft(&order);
    assert_eq!(order.primary(), Provider::Codex);
    assert_eq!(pending.peer.map(|(p, _)| p), Some(Provider::Claude));
    send(&mut app, &ctx, vec![key(Key::ArrowDown)]);
    assert_eq!(draft(&app), "");
    assert_eq!(app.desk.session().order.primary(), Provider::Claude);
    Ok(())
}

#[test]
fn stop_in_the_same_frame_as_queue_keeps_the_draft() -> Result<()> {
    for stop_now in [false, true] {
        let (dir, mut app, ctx) = app()?;
        let info = &mut app.setup.info[Provider::Claude as usize];
        info.exe = dir.path().join("unused");
        info.signed_in = true;
        let s = app.desk.session_mut();
        s.folders = vec![dir.path().to_owned()];
        s.draft.text = "Review this later".into();
        s.order.route = Route::Single(Provider::Claude);
        running(&mut app, &ctx, Provider::Claude, working(), 5);
        ctx.enable_accesskit();
        app.focus_prompt = true;
        let out = settled(&mut app, &ctx, SIZE, 0.);
        let stop = button_pos(&out, "Stop Claude and its agents in this session");
        let mut events = vec![key_with(Key::Enter, true, egui::Modifiers::CTRL)];
        if stop_now {
            events.extend([
                egui::Event::PointerMoved(stop),
                primary(stop, true),
                primary(stop, false),
            ]);
        }
        send(&mut app, &ctx, events);
        assert_eq!(app.jobs[&0].stopping(), stop_now);
        if stop_now {
            assert_eq!(draft(&app), "Review this later");
            assert!(app.desk.session().queue.is_empty());
        } else {
            assert!(draft(&app).is_empty(), "{}", app.notice);
            assert_eq!(app.desk.session().queue[0].draft.text, "Review this later");
        }
    }
    Ok(())
}

#[test]
fn what_is_typed_right_before_a_click_on_send_goes_along() -> Result<()> {
    for typed in [
        egui::Event::Text(" old".into()),
        egui::Event::Paste(" old".into()),
    ] {
        let (dir, mut app, ctx) = app()?;
        let info = &mut app.setup.info[Provider::Claude as usize];
        info.exe = dir.path().join("unused");
        info.signed_in = true;
        let s = app.desk.session_mut();
        s.folders = vec![dir.path().to_owned()];
        s.draft.text = "Delete the folder".into();
        s.order.route = Route::Single(Provider::Claude);
        ctx.enable_accesskit();
        app.focus_prompt = true;
        let out = settled(&mut app, &ctx, SIZE, 0.);
        let to = button_pos(&out, "Send");
        let click = [
            egui::Event::PointerMoved(to),
            primary(to, true),
            primary(to, false),
        ];
        // The pointer goes on while the slow frame is drawn that hears the text.
        let time = ctx.input(|i| i.time) + 0.2;
        let text = [vec![typed], click.into()].concat();
        frame(&mut app, &ctx, SIZE, time, text);
        frame(
            &mut app,
            &ctx,
            SIZE,
            time + 0.1,
            hover(to - egui::vec2(10., 60.)),
        );
        send(&mut app, &ctx, vec![]);
        assert!(draft(&app).is_empty(), "{}", app.notice);
        assert_eq!(app.desk.session().history[0].body, "Delete the folder old");
    }
    Ok(())
}

/// A slow frame can end between the press and the end of a drag, or before its last moves.
#[test]
fn a_drag_right_after_typing_selects_the_same_text() -> Result<()> {
    for early in [None, Some(20.)] {
        let (_dir, mut app, ctx) = find::opened(&[("a.txt", "alpha beta gamma")])?;
        app.focus_prompt = true;
        let mut out = Default::default();
        for _ in 0..4 {
            out = find::send(&mut app, &ctx, vec![]);
        }
        let from = label_pos(&out, "alpha beta gamma");
        let to = from + egui::vec2(45., 0.);
        let mut frames = vec![[typed("b"), hover(from), vec![primary(from, true)]].concat()];
        // The press waits for one frame.
        frames.extend(early.map(|_| vec![]));
        frames.extend(early.map(|by| hover(from + egui::vec2(by, 0.))));
        frames.extend([
            [hover(to), vec![primary(to, false)]].concat(),
            vec![],
            vec![],
            typed("X"),
            vec![],
        ]);
        for events in frames {
            let time = ctx.input(|i| i.time) + 0.2;
            frame(&mut app, &ctx, SIZE, time, events);
        }
        assert_eq!(draft(&app), "b");
        let text = app.explorer[&0].docs[0].text();
        assert_eq!(text, "alpha beXma", "{early:?}");
    }
    Ok(())
}

/// Shift goes up, or down, before the slow frame that hears Enter begins.
#[test]
fn enter_knows_itself_whether_shift_was_down() -> Result<()> {
    let shift = egui::Modifiers::SHIFT;
    for (held, now) in [(shift, Default::default()), (Default::default(), shift)] {
        let (dir, mut app, ctx) = app()?;
        let info = &mut app.setup.info[Provider::Claude as usize];
        info.exe = dir.path().join("unused");
        info.signed_in = true;
        let s = app.desk.session_mut();
        s.folders = vec![dir.path().to_owned()];
        s.order.route = Route::Single(Provider::Claude);
        app.focus_prompt = true;
        settled(&mut app, &ctx, SIZE, 0.);
        let line = [typed("one"), vec![key_with(Key::Enter, true, held)]].concat();
        let time = ctx.input(|i| i.time) + 0.2;
        frame_at_scale(&mut app, &ctx, SIZE, time, line, 1., now);
        send(&mut app, &ctx, typed("two"));
        if held.shift {
            assert_eq!(draft(&app), "one\ntwo");
        } else {
            assert_eq!(app.desk.session().history[0].body, "one", "{}", app.notice);
        }
    }
    Ok(())
}

#[test]
fn stepping_past_a_prompt_for_the_other_provider_keeps_this_one() -> Result<()> {
    let (_dir, mut app, ctx) = app()?;
    app.desk.session_mut().history = ["@Codex check the tests", "Newest"]
        .map(|body| asked("You · Claude", body))
        .into();
    app.focus_prompt = true;
    settled(&mut app, &ctx, SIZE, 0.);
    let mut press = |k, body: &str, p| {
        send(&mut app, &ctx, vec![key(k)]);
        assert_eq!(draft(&app), body);
        let route = &mut app.desk.session_mut().order.route;
        assert_eq!(route.provider(), p, "{body}");
        // Choosing a provider in between is no part of the steps.
        if (k, body) == (Key::ArrowDown, "Newest") {
            *route = Route::Single(Provider::Codex);
        }
    };
    press(Key::ArrowUp, "Newest", Provider::Claude);
    press(Key::ArrowUp, "@Codex check the tests", Provider::Codex);
    press(Key::ArrowDown, "Newest", Provider::Claude);
    press(Key::ArrowDown, "", Provider::Codex);
    Ok(())
}

// A chat and a file for the offscreen previews, with long names and lines.
pub(super) const QUOTE: &str = "`checkout-with-regional-shipping-rates.ts#L9-L10`
```ts
  const net = cart.subtotal - cart.discount;
  return net >= FREE_FROM ? 0 : shippingRates[region].standard + surcharges[region];
```
Should this include tax?";

pub(super) fn scene(app: &mut App, dir: &Path) -> Result<PathBuf> {
    let root = model::normalise(dir)?.join("Storefront");
    std::fs::create_dir(&root)?;
    let file = root.join("checkout-with-regional-shipping-rates.ts");
    let row = "export function shipping(cart: Cart, region: Region) {
  const net = cart.subtotal - cart.discount;
  return net >= FREE_FROM ? 0 : shippingRates[region].standard + surcharges[region];
}

";
    std::fs::write(
        &file,
        format!("const FREE_FROM = 5_000;\n\n{}", row.repeat(8)),
    )?;
    let picture = root.join("cart.png");
    image::RgbaImage::from_pixel(120, 80, image::Rgba([86, 120, 104, 255])).save(&picture)?;
    let mut ask = asked(
        "You · Claude",
        "Why does this cart in the screenshot still pay for shipping? It should be free from €50, also after a coupon.",
    );
    ask.files = vec![picture];
    let answer = "Checkout used the subtotal before the coupon.";
    app.sidebar = false;
    let s = app.desk.session_mut();
    s.folders = vec![root.clone()];
    s.history = vec![ask, Entry::output("Claude", answer)];
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.docs.push(Document::open(file.clone(), &[root])?);
    ex.active = Some(0);
    Ok(file)
}
