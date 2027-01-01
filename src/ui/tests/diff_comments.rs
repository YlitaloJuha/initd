//! Comments on lines of a diff, from the mouse and from the keyboard.
use super::commit_files::{now, place, press};
use super::commits::{SIZE, changes, wait_for};
use super::*;
use crate::review::{Comment, Place};
use crate::workspace::fixture_git;
use egui::{Modifiers, Pos2};
use std::fs;

const CART: &str = "+export const currency = 'EUR';";

/// The project of `changes` with the diff of `src/cart.ts` on the screen.
pub(super) fn cart() -> Result<(tempfile::TempDir, PathBuf, App, Context)> {
    let (dir, shop, mut app, ctx) = changes()?;
    for (key, value) in [
        ("user.name", "Mira Chen"),
        ("user.email", "mira@example.invalid"),
        ("commit.gpgSign", "false"),
    ] {
        fixture_git(&shop, &["config", key, value])?;
    }
    ctx.enable_accesskit();
    app.review_file(&shop.join("src/cart.ts"));
    wait_for(&mut app, &ctx, CART);
    Ok((dir, shop, app, ctx))
}

fn labels(out: &egui::FullOutput) -> Vec<String> {
    let tree = out.platform_output.accesskit_update.as_ref().unwrap();
    let labels = tree.nodes.iter().filter_map(|(_, node)| node.label());
    labels.map(Into::into).collect()
}

/// The same with a new file of so many lines.
fn list(count: usize) -> Result<(tempfile::TempDir, App, Context)> {
    let (dir, shop, mut app, ctx) = cart()?;
    let text: String = (0..count).map(|i| format!("// line {i}\n")).collect();
    fs::write(shop.join("price list.txt"), &text)?;
    press(&mut app, &ctx, SIZE, "price list.txt");
    wait_for(&mut app, &ctx, "+// line 3");
    Ok((dir, app, ctx))
}

/// The numbers beside the row with this text.
pub(super) fn beside(app: &mut App, ctx: &Context, text: &str) -> Pos2 {
    let out = now(app, ctx, SIZE);
    let tree = out.platform_output.accesskit_update.as_ref().unwrap();
    let lines = |name: &str| name.starts_with("Line");
    let mut nodes = tree.nodes.iter().map(|(_, node)| node);
    let node = nodes.find(|n| n.label().is_some_and(lines)).unwrap();
    let area = node.bounds().unwrap();
    egui::pos2(area.x1 as f32 - 8., label_pos(&out, text).y)
}

pub(super) fn send_events(
    app: &mut App,
    ctx: &Context,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    frame(app, ctx, SIZE, ctx.input(|i| i.time) + 0.1, events);
    now(app, ctx, SIZE)
}

pub(super) fn tap_key(
    app: &mut App,
    ctx: &Context,
    key: Key,
    modifiers: Modifiers,
) -> egui::FullOutput {
    let t = ctx.input(|i| i.time) + 0.1;
    let events = vec![key_with(key, true, modifiers)];
    frame_at_scale(app, ctx, SIZE, t, events, 1., modifiers);
    now(app, ctx, SIZE)
}

/// Writes a comment on the row with this text.
pub(super) fn comment(app: &mut App, ctx: &Context, row: &str, text: &str) {
    let at = beside(app, ctx, row);
    click(app, ctx, SIZE, at);
    now(app, ctx, SIZE);
    send_events(app, ctx, typed(text));
    tap_key(app, ctx, Key::Enter, Modifiers::NONE);
}

pub(super) fn comments(app: &App) -> &[Comment] {
    &app.desk.session().comments
}

fn texts_of(app: &App) -> Vec<&str> {
    comments(app).iter().map(|c| c.text.as_str()).collect()
}

fn write_lines(shop: &Path, count: usize) -> Result<String> {
    let text: String = (0..count).map(|i| format!("// line {i}\n")).collect();
    fs::write(shop.join("src/cart.ts"), &text)?;
    Ok(text)
}

pub(super) fn refresh(app: &mut App, ctx: &Context) {
    let i = app.desk.active;
    app.refresh(ctx, i);
    wait_while(app, ctx, |app| app.explorer[&i].loading);
    now(app, ctx, SIZE);
}

