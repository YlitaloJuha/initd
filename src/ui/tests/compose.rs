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
fn line_at(out: &egui::FullOutput, line: &str) -> egui::Pos2 {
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
    let (_dir, mut app, ctx) = opened(&[("v1.2/a b.min.js", &text)])?;
    ctx.enable_accesskit();
    go_to(&mut app, &ctx, 0, 1);
    let out = send(&mut app, &ctx, vec![key_with(Key::A, true, command())]);
    click(&mut app, &ctx, SIZE, button_pos(&out, "Ask in Chat"));
    let name = Path::new("v1.2").join("a b.min.js");
    assert_eq!(draft(&app), format!("`./{}#L1-L2`\n", name.display()));
    let link = crate::locations::find(draft(&app), None).remove(0);
    let opened = app.session_file(link.path)?;
    assert_eq!(model::normalise(&opened)?, app.explorer[&0].docs[0].path);
    Ok(())
}

// One frame while files are dragged over the window, or as they are dropped.
fn files(app: &mut App, ctx: &Context, paths: &[PathBuf], drop: bool) -> egui::FullOutput {
    let mut input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(SIZE[0] as f32, SIZE[1] as f32),
        )),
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

    app.hide_chat = true;
    assert!(!shows(&render(&mut app, &ctx, SIZE, 2.), DROP));
    files(&mut app, &ctx, &paths, true);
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
    files(&mut app, &ctx, &[picture.clone(), picture], true);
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
        assert!(!shows(&files(app, &ctx, &path, false), DROP));
        files(app, &ctx, &path, true);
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

    label_pos(&files(&mut app, &ctx, &path, false), DROP);
    files(&mut app, &ctx, &path, true);
    assert_eq!(draft(&app), "`cart.rs` ");
    assert!(!shows(&send(&mut app, &ctx, vec![]), DROP));
    Ok(())
}
