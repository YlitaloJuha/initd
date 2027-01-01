//! Find in the open file, driven with keys and clicks in the whole window.
use super::*;

const SIZE: [u32; 2] = [1240, 800];

pub(super) fn opened(files: &[(&str, &str)]) -> Result<(tempfile::TempDir, App, Context)> {
    let (dir, mut app, ctx) = app()?;
    let root = model::normalise(dir.path())?;
    app.sidebar = false;
    app.desk.session_mut().folders = vec![root.clone()];
    let ex = app.explorer.get_mut(&0).unwrap();
    for (name, text) in files {
        std::fs::create_dir_all(root.join(name).parent().unwrap())?;
        std::fs::write(root.join(name), text)?;
        let doc = Document::open(root.join(name), std::slice::from_ref(&root))?;
        ex.docs.push(doc);
    }
    ex.active = Some(0);
    settled(&mut app, &ctx, SIZE, 0.);
    Ok((dir, app, ctx))
}

// Long enough for the bar to answer and a scroll to finish.
pub(super) fn send(app: &mut App, ctx: &Context, events: Vec<egui::Event>) -> egui::FullOutput {
    let t = ctx.input(|i| i.time);
    let modifiers = events.iter().find_map(|e| match e {
        egui::Event::Key { modifiers, .. } => Some(*modifiers),
        _ => None,
    });
    let modifiers = modifiers.unwrap_or_default();
    frame_at_scale(app, ctx, SIZE, t + 0.1, events, 1., modifiers);
    for i in 2..8 {
        render(app, ctx, SIZE, t + 0.1 * f64::from(i));
    }
    render(app, ctx, SIZE, t + 0.9)
}

fn find(app: &mut App, ctx: &Context) -> egui::FullOutput {
    let events = [true, false].map(|down| key_with(Key::F, down, command()));
    send(app, ctx, events.into())
}

// The text under the mark of the current match, as far as it is on screen.
fn marked(out: &egui::FullOutput) -> String {
    let parts = out.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.override_text_color == Some(colors().on_accent) => {
            let at = |p: egui::Pos2| t.galley.cursor_from_pos(p - t.pos).index;
            let start = at(s.clip_rect.left_center());
            let len = at(s.clip_rect.right_center()) - start;
            Some(t.galley.text().chars().skip(start).take(len))
        }
        _ => None,
    });
    parts.flatten().collect()
}

fn quiet(out: &egui::FullOutput) -> usize {
    let ink = mix(colors().canvas, colors().accent, 0.16);
    let shapes = out.shapes.iter().flat_map(|s| match &s.shape {
        egui::Shape::Vec(shapes) => shapes.as_slice(),
        shape => std::slice::from_ref(shape),
    });
    shapes
        .filter(|s| matches!(s, egui::Shape::Rect(r) if r.fill == ink))
        .count()
}

fn text(app: &App) -> &str {
    let ex = &app.explorer[&0];
    ex.docs[ex.active.unwrap()].text()
}

#[test]
fn find_goes_through_a_long_file_from_the_caret_and_hands_it_back() -> Result<()> {
    let source = (1..9000)
        .map(|i| match i {
            40 => "Needle one\n".to_owned(),
            4500 => "the NEEDLE two\n".into(),
            8990 => "a needle three\n".into(),
            _ => format!("const row{i} = {i};\n"),
        })
        .collect::<String>();
    let (_dir, mut app, ctx) = opened(&[("rows.ts", &source)])?;
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.jump = Some(crate::locations::Location {
        path: ex.docs[0].path.clone(),
        line: 4400,
        column: 1,
    });
    send(&mut app, &ctx, vec![]);
    // The key works from the message box as well.
    app.focus_prompt = true;
    send(&mut app, &ctx, vec![]);
    label_pos(&find(&mut app, &ctx), "Find in file");
    let out = send(&mut app, &ctx, typed("needle"));
    label_pos(&out, "2 / 3");
    label_pos(&out, "4500");
    assert_eq!(marked(&out), "NEEDLE");
    for (modifiers, count, line, word) in [
        (egui::Modifiers::NONE, "3 / 3", "8990", "needle"),
        (egui::Modifiers::NONE, "1 / 3", "40", "Needle"),
        (egui::Modifiers::SHIFT, "3 / 3", "8990", "needle"),
    ] {
        let out = send(&mut app, &ctx, vec![key_with(Key::Enter, true, modifiers)]);
        label_pos(&out, count);
        label_pos(&out, line);
        assert_eq!(marked(&out), word);
    }
    assert!(!app.explorer[&0].docs[0].dirty() && app.desk.session().draft.text.is_empty());
    let out = send(&mut app, &ctx, typed("less"));
    label_pos(&out, "No results");
    let out = send(&mut app, &ctx, vec![key(Key::Escape)]);
    assert!(!shows(&out, "No results") && marked(&out).is_empty());
    assert_eq!(text(&app), source);
    send(&mut app, &ctx, typed("one "));
    assert_eq!(text(&app), source.replace("a needle", "a one needle"));
    Ok(())
}