#[test]
fn a_comment_is_written_with_the_mouse_and_stays_until_it_is_deleted() -> Result<()> {
    let (_dir, _shop, mut app, ctx) = cart()?;
    // An empty box goes away by itself.
    let at = beside(&mut app, &ctx, CART);
    click(&mut app, &ctx, SIZE, at);
    let out = now(&mut app, &ctx, SIZE);
    assert!(labels(&out).contains(&"Comment on line 14".into()));
    assert_eq!(comments(&app).len(), 1);
    let out = tap_key(&mut app, &ctx, Key::Escape, Modifiers::NONE);
    assert!(comments(&app).is_empty() && app.dialog == Dialog::Review);
    assert!(!mentions(&out, "comment"));

    comment(&mut app, &ctx, CART, "Use the currency of the order.");
    let out = now(&mut app, &ctx, SIZE);
    label_pos(&out, "1 comment");
    label_pos(&out, "Use the currency of the order.");
    assert!(labels(&out).contains(&"src/cart.ts, 1 comment".into()));
    let c = &comments(&app)[0];
    assert_eq!(
        (&*c.quote, c.lines.new, c.lines.old),
        (CART, Some((14, 14)), None)
    );
    // The same line opens the same comment, with a new line in it.
    let at = beside(&mut app, &ctx, CART);
    click(&mut app, &ctx, SIZE, at);
    now(&mut app, &ctx, SIZE);
    tap_key(&mut app, &ctx, Key::Enter, Modifiers::SHIFT);
    send_events(&mut app, &ctx, typed("Not of the shop."));
    let both = "Use the currency of the order.\nNot of the shop.";
    assert_eq!(texts_of(&app), [both]);
    // Escape goes back to the lines and keeps the text. The next one closes the view.
    tap_key(&mut app, &ctx, Key::Escape, Modifiers::NONE);
    assert!(app.dialog == Dialog::Review);
    let out = tap_key(&mut app, &ctx, Key::Escape, Modifiers::NONE);
    assert!(app.dialog == Dialog::None);
    label_pos(&out, "1 comment not sent");

    // It is there after a restart, and the line above the message box leads to it.
    let mut app = restart(app)?;
    assert_eq!(texts_of(&app), [both]);
    now(&mut app, &ctx, SIZE);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    press(&mut app, &ctx, SIZE, "Show comments");
    wait_for(&mut app, &ctx, CART);
    now(&mut app, &ctx, SIZE);
    send_events(&mut app, &ctx, typed(" Please."));
    assert!(texts_of(&app)[0].ends_with("Not of the shop. Please."));
    let out = press(&mut app, &ctx, SIZE, "Delete the comment on line 14");
    assert!(comments(&app).is_empty() && !mentions(&out, "1 comment"));
    Ok(())
}

#[test]
fn several_lines_are_chosen_by_dragging_or_with_shift() -> Result<()> {
    let (_dir, mut app, ctx) = list(60)?;
    let from = beside(&mut app, &ctx, "+// line 3");
    let head = label_pos(&now(&mut app, &ctx, SIZE), "@@ -0,0 +1,60 @@");
    click(&mut app, &ctx, SIZE, egui::pos2(from.x, head.y));
    assert!(comments(&app).is_empty(), "headers take no comments");
    let to = beside(&mut app, &ctx, "+// line 6");
    let t = ctx.input(|i| i.time);
    let steps = [
        hover(from),
        vec![primary(from, true)],
        hover(from + egui::vec2(0., 20.)),
        // Past the numbers it still chooses lines.
        hover(to + egui::vec2(60., 0.)),
        vec![primary(to + egui::vec2(60., 0.), false)],
    ];
    for (n, events) in steps.into_iter().enumerate() {
        frame(&mut app, &ctx, SIZE, t + 0.1 * (n + 1) as f64, events);
    }
    let out = now(&mut app, &ctx, SIZE);
    assert!(labels(&out).contains(&"Comment on lines 4 to 7".into()));
    send_events(&mut app, &ctx, typed("Why four?"));

    comment(&mut app, &ctx, "+// line 8", "One");
    let at = beside(&mut app, &ctx, "+// line 10");
    let t = ctx.input(|i| i.time);
    click_at(&mut app, &ctx, at, t + 0.1, Modifiers::SHIFT);
    now(&mut app, &ctx, SIZE);
    send_events(&mut app, &ctx, typed("Shift"));
    let ranges: Vec<_> = comments(&app)
        .iter()
        .map(|c| c.lines.new.unwrap())
        .collect();
    assert_eq!(ranges, [(4, 7), (9, 9), (9, 11)]);
    Ok(())
}

