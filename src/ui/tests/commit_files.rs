//! Committing chosen files from the Review changes dialog.
use super::commits::{SIZE, changes, wait_for};
use super::*;
use crate::workspace::fixture_git;
use std::fs;

/// The project of `changes`, set up for the person's own commits.
pub(super) fn shop() -> Result<(tempfile::TempDir, PathBuf, App, Context)> {
    let (dir, shop, app, ctx) = changes()?;
    for (key, value) in [
        ("user.name", "Mira Chen"),
        ("user.email", "mira@example.invalid"),
        ("commit.gpgSign", "false"),
        ("core.hooksPath", ".git/hooks"),
    ] {
        fixture_git(&shop, &["config", key, value])?;
    }
    ctx.enable_accesskit();
    Ok((dir, shop, app, ctx))
}

// As long as a person takes to look. A question that has just come takes no answer before.
pub(super) fn now(app: &mut App, ctx: &Context, size: [u32; 2]) -> egui::FullOutput {
    let time = ctx.input(|i| i.time) + 0.1;
    render(app, ctx, size, time);
    render(app, ctx, size, time + 0.4)
}

pub(super) fn place(app: &mut App, ctx: &Context, size: [u32; 2], name: &str) -> egui::Pos2 {
    middle(&now(app, ctx, size), name).unwrap_or_else(|| panic!("no {name}"))
}

fn middle(out: &egui::FullOutput, name: &str) -> Option<egui::Pos2> {
    let tree = out.platform_output.accesskit_update.as_ref().unwrap();
    let mut nodes = tree.nodes.iter().map(|(_, node)| node);
    let at = nodes.find(|n| n.label() == Some(name))?.bounds()?;
    let [x, y] = [at.x0 + at.x1, at.y0 + at.y1].map(|sum| sum as f32 / 2.);
    Some(egui::pos2(x, y))
}

/// Asks whether to close initd, and gives the user time to read it.
#[cfg(unix)]
pub(super) fn closing(app: &mut App, ctx: &Context) {
    app.dialog = Dialog::Closing;
    now(app, ctx, commits::SIZE);
    render(app, ctx, commits::SIZE, ctx.input(|i| i.time) + 0.5);
}

pub(super) fn press(app: &mut App, ctx: &Context, size: [u32; 2], name: &str) -> egui::FullOutput {
    let at = place(app, ctx, size, name);
    click(app, ctx, size, at);
    now(app, ctx, size)
}

/// A double-click whose first half has its answer on the screen before the second one comes,
/// and that lands on the button of the answer.
pub(super) fn twice(app: &mut App, ctx: &Context, name: &str, answer: &str) -> egui::FullOutput {
    let (size, button) = (commits::SIZE, egui::PointerButton::Primary);
    let at = place(app, ctx, size, name);
    tap(app, ctx, size, at, button);
    let time = ctx.input(|i| i.time);
    let deadline = Instant::now() + Duration::from_secs(20);
    let at = loop {
        // The place of a button is known one frame after it has come.
        frame(app, ctx, size, time, vec![]);
        if let Some(at) = middle(&frame(app, ctx, size, time, vec![]), answer) {
            break at;
        }
        assert!(Instant::now() < deadline, "no {answer}");
        thread::sleep(Duration::from_millis(5));
    };
    tap(app, ctx, size, at, button);
    now(app, ctx, size)
}

pub(super) fn write(app: &mut App, ctx: &Context, size: [u32; 2], text: &str) {
    press(app, ctx, size, "Commit message");
    frame(app, ctx, size, ctx.input(|i| i.time) + 0.1, typed(text));
}

/// The subject and files of the last commit.
fn last(shop: &Path) -> Result<String> {
    fixture_git(shop, &["log", "-1", "--format=%s", "--name-status"])
}