#[test]
fn find_waits_behind_dialogs_and_menus_and_opens_from_the_palette() -> Result<()> {
    let (dir, mut app, ctx) = opened(&[("a.txt", "one two one")])?;
    let closed = |out: &egui::FullOutput| !shows(out, "Find in file");
    let held = frame_at_scale(&mut app, &ctx, SIZE, 1., vec![], 1., command());
    label_pos(&held, "F");
    app.dialog = Dialog::About;
    assert!(closed(&find(&mut app, &ctx)));
    app.dialog = Dialog::None;
    egui::Popup::open_id(&ctx, egui::Id::new("composer models"));
    assert!(closed(&find(&mut app, &ctx)));
    egui::Popup::close_all(&ctx);
    let image = dir.path().join("image.png");
    image::RgbImage::new(30, 20).save(&image)?;
    app.preview(&ctx, image.clone(), None);
    loaded(&mut app, &ctx, &image, true)?;
    assert!(closed(&find(&mut app, &ctx)));
    app.paint.editor = None;
    // A hidden file leaves the key to the chat.
    app.hide_editor = true;
    let out = find(&mut app, &ctx);
    label_pos(&out, "Find in this chat");
    assert!(closed(&out));
    send(&mut app, &ctx, vec![key(Key::Escape)]);

    // Search shows the key beside the find that it opens now.
    for (hidden, name) in [(false, "Find in file"), (true, "Find in this chat")] {
        app.hide_editor = hidden;
        app.open_palette();
        send(&mut app, &ctx, vec![]);
        let out = send(&mut app, &ctx, typed("find in"));
        let [key, row] = [&*shortcut("F"), name].map(|text| label_pos(&out, text));
        assert!((key.y - row.y).abs() < 5., "{key} {row}");
    }
    label_pos(&send(&mut app, &ctx, vec![key(Key::Enter)]), "Find in file");
    label_pos(&send(&mut app, &ctx, typed("one")), "1 / 2");
    // Without a file only the chat is left.
    app.explorer.get_mut(&0).unwrap().active = None;
    app.open_palette();
    send(&mut app, &ctx, vec![]);
    let out = send(&mut app, &ctx, typed("find in"));
    label_pos(&out, "Find in this chat");
    assert!(closed(&out));
    Ok(())
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn a_focused_terminal_keeps_the_find_key() -> Result<()> {
    let (_dir, mut app, ctx) = opened(&[("a.txt", "one two one")])?;
    app.hide_chat = true;
    app.dock.failed_terminal();
    let out = send(&mut app, &ctx, vec![]);
    let shell = label_pos(&out, "$") + egui::vec2(60., 60.);
    click(&mut app, &ctx, SIZE, shell);
    // A paste that waits for an answer leaves the shell focused.
    send(&mut app, &ctx, vec![egui::Event::Paste("a\nb".into())]);
    let out = find(&mut app, &ctx);
    assert!(!shows(&out, "Find in file"));
    click(&mut app, &ctx, SIZE, label_pos(&out, "Cancel"));
    // The second press comes from the terminal's own bar.
    for _ in 0..2 {
        let out = find(&mut app, &ctx);
        label_pos(&out, "Find in terminal");
        assert!(!shows(&out, "Find in file"));
    }
    click(&mut app, &ctx, SIZE, label_pos(&out, "one two one"));
    let out = find(&mut app, &ctx);
    label_pos(&out, "Find in file");
    label_pos(&out, "Find in terminal");
    // Notes have no search, so the key still goes to the file.
    app.explorer.get_mut(&0).unwrap().find = None;
    app.dock.launch(dock::Launch::Notes);
    let out = send(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, SIZE, label_pos(&out, "Write a note…"));
    label_pos(&find(&mut app, &ctx), "Find in file");
    Ok(())
}

#[test]
fn preview_turns_to_source_only_for_a_match_and_write_stays() -> Result<()> {
    let source = "# Rates\n\nSee [the table](https://example.invalid/rates) first.";
    let (_dir, mut app, ctx) = opened(&[("Guide.md", source)])?;
    let out = find(&mut app, &ctx);
    label_pos(&out, "Find in file");
    assert!(!shows(&out, source));
    let out = send(&mut app, &ctx, typed("zones"));
    label_pos(&out, "No results");
    assert!(!shows(&out, source));
    send(&mut app, &ctx, vec![key_with(Key::A, true, command())]);
    let out = send(&mut app, &ctx, typed("rates"));
    label_pos(&out, "1 / 2");
    assert!(shows(&out, source));
    assert_eq!(marked(&out), "Rates");
    click(&mut app, &ctx, SIZE, label_pos(&out, "Write"));
    find(&mut app, &ctx);
    // Write folds the address away until it holds the current match.
    let out = send(&mut app, &ctx, vec![key(Key::Enter)]);
    label_pos(&out, "2 / 2");
    label_pos(&out, "H1");
    assert_eq!(marked(&out), "rates");
    assert!(!app.explorer[&0].docs[0].dirty());
    // A selection that Preview does not show is not a query.
    send(&mut app, &ctx, vec![key(Key::Escape)]);
    let right = key_with(Key::ArrowRight, true, egui::Modifiers::SHIFT);
    send(&mut app, &ctx, vec![right]);
    click(&mut app, &ctx, SIZE, label_pos(&out, "Preview"));
    let out = find(&mut app, &ctx);
    label_pos(&out, "Find in file");
    assert!(!shows(&out, source));
    Ok(())
}

#[test]
fn a_selection_that_starts_at_a_match_unfolds_every_line_in_write() -> Result<()> {
    let (_dir, mut app, ctx) = opened(&[("Guide.md", "Rates\n**bold**\nlast")])?;
    let out = send(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, SIZE, label_pos(&out, "Write"));
    find(&mut app, &ctx);
    let out = send(&mut app, &ctx, typed("rates"));
    let line = texts(&out).find(|t| t.galley.text().starts_with("Rates\n"));
    let start = line.context("editor text")?.pos + egui::vec2(0., 8.);
    click(&mut app, &ctx, SIZE, start);
    let out = send(&mut app, &ctx, vec![]);
    assert!(!mentions(&out, "**bold**"));
    let down = key_with(Key::ArrowDown, true, egui::Modifiers::SHIFT);
    let out = send(&mut app, &ctx, vec![down.clone(), down]);
    label_pos(&out, "1 / 1");
    assert!(mentions(&out, "**bold**"));
    Ok(())
}

#[test]
fn the_rest_of_a_match_on_the_next_page_is_not_the_current_one() -> Result<()> {
    // A long line without breaks is cut wherever the page ends.
    let source = format!("{}needle{}", "x".repeat(32 * 1024 - 3), "y".repeat(70_000));
    let (_dir, mut app, ctx) = opened(&[("app.min.js", &source)])?;
    find(&mut app, &ctx);
    let out = send(&mut app, &ctx, typed("needle"));
    label_pos(&out, "1 / 1");
    assert_eq!(marked(&out), "nee");
    let out = click(&mut app, &ctx, SIZE, label_pos(&out, "Next"));
    label_pos(&out, "1 found");
    assert_eq!((marked(&out).as_str(), quiet(&out)), ("", 1));
    Ok(())
}

#[test]
fn a_match_stays_in_view_beside_a_synchronized_preview() -> Result<()> {
    let source = (1..80)
        .map(|i| {
            format!(
                "Chapter {i}\n\n{}",
                ["", "needle\n\n"][usize::from(i % 30 == 0)]
            )
        })
        .collect::<String>();
    let (_dir, mut app, ctx) = opened(&[("Guide.md", &source)])?;
    app.hide_chat = true;
    let out = send(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, SIZE, label_pos(&out, "Split"));
    find(&mut app, &ctx);
    assert_eq!(marked(&send(&mut app, &ctx, typed("needle"))), "needle");
    send(&mut app, &ctx, hover(egui::pos2(900., 500.)));
    let out = send(&mut app, &ctx, vec![key(Key::Enter)]);
    label_pos(&out, "2 / 2");
    assert_eq!(marked(&out), "needle");
    Ok(())
}

#[test]
fn edits_update_the_matches_and_the_query_follows_to_another_file() -> Result<()> {
    let (_dir, mut app, ctx) = opened(&[("a.txt", "two one"), ("b.txt", "none\n\none")])?;
    // Closing without a match leaves the caret where the reader is.
    find(&mut app, &ctx);
    send(&mut app, &ctx, vec![key(Key::Escape)]);
    send(&mut app, &ctx, typed("one "));
    assert_eq!(text(&app), "one two one");
    find(&mut app, &ctx);
    let out = send(&mut app, &ctx, typed("one"));
    label_pos(&out, "2 / 2");
    assert_eq!((marked(&out).as_str(), quiet(&out)), ("one", 1));
    let line = texts(&out)
        .find(|t| t.galley.text() == "one two one")
        .context("editor text")?;
    let end = line.pos + line.galley.rect.right_center().to_vec2();
    click(&mut app, &ctx, SIZE, end);
    label_pos(&send(&mut app, &ctx, typed(" one")), "3 found");
    label_pos(&send(&mut app, &ctx, typed("s")), "3 found");
    assert_eq!(text(&app), "one two one ones");
    // Escape in the text closes the bar too and leaves the caret alone.
    let out = send(&mut app, &ctx, vec![key(Key::Escape)]);
    assert!(!shows(&out, "3 found"));
    send(&mut app, &ctx, typed("!"));
    assert_eq!(text(&app), "one two one ones!");

    find(&mut app, &ctx);
    send(&mut app, &ctx, typed("one"));
    let out = click(&mut app, &ctx, SIZE, label_pos(&out, "b.txt"));
    label_pos(&out, "2 found");
    assert_eq!(app.explorer[&0].line, (1, 1));
    let out = send(&mut app, &ctx, vec![]);
    let query = label_pos(&out, "one");
    click(&mut app, &ctx, SIZE, query);
    let out = send(&mut app, &ctx, vec![key(Key::Enter)]);
    label_pos(&out, "1 / 2");
    assert_eq!(app.explorer[&0].line, (1, 2));
    ctx.enable_accesskit();
    let out = send(&mut app, &ctx, vec![]);
    let out = click(&mut app, &ctx, SIZE, button_pos(&out, "Close file"));
    assert_eq!(app.explorer[&0].docs.len(), 1);
    assert!(!shows(&out, "Find in file") && marked(&out).is_empty());
    find(&mut app, &ctx);
    app.explorer.get_mut(&0).unwrap().forget_folders(|_| true);
    assert!(app.explorer[&0].find.is_none());
    Ok(())
}

#[test]
fn only_a_selection_that_shows_becomes_the_query() -> Result<()> {
    let table = "Rates\n\n| Zone | Rate |\n| --- | --- |\n| one | two |\n";
    let files = [("a.ts", "one two one"), ("b.txt", "one\r\none two\n")];
    let (_dir, mut app, ctx) = opened(&[files[0], files[1], ("Guide.md", table)])?;
    let select = |app: &mut App, line: &str, from: usize, keys: usize| {
        let out = send(app, &ctx, vec![]);
        let text = texts(&out)
            .find(|t| t.galley.text().contains(line))
            .unwrap();
        let at = text.galley.pos_from_cursor(egui::text::CCursor::new(from));
        click(app, &ctx, SIZE, at.center() + text.pos.to_vec2());
        let right = key_with(Key::ArrowRight, true, egui::Modifiers::SHIFT);
        send(app, &ctx, vec![right; keys]);
    };
    select(&mut app, files[0].1, 4, 3);
    let out = find(&mut app, &ctx);
    label_pos(&out, "1 / 1");
    assert_eq!(marked(&out), "two");
    // Files with both kinds of line ending keep the invisible CR.
    app.explorer.get_mut(&0).unwrap().active = Some(1);
    select(&mut app, files[1].1, 0, 4);
    label_pos(&find(&mut app, &ctx), "1 / 2");
    // The grid of a table covers the text.
    app.explorer.get_mut(&0).unwrap().find = None;
    app.explorer.get_mut(&0).unwrap().active = Some(2);
    let out = send(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, SIZE, label_pos(&out, "Write"));
    select(&mut app, "| one", table.find("Zone").unwrap(), 4);
    let out = send(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, SIZE, label_pos(&out, "Table"));
    let out = find(&mut app, &ctx);
    label_pos(&out, "Find in file");
    label_pos(&out, "+ Row");
    label_pos(&send(&mut app, &ctx, typed("zone")), "1 / 1");
    Ok(())
}

#[test]
fn letters_typed_in_the_frame_that_opens_the_bar_are_searched() -> Result<()> {
    let source = "one two one";
    let (_dir, mut app, ctx) = opened(&[("a.txt", source)])?;
    let out = send(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, SIZE, label_pos(&out, source));
    let mut events = vec![key_with(Key::F, true, command())];
    events.extend(typed("two"));
    label_pos(&send(&mut app, &ctx, events), "1 / 1");
    assert_eq!(text(&app), source);
    Ok(())
}

#[test]
fn a_selected_word_is_found_despite_letters_that_change_length() -> Result<()> {
    // İ takes one byte more in lowercase and ẞ one less.
    let (letters, far) = ("İ".repeat(9), "- ".repeat(900));
    let source = format!("{letters} Ähre\nẞẞẞẞ ähre, twenty letters in {far}İx");
    let (_dir, mut app, ctx) = opened(&[("a.txt", &source)])?;
    let ex = app.explorer.get_mut(&0).unwrap();
    ex.jump = Some(crate::locations::Location {
        path: ex.docs[0].path.clone(),
        line: 1,
        column: 11,
    });
    send(&mut app, &ctx, vec![]);
    let right = key_with(Key::ArrowRight, true, egui::Modifiers::SHIFT);
    send(&mut app, &ctx, vec![right.clone(); 4]);
    let out = find(&mut app, &ctx);
    label_pos(&out, "Ähre");
    label_pos(&out, "1 / 2");
    assert_eq!(marked(&out), "Ähre");
    let out = send(&mut app, &ctx, vec![key(Key::Enter)]);
    label_pos(&out, "2 / 2");
    assert_eq!(marked(&out), "ähre");
    // Typing replaces the query. The line is far wider than the editor.
    find(&mut app, &ctx);
    let out = send(&mut app, &ctx, typed("İX"));
    label_pos(&out, "1 / 1");
    assert_eq!(marked(&out), "İx");
    // Going back to the first screenful shows the line numbers again.
    find(&mut app, &ctx);
    let out = send(&mut app, &ctx, typed("letters"));
    assert_eq!(marked(&out), "letters");
    label_pos(&out, "2");
    // Lines selected together are not a query.
    send(&mut app, &ctx, vec![key(Key::Escape)]);
    send(
        &mut app,
        &ctx,
        vec![key_with(Key::ArrowUp, true, egui::Modifiers::SHIFT)],
    );
    label_pos(&find(&mut app, &ctx), "Find in file");
    assert_eq!(text(&app), source);
    Ok(())
}