fn click_at(app: &mut App, ctx: &Context, at: Pos2, t: f64, modifiers: Modifiers) {
    for (n, pressed) in [true, false].into_iter().enumerate() {
        let button = egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        let events = vec![egui::Event::PointerMoved(at), button];
        frame_at_scale(app, ctx, SIZE, t + 0.05 * n as f64, events, 1., modifiers);
    }
}

#[test]
fn the_keyboard_is_enough() -> Result<()> {
    let (_dir, shop, mut app, ctx) = cart()?;
    write_lines(&shop, 80)?;
    refresh(&mut app, &ctx);
    wait_for(&mut app, &ctx, "+// line 3");
    let none = Modifiers::NONE;
    let current = |out: &egui::FullOutput| {
        let mut labels = labels(out).into_iter();
        labels.find(|l| l.starts_with("Line")).unwrap()
    };
    // Tab reaches the lines once, not once for each row.
    let mut stops = 0;
    for _ in 0..40 {
        let out = tap_key(&mut app, &ctx, Key::Tab, none);
        let tree = out.platform_output.accesskit_update.as_ref().unwrap();
        let focus = tree.nodes.iter().find(|(id, _)| *id == tree.focus);
        let name = focus.and_then(|(_, node)| node.label()).unwrap_or_default();
        if name.starts_with("Line") {
            break;
        }
        stops += 1;
    }
    assert!(stops < 39, "Tab never reached the lines");
    let out = tap_key(&mut app, &ctx, Key::End, none);
    assert_eq!(current(&out), "Line 80, added, // line 79");
    label_pos(&out, "+// line 79");
    tap_key(&mut app, &ctx, Key::Home, none);
    let first = current(&now(&mut app, &ctx, SIZE));
    assert!(
        first.starts_with("Line 1 before the change, removed,"),
        "{first}"
    );
    tap_key(&mut app, &ctx, Key::End, none);
    tap_key(&mut app, &ctx, Key::PageUp, none);
    let paged = current(&now(&mut app, &ctx, SIZE));
    assert_ne!(paged, "Line 80, added, // line 79");
    tap_key(&mut app, &ctx, Key::End, none);
    tap_key(&mut app, &ctx, Key::ArrowUp, none);
    tap_key(&mut app, &ctx, Key::ArrowUp, Modifiers::SHIFT);
    let out = tap_key(&mut app, &ctx, Key::ArrowUp, Modifiers::SHIFT);
    assert_eq!(current(&out), "Lines 77 to 79, added, // line 76");
    tap_key(&mut app, &ctx, Key::Enter, none);
    send_events(&mut app, &ctx, typed("First"));
    // Enter closes the box and the arrows move the line again.
    tap_key(&mut app, &ctx, Key::Enter, none);
    for _ in 0..5 {
        tap_key(&mut app, &ctx, Key::ArrowUp, none);
    }
    tap_key(&mut app, &ctx, Key::Enter, none);
    send_events(&mut app, &ctx, typed("Second"));
    // From one comment to the next, and back.
    tap_key(&mut app, &ctx, Key::ArrowDown, Modifiers::ALT);
    send_events(&mut app, &ctx, typed(", of three lines"));
    tap_key(&mut app, &ctx, Key::ArrowUp, Modifiers::ALT);
    send_events(&mut app, &ctx, typed(", above"));
    assert_eq!(texts_of(&app), ["First, of three lines", "Second, above"]);
    let ranges: Vec<_> = comments(&app)
        .iter()
        .map(|c| c.lines.new.unwrap())
        .collect();
    assert_eq!(ranges, [(77, 79), (74, 74)]);
    tap_key(&mut app, &ctx, Key::Escape, none);
    tap_key(&mut app, &ctx, Key::ArrowDown, Modifiers::ALT);
    send_events(&mut app, &ctx, typed("!"));
    assert_eq!(texts_of(&app)[0], "First, of three lines!");
    Ok(())
}