#[test]
fn only_the_chosen_files_are_committed_and_only_by_the_button() -> Result<()> {
    let (_dir, shop, mut app, ctx) = shop()?;
    let before = fixture_git(&shop, &["rev-parse", "HEAD"])?;
    press(&mut app, &ctx, SIZE, "Review and commit…");
    let out = wait_for(&mut app, &ctx, "+Earl Grey");
    label_pos(&out, "To main in storefront");
    press(&mut app, &ctx, SIZE, "Commit");
    press(&mut app, &ctx, SIZE, "Choose price list.txt");
    let out = press(&mut app, &ctx, SIZE, "Choose tests/cart.test.ts");
    label_pos(&out, "Commit 2 files");
    // Nothing happens without a message.
    press(&mut app, &ctx, SIZE, "Commit 2 files");
    write(&mut app, &ctx, SIZE, "List prices");
    let command = key_with(Key::Enter, true, command());
    let t = ctx.input(|i| i.time);
    frame(&mut app, &ctx, SIZE, t + 0.1, vec![command]);
    assert!(app.git_work(std::slice::from_ref(&shop)).is_none());
    // It is still there when the dialog opens again.
    press(&mut app, &ctx, SIZE, "Close");
    press(&mut app, &ctx, SIZE, "Review and commit…");
    assert_eq!(fixture_git(&shop, &["rev-parse", "HEAD"])?, before);

    press(&mut app, &ctx, SIZE, "Commit 2 files");
    let out = wait_for(&mut app, &ctx, "Committed 2 files to main.");
    assert_eq!(
        last(&shop)?,
        "List prices\n\nA\tprice list.txt\nD\ttests/cart.test.ts"
    );
    assert_eq!(count(&out, "List prices"), 0, "the message is used up");
    wait_for(&mut app, &ctx, "3 changed");
    wait_for(&mut app, &ctx, "Changed files   3");
    // The next file with changes takes the place of the one that was shown.
    wait_for(&mut app, &ctx, "+export const currency = 'EUR';");
    press(&mut app, &ctx, SIZE, "Close");
    wait_for(&mut app, &ctx, "List prices");

    // A file that turns up later is never chosen by itself, and one without changes is let go.
    press(&mut app, &ctx, SIZE, "Review and commit…");
    press(&mut app, &ctx, SIZE, "Changed files   3");
    fs::write(shop.join("NEWS"), "Free shipping\n")?;
    fs::write(shop.join("TODO"), "Tea bags\n")?;
    fixture_git(&shop, &["checkout", "src/checkout.ts"])?;
    app.refresh(&ctx, 0);
    let out = wait_for(&mut app, &ctx, "Changed files   4");
    label_pos(&out, "Commit 2 files");
    press(&mut app, &ctx, SIZE, "TODO");

    // Git failing to list the changes does not undo the choice.
    wait_for(&mut app, &ctx, "+Tea bags");
    let (head, aside) = (shop.join(".git/HEAD"), shop.join(".git/HEAD.aside"));
    fs::rename(&head, &aside)?;
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    assert_eq!(count(&now(&mut app, &ctx, SIZE), "Commit 2 files"), 0);
    fs::rename(&aside, &head)?;
    app.refresh(&ctx, 0);
    wait_for(&mut app, &ctx, "Commit 2 files");
    Ok(())
}

#[test]
fn what_a_commit_would_do_is_clear_before_it_is_made() -> Result<()> {
    let (_dir, shop, mut app, ctx) = shop()?;
    let list = shop.join("price list.txt");
    fixture_git(&shop, &["add", "src/cart.ts"])?;
    fs::write(shop.join("src/cart.ts"), "export {};\n")?;
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    app.open_file(&ctx, shop.join("src/checkout.ts"));
    wait_while(&mut app, &ctx, |app| app.explorer[&0].docs.is_empty());
    let doc = &mut app.explorer.get_mut(&0).unwrap().docs[0];
    doc.edit(|text| text.push_str("// mine\n"));
    app.review_file(&list);
    wait_for(&mut app, &ctx, "+Earl Grey");
    press(&mut app, &ctx, SIZE, "Choose price list.txt");
    press(&mut app, &ctx, SIZE, "Choose src/cart.ts");
    let out = press(&mut app, &ctx, SIZE, "Choose src/checkout.ts");
    label_pos(
        &out,
        "The whole file is committed, not just the staged part: src/cart.ts",
    );
    label_pos(&out, "Unsaved edits are not included: src/checkout.ts");
    write(&mut app, &ctx, SIZE, "Start over");

    // An agent in the same folder can still be in the middle of its edits.
    app.desk.session_mut().title = "Cart totals".into();
    running(&mut app, &ctx, Provider::Claude, working(), 5);
    let out = press(&mut app, &ctx, SIZE, "Commit 3 files");
    label_pos(&out, "Off while “Cart totals” works in this folder.");
    assert!(app.git_work(std::slice::from_ref(&shop)).is_none());
    app.jobs.clear();
    // So can an undo.
    app.undoing = Some(vec![shop.clone()]);
    let out = press(&mut app, &ctx, SIZE, "Commit 3 files");
    label_pos(&out, "Off while files are put back in this folder.");
    assert!(app.git_work(std::slice::from_ref(&shop)).is_none());
    app.undoing = None;

    // What was read is no longer what would be committed.
    fs::write(&list, "Rooibos\n")?;
    press(&mut app, &ctx, SIZE, "src/checkout.ts");
    press(&mut app, &ctx, SIZE, "Commit 3 files");
    let out = wait_for(&mut app, &ctx, "+Rooibos");
    let again = "price list.txt changed after you looked at it. Check it, then commit again.";
    label_pos(&out, again);
    assert!(last(&shop)?.starts_with("Add express rates"));
    press(&mut app, &ctx, SIZE, "Commit 3 files");
    wait_for(&mut app, &ctx, "Committed 3 files to main.");
    let saved = |file: &str| fixture_git(&shop, &["show", &format!("HEAD:{file}")]);
    assert_eq!(saved("price list.txt")?, "Rooibos");
    assert_eq!(saved("src/cart.ts")?, "export {};");
    assert!(!saved("src/checkout.ts")?.contains("mine"));
    Ok(())
}

#[test]
fn only_changes_that_were_on_the_screen_count_as_seen() -> Result<()> {
    let (_dir, shop, mut app, ctx) = shop()?;
    let (list, checkout) = (shop.join("price list.txt"), shop.join("src/checkout.ts"));
    app.review_file(&list);
    wait_for(&mut app, &ctx, "+Earl Grey");
    press(&mut app, &ctx, SIZE, "src/checkout.ts");
    wait_for(&mut app, &ctx, "+++ b/src/checkout.ts");
    let [first, other] =
        ["price list.txt", "src/checkout.ts"].map(|name| place(&mut app, &ctx, SIZE, name));
    // Passed by so fast that its new text never came up.
    fs::write(&list, "Rooibos\n")?;
    for at in [first, other] {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let t = ctx.input(|i| i.time) + 0.4;
        let events = vec![egui::Event::PointerMoved(at), button(true), button(false)];
        let out = frame(&mut app, &ctx, SIZE, t, events);
        assert!(!mentions(&out, "Rooibos"));
    }
    wait_for(&mut app, &ctx, "+++ b/src/checkout.ts");
    thread::sleep(Duration::from_millis(200));
    press(&mut app, &ctx, SIZE, "Choose price list.txt");
    write(&mut app, &ctx, SIZE, "List prices");
    press(&mut app, &ctx, SIZE, "Commit 1 file");
    wait_for(&mut app, &ctx, "Nothing was committed");
    wait_for(&mut app, &ctx, "+Rooibos");
    press(&mut app, &ctx, SIZE, "Commit 1 file");
    wait_for(&mut app, &ctx, "Committed 1 file to main.");

    // A commit does not make another file that was read any fresher.
    fs::write(&checkout, "export {};\n")?;
    press(&mut app, &ctx, SIZE, "Choose src/checkout.ts");
    write(&mut app, &ctx, SIZE, "Start over");
    press(&mut app, &ctx, SIZE, "Commit 1 file");
    wait_for(&mut app, &ctx, "+export {};");
    assert!(last(&shop)?.starts_with("List prices"));
    Ok(())
}