#[test]
fn comments_follow_their_lines_and_the_open_box_stays_in_place() -> Result<()> {
    let (_dir, shop, mut app, ctx) = cart()?;
    let text = write_lines(&shop, 120)?;
    refresh(&mut app, &ctx);
    let at = label_pos(&wait_for(&mut app, &ctx, "+// line 3"), "+// line 3");
    send_events(&mut app, &ctx, scroll(at, egui::vec2(0., -1200.)));
    for _ in 0..20 {
        now(&mut app, &ctx, SIZE);
    }
    comment(&mut app, &ctx, "+// line 64", "Above");
    let at = beside(&mut app, &ctx, "+// line 66");
    click(&mut app, &ctx, SIZE, at);
    now(&mut app, &ctx, SIZE);
    send_events(&mut app, &ctx, typed("Half a sen"));
    let spot = label_pos(&now(&mut app, &ctx, SIZE), "Half a sen");

    fs::write(shop.join("src/cart.ts"), format!("// new\n// new\n{text}"))?;
    refresh(&mut app, &ctx);
    let deadline = Instant::now() + Duration::from_secs(120);
    while comments(&app)[1].lines.new != Some((69, 69)) {
        assert!(Instant::now() < deadline, "the comment never followed");
        now(&mut app, &ctx, SIZE);
    }
    for _ in 0..3 {
        now(&mut app, &ctx, SIZE);
    }
    send_events(&mut app, &ctx, typed("tence"));
    let out = now(&mut app, &ctx, SIZE);
    let moved = label_pos(&out, "Half a sentence").y - spot.y;
    assert!(moved.abs() < 1., "{moved}");

    // Its line is gone. The comment is listed at the top with the old quote.
    fs::write(
        shop.join("src/cart.ts"),
        text.replace("line 66", "line sixty-six"),
    )?;
    refresh(&mut app, &ctx);
    let out = wait_for(
        &mut app,
        &ctx,
        "These lines have changed or cannot be found for certain   ·   line 69",
    );
    label_pos(&out, "+// line 66");
    assert_eq!(comments(&app)[0].place, Place::Shown);
    assert_eq!(texts_of(&app), ["Above", "Half a sentence"]);
    Ok(())
}

#[test]
fn a_comment_belongs_to_the_diff_on_the_screen() -> Result<()> {
    let (_dir, shop, mut app, ctx) = cart()?;
    let file = shop.join("src/cart.ts");
    let old = fs::read_to_string(&file)?;
    wait_for(&mut app, &ctx, CART);
    // An agent has added lines on both sides that are not on the screen yet.
    fs::write(&file, format!("// new\n{old}// end\n"))?;
    comment(&mut app, &ctx, CART, "Which one?");
    assert_eq!(comments(&app)[0].lines.new, Some((14, 14)));
    refresh(&mut app, &ctx);
    wait_for(&mut app, &ctx, "+// new");
    now(&mut app, &ctx, SIZE);
    let c = &comments(&app)[0];
    assert_eq!((c.place, c.lines.new), (Place::Shown, Some((15, 15))));
    Ok(())
}

#[test]
fn a_clean_tree_still_has_the_comments() -> Result<()> {
    let (_dir, shop, mut app, ctx) = cart()?;
    comment(&mut app, &ctx, CART, "Which one?");
    // Choosing every file never takes a file that only has comments.
    fixture_git(&shop, &["commit", "-qm", "Prices", "src/cart.ts"])?;
    refresh(&mut app, &ctx);
    wait_for(
        &mut app,
        &ctx,
        "Committed since you wrote this   ·   line 14",
    );
    let out = now(&mut app, &ctx, SIZE);
    label_pos(&out, "No longer changed");
    let names = labels(&out);
    assert!(names.contains(&"src/cart.ts, 1 comment".into()));
    assert!(!names.contains(&"Choose src/cart.ts".into()));
    let out = press(&mut app, &ctx, SIZE, "Changed files   4");
    label_pos(&out, "Commit 4 files");
    press(&mut app, &ctx, SIZE, "Close");

    fixture_git(&shop, &["add", "-A"])?;
    fixture_git(&shop, &["commit", "-qm", "The rest"])?;
    refresh(&mut app, &ctx);
    let out = press(&mut app, &ctx, SIZE, "Show comments");
    // The list of changes behind the view says so already.
    let clean = count(&out, "Working tree clean");
    let out = wait_for(
        &mut app,
        &ctx,
        "Committed since you wrote this   ·   line 14",
    );
    label_pos(&out, CART);
    press(&mut app, &ctx, SIZE, "Delete the comment on line 14");
    let out = now(&mut app, &ctx, SIZE);
    assert_eq!(count(&out, "Working tree clean"), clean + 1);
    Ok(())
}