#[cfg(unix)]
pub(super) fn hook(shop: &Path, script: &str) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let file = shop.join(".git/hooks/pre-commit");
    fs::create_dir_all(file.parent().unwrap())?;
    fs::write(&file, format!("#!/bin/sh\n{script}"))?;
    Ok(fs::set_permissions(
        file,
        fs::Permissions::from_mode(0o755),
    )?)
}

#[cfg(unix)]
#[test]
fn a_failed_or_stopped_commit_keeps_the_message_and_holds_up_nothing_else() -> Result<()> {
    let (_dir, shop, mut app, ctx) = shop()?;
    let lint = "for i in $(seq 40); do echo \"cart.ts:$i  price is never read\" >&2; done; exit 1";
    hook(&shop, lint)?;
    app.review_file(&shop.join("price list.txt"));
    press(&mut app, &ctx, SIZE, "Choose price list.txt");
    write(&mut app, &ctx, SIZE, "List prices");
    press(&mut app, &ctx, SIZE, "Commit 1 file");
    let out = wait_for(&mut app, &ctx, "Nothing was committed");
    assert!(mentions(&out, "cart.ts:1  price") && mentions(&out, "cart.ts:40  price"));
    label_pos(&out, "List prices");
    label_pos(&out, "Commit 1 file");

    // It goes on without the dialog, and a new prompt waits for it.
    hook(&shop, "touch started; exec sleep 30")?;
    press(&mut app, &ctx, SIZE, "Commit 1 file");
    let out = wait_for(&mut app, &ctx, "Committing…");
    assert!(!mentions(&out, "never read"));
    press(&mut app, &ctx, SIZE, "Close");
    let deadline = Instant::now() + Duration::from_secs(120);
    while !shop.join("started").exists() {
        assert!(Instant::now() < deadline, "the hook never ran");
        thread::sleep(Duration::from_millis(5));
    }
    let s = app.desk.session_mut();
    s.queue.push_back(Pending::plain(s.order.clone(), "Go on"));
    let out = now(&mut app, &ctx, SIZE);
    label_pos(&out, "Waiting for the commit");
    assert!(!app.ready_to_exit());
    closing(&mut app, &ctx);
    press(&mut app, &ctx, SIZE, "Stop the commit");
    wait_while(&mut app, &ctx, |app| !app.ready_to_exit());
    assert!(
        app.notice
            .starts_with("Nothing was committed in storefront.")
    );
    assert!(last(&shop)?.starts_with("Add express rates"));
    app.desk.session_mut().queue.clear();
    app.dialog = Dialog::None;
    app.review_file(&shop.join("price list.txt"));
    let out = now(&mut app, &ctx, SIZE);
    for text in ["Stopped.", "List prices", "Commit 1 file"] {
        label_pos(&out, text);
    }

    // The question about closing the window takes the place of the dialog.
    app.notice.clear();
    press(&mut app, &ctx, SIZE, "Commit 1 file");
    closing(&mut app, &ctx);
    press(&mut app, &ctx, SIZE, "Stop the commit");
    wait_while(&mut app, &ctx, |app| !app.ready_to_exit());
    assert!(app.notice.starts_with("Nothing was committed"));
    Ok(())
}