#[test]
fn the_list_leads_to_every_repository_of_the_chat() -> Result<()> {
    let (dir, shop, mut app, ctx) = cart()?;
    let stock = model::normalise(dir.path())?.join("warehouse");
    fs::create_dir(&stock)?;
    fixture_git(&stock, &["init", "-q", "-b", "main"])?;
    fs::write(stock.join("tea.txt"), "Assam\n")?;
    app.dialog = Dialog::None;
    app.desk.session_mut().folders.push(stock.clone());
    refresh(&mut app, &ctx);
    app.review_file(&stock.join("tea.txt"));
    wait_for(&mut app, &ctx, "+Assam");
    comment(&mut app, &ctx, "+Assam", "How much?");
    app.review_file(&shop.join("src/cart.ts"));
    wait_for(&mut app, &ctx, CART);
    comment(&mut app, &ctx, CART, "Which one?");
    let out = press(&mut app, &ctx, SIZE, "2 comments in 2 repositories");
    for text in ["  warehouse", "  storefront"] {
        label_pos(&out, text);
    }
    press(&mut app, &ctx, SIZE, "tea.txt, line 1 How much?");
    let out = wait_for(&mut app, &ctx, "+Assam");
    label_pos(&out, "How much?");
    send_events(&mut app, &ctx, typed(" And when?"));
    assert_eq!(texts_of(&app)[0], "How much? And when?");
    press(&mut app, &ctx, SIZE, "2 comments in 2 repositories");
    press(
        &mut app,
        &ctx,
        SIZE,
        "Delete the comment on src/cart.ts, line 14",
    );
    assert_eq!(texts_of(&app), ["How much? And when?"]);

    // A folder that is no longer in the chat cannot be opened.
    app.dialog = Dialog::None;
    app.review = None;
    app.desk.session_mut().folders.pop();
    refresh(&mut app, &ctx);
    press(&mut app, &ctx, SIZE, "Delete comments");
    assert!(comments(&app).is_empty());
    Ok(())
}

#[test]
fn a_double_click_in_the_list_deletes_one_comment() -> Result<()> {
    let (_dir, mut app, ctx) = list(8)?;
    for (n, text) in ["One", "Two", "Three"].into_iter().enumerate() {
        comment(&mut app, &ctx, &format!("+// line {n}"), text);
    }
    press(&mut app, &ctx, SIZE, "3 comments");
    let at = place(
        &mut app,
        &ctx,
        SIZE,
        "Delete the comment on price list.txt, line 1",
    );
    let t = ctx.input(|i| i.time);
    for (n, down) in [true, false, true, false].into_iter().enumerate() {
        let events = vec![egui::Event::PointerMoved(at), primary(at, down)];
        let t = t + 0.08 * (n + 1) as f64;
        frame(&mut app, &ctx, SIZE, t, events);
        render(&mut app, &ctx, SIZE, t + 0.02);
    }
    now(&mut app, &ctx, SIZE);
    assert_eq!(texts_of(&app), ["Two", "Three"]);
    Ok(())
}

#[test]
fn there_is_an_end_to_how_much_fits() -> Result<()> {
    let (_dir, mut app, ctx) = list(80)?;
    comment(&mut app, &ctx, "+// line 3", &"ä".repeat(3000));
    assert_eq!(comments(&app)[0].text.len(), crate::review::TEXT);
    label_pos(
        &now(&mut app, &ctx, SIZE),
        "This comment is full. Send it, or use another one.",
    );
    let list = &mut app.desk.session_mut().comments;
    list[0].text = "Short".into();
    while list.len() < crate::review::COMMENTS {
        let mut c = list[0].clone();
        c.id = list.len() as u64;
        c.subject.file = "src/checkout.ts".into();
        list.push(c);
    }
    let at = beside(&mut app, &ctx, "+// line 20");
    click(&mut app, &ctx, SIZE, at);
    let out = now(&mut app, &ctx, SIZE);
    assert_eq!(comments(&app).len(), crate::review::COMMENTS);
    label_pos(
        &out,
        "There is no room for more comments. Send these first.",
    );
    label_pos(&out, "50 comments");
    Ok(())
}

#[test]
fn a_long_diff_draws_only_what_is_on_the_screen() -> Result<()> {
    let (_dir, shop, mut app, ctx) = cart()?;
    let line = |i| {
        format!(
            "// line {i}{}\n",
            " wide".repeat(if i == 3 { 0 } else { 60 })
        )
    };
    let text: String = (0..5000).map(line).collect();
    fs::write(shop.join("price list.txt"), &text)?;
    press(&mut app, &ctx, SIZE, "price list.txt");
    wait_for(&mut app, &ctx, "+// line 3");
    comment(&mut app, &ctx, "+// line 3", "Too wide");
    for i in 1..crate::review::COMMENTS {
        let mut c = comments(&app)[0].clone();
        let row = i as u32 * 100;
        (c.id, c.lines.new) = (i as u64, Some((row, row)));
        app.desk.session_mut().comments.push(c);
    }
    let number = |out: &egui::FullOutput| label_pos(out, "5").x;
    let out = now(&mut app, &ctx, SIZE);
    let (at, left) = (label_pos(&out, "5"), number(&out));
    // Sideways, the numbers and the comments stay.
    send_events(&mut app, &ctx, scroll(at, egui::vec2(-400., 0.)));
    for _ in 0..10 {
        now(&mut app, &ctx, SIZE);
    }
    let out = now(&mut app, &ctx, SIZE);
    let shown = texts(&out)
        .find(|t| t.galley.text().starts_with("+// line"))
        .unwrap();
    assert!(shown.pos.x < left, "the text did not scroll");
    assert_eq!(number(&out), left);
    assert!(label_pos(&out, "Too wide").x > left);
    // To the last comment and the end.
    let (last, id) = (4900, crate::review::COMMENTS as u64 - 1);
    app.show_comment(&ctx, id);
    now(&mut app, &ctx, SIZE);
    let out = now(&mut app, &ctx, SIZE);
    label_pos(&out, &last.to_string());
    let rows = texts(&out).filter(|t| t.galley.text().starts_with("+// line"));
    assert!(rows.count() < 40);
    Ok(())
}

#[test]
fn a_worktree_waits_for_its_comments() -> Result<()> {
    let (_dir, _shop, mut app, ctx) = cart()?;
    assert!(app.can_switch_checkout().is_ok());
    comment(&mut app, &ctx, CART, "Which one?");
    let error = app.can_switch_checkout().unwrap_err().to_string();
    assert_eq!(
        error,
        "Send or delete the comments on changes before switching."
    );
    Ok(())
}

#[cfg(unix)]
pub(super) fn shots(draw: provider_messages::Draw) -> Result<()> {
    use crate::store::Scheme::{Dark, Light};
    for (theme, scheme) in [("dark", Dark), ("light", Light)] {
        let (_dir, shop, mut app, ctx) = cart()?;
        app.desk.appearance.scheme = scheme;
        comment(
            &mut app,
            &ctx,
            CART,
            "Use the currency of the order, not of the shop.",
        );
        let old = fs::read_to_string(shop.join("src/cart.ts"))?;
        let new = old.replace("Math.max(0, subtotal(items) - discount)", "subtotal(items)");
        fs::write(shop.join("src/cart.ts"), new)?;
        refresh(&mut app, &ctx);
        wait_for(&mut app, &ctx, "+  return subtotal(items);");
        comment(
            &mut app,
            &ctx,
            "+  return subtotal(items);",
            "Why did the discount go away?",
        );
        fs::write(shop.join("src/cart.ts"), old)?;
        refresh(&mut app, &ctx);
        wait_for(
            &mut app,
            &ctx,
            "These lines have changed or cannot be found for certain   ·   line 11",
        );
        let at = beside(&mut app, &ctx, CART);
        click(&mut app, &ctx, SIZE, at);
        for (kind, size) in [("", [1250, 800]), ("-small", [790, 570])] {
            draw(&mut app, &format!("comments-{theme}{kind}"), size)?;
        }
        press(&mut app, &ctx, [1250, 800], "2 comments");
        draw(&mut app, &format!("comments-list-{theme}"), [1250, 800])?;
        press(&mut app, &ctx, SIZE, "Close");
        draw(&mut app, &format!("comments-chat-{theme}"), [1250, 800])?;
    }
    Ok(())
}