#[cfg(unix)]
#[test]
fn one_press_is_one_commit() -> Result<()> {
    let (_dir, shop, mut app, ctx) = shop()?;
    let runs = || fs::read_to_string(shop.join(".git/runs")).map_or(0, |s| s.lines().count());
    hook(&shop, "echo >> .git/runs; exec sleep 30")?;
    app.review_file(&shop.join("price list.txt"));
    press(&mut app, &ctx, SIZE, "Choose price list.txt");
    write(&mut app, &ctx, SIZE, "List prices");
    // The second click of a double-click stops nothing, and starts nothing after a stop.
    let commit = place(&mut app, &ctx, SIZE, "Commit 1 file");
    click(&mut app, &ctx, SIZE, commit);
    click(&mut app, &ctx, SIZE, commit);
    let out = now(&mut app, &ctx, SIZE);
    label_pos(&out, "Committing…");
    let deadline = Instant::now() + Duration::from_secs(120);
    while runs() == 0 {
        assert!(Instant::now() < deadline, "the hook never ran");
        thread::sleep(Duration::from_millis(5));
    }
    let stop = place(&mut app, &ctx, SIZE, "Stop");
    click(&mut app, &ctx, SIZE, stop);
    wait_for(&mut app, &ctx, "Stopped.");
    click(&mut app, &ctx, SIZE, stop);
    assert!(app.ready_to_exit() && runs() == 1);

    // Nor does a key that is still down when a commit fails.
    hook(&shop, "echo >> .git/runs; exit 1")?;
    press(&mut app, &ctx, SIZE, "Commit message");
    let back = egui::Modifiers::SHIFT;
    let t = ctx.input(|i| i.time) + 0.1;
    frame(
        &mut app,
        &ctx,
        SIZE,
        t,
        vec![key_with(Key::Tab, true, back)],
    );
    // The key repeats for a while after the hook has refused the commit.
    let (mut t, mut left) = (t + 0.1, 20);
    while left > 0 {
        assert!(Instant::now() < deadline + Duration::from_secs(20));
        frame(&mut app, &ctx, SIZE, t, vec![key(Key::Enter)]);
        if runs() > 1 && !app.drafts.values().any(history::Draft::running) {
            left -= 1;
        }
        t += 0.05;
        thread::sleep(Duration::from_millis(20));
    }
    label_pos(&now(&mut app, &ctx, SIZE), "Commit 1 file");
    assert_eq!(runs(), 2);
    Ok(())
}

#[cfg(unix)]
pub(super) fn shots(draw: provider_messages::Draw) -> Result<()> {
    use crate::store::Scheme::{Dark, Light};
    for (theme, scheme) in [("dark", Dark), ("light", Light)] {
        for (kind, size) in [("", [1250, 800]), ("-small", [790, 570])] {
            let (_dir, shop, mut app, ctx) = self::shop()?;
            let mut draw = |app: &mut App, name: &str| {
                draw(app, &format!("commits-{name}{theme}{kind}"), size)
            };
            app.desk.appearance.scheme = scheme;
            draw(&mut app, "list-")?;
            let cart = shop.join("src/cart.ts");
            app.review_file(&cart);
            wait_for(&mut app, &ctx, "+export const currency = 'EUR';");
            draw(&mut app, "none-")?;
            for file in ["src/cart.ts", "price list.txt"] {
                press(&mut app, &ctx, size, &format!("Choose {file}"));
            }
            write(&mut app, &ctx, size, "Show prices in euros");
            draw(&mut app, "")?;
            let long = "feature/checkout-shows-every-price-in-the-currency-of-the-customer-and-rounds-it-once";
            fixture_git(&shop, &["switch", "-qc", long])?;
            fixture_git(&shop, &["add", "src"])?;
            fs::write(&cart, "export {};\n")?;
            let report = "for i in $(seq 9 30); do echo \"/storefront/src/checkout/currency/rounding.ts  $i:14  error  \'price\' is assigned a value but never used. Allowed unused vars must match /^_/u  @typescript-eslint/no-unused-vars\"; done; echo; echo '22 problems (22 errors, 0 warnings)'; exit 1";
            hook(&shop, report)?;
            app.refresh(&ctx, 0);
            wait_for(&mut app, &ctx, "+export {};");
            running(&mut app, &ctx, Provider::Claude, working(), 60);
            draw(&mut app, "held-")?;
            app.jobs.clear();
            press(&mut app, &ctx, size, "Commit 2 files");
            wait_for(&mut app, &ctx, "Nothing was committed");
            draw(&mut app, "failed-")?;
            hook(&shop, "exec sleep 30")?;
            press(&mut app, &ctx, size, "Commit 2 files");
            draw(&mut app, "running-")?;
            press(&mut app, &ctx, size, "Stop");
            wait_for(&mut app, &ctx, "Stopped.");
            hook(&shop, "")?;
            press(&mut app, &ctx, size, "Commit 2 files");
            wait_while(&mut app, &ctx, |app| !app.ready_to_exit());
            wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
            wait_for(&mut app, &ctx, "+++ b/src/checkout.ts");
            draw(&mut app, "done-")?;
        }
    }
    Ok(())
}
