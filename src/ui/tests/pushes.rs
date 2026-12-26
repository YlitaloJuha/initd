//! Pushing a branch from the Push view. Every server is a folder beside the project.
#[cfg(unix)]
use super::commit_files::place;
use super::commit_files::{now, press, shop, write};
use super::commits::{SIZE, wait_for};
use super::*;
use crate::workspace::fixture_git;
#[cfg(unix)]
use std::fs;

/// The project with an empty server.
pub(super) fn served() -> Result<(tempfile::TempDir, PathBuf, PathBuf, App, Context)> {
    let (dir, shop, app, ctx) = shop()?;
    let server = shop.with_file_name("server");
    let bare = ["init", "-q", "--bare", "-b", "main", "server"];
    fixture_git(shop.parent().unwrap(), &bare)?;
    fixture_git(&shop, &["remote", "add", "origin", "../server"])?;
    Ok((dir, shop, server, app, ctx))
}

fn tip(repo: &Path, name: &str) -> Option<String> {
    fixture_git(repo, &["rev-parse", "--verify", "-q", name]).ok()
}

#[cfg(unix)]
fn hook(repo: &Path, name: &str, script: &str) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let file = repo.join("hooks").join(name);
    fs::create_dir_all(file.parent().unwrap())?;
    fs::write(&file, format!("#!/bin/sh\n{script}\n"))?;
    Ok(fs::set_permissions(
        file,
        fs::Permissions::from_mode(0o755),
    )?)
}

/// The row moves when the list above it has been read, and then a click misses it.
fn open(app: &mut App, ctx: &Context) {
    for _ in 0..200 {
        press(app, ctx, SIZE, "Push…");
        if app.dialog == Dialog::Push {
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
    panic!("the view never opened");
}

/// Also run in a release build, where nothing may be pushed until commits are checked for keys.
#[test]
fn only_a_build_that_may_push_shows_the_way_to_it() -> Result<()> {
    use crate::workspace::{host, push};
    let (_dir, shop, server, mut app, ctx) = served()?;
    let offered = push::CHECKED || cfg!(debug_assertions);
    let out = now(&mut app, &ctx, SIZE);
    assert_eq!(shows(&out, "Push…"), offered);
    app.open_push(&ctx, shop.clone());
    assert_eq!(app.dialog == Dialog::Push, offered);
    let look = push::look(&shop, &push::Want::default(), &false.into())?;
    let push::Look::Ready(plan) = look else {
        panic!("there is one remote");
    };
    let order = push::Order {
        root: shop.clone(),
        straight: true,
        anyway: Some(push::Found::made_up(&plan)),
        plan: *plan,
        fine: Default::default(),
    };
    let look = host::Look {
        plan: order.plan.clone(),
        source: None,
        links: vec![],
        saved: vec![],
        tools: None,
    };
    let page = host::look(&look, &false.into());
    let requests = offered && (host::CHECKED || cfg!(debug_assertions));
    assert_eq!((host::offered(), page.is_ok()), (requests, requests));
    assert_eq!(push::push(&order, &false.into()).is_ok(), offered);
    assert_eq!(tip(&server, "main").is_some(), offered);
    Ok(())
}

#[test]
fn a_branch_is_pushed_only_by_the_button_and_never_unasked_to_main() -> Result<()> {
    let (_dir, shop, server, mut app, ctx) = served()?;
    let all = fixture_git(&shop, &["rev-list", "--count", "HEAD"])?;
    open(&mut app, &ctx);
    let out = wait_for(
        &mut app,
        &ctx,
        "The server is empty. This becomes its first branch.",
    );
    label_pos(&out, "../server");
    assert!(!shows(&out, "Not checked for keys and passwords"));
    label_pos(&out, "5 changed files stay here, not committed.");
    assert_eq!(tip(&server, "main"), None);
    press(&mut app, &ctx, SIZE, &format!("Push {all} commits"));
    wait_for(
        &mut app,
        &ctx,
        &format!("Pushed {all} commits to origin/main."),
    );
    wait_for(&mut app, &ctx, "Everything is on the server.");
    assert_eq!(tip(&server, "main"), tip(&shop, "HEAD"));
    press(&mut app, &ctx, SIZE, "Close dialog");

    // The way from a commit to its push.
    press(&mut app, &ctx, SIZE, "Review and commit…");
    press(&mut app, &ctx, SIZE, "Choose price list.txt");
    write(&mut app, &ctx, SIZE, "List prices");
    press(&mut app, &ctx, SIZE, "Commit 1 file");
    wait_for(&mut app, &ctx, "Committed 1 file to main.");
    let out = now(&mut app, &ctx, SIZE);
    click(&mut app, &ctx, SIZE, label_pos(&out, "Push…"));
    let out = wait_for(&mut app, &ctx, "1 commit on main");
    label_pos(&out, "List prices");
    // Main needs a tick, and a press without it does nothing.
    press(&mut app, &ctx, SIZE, "Push 1 commit");
    assert!(app.git_work(std::slice::from_ref(&shop)).is_none());
    assert_ne!(tip(&server, "main"), tip(&shop, "HEAD"));
    press(&mut app, &ctx, SIZE, "Push straight to main");
    // A commit from elsewhere is shown before it goes along.
    fixture_git(&shop, &["commit", "-q", "--allow-empty", "-m", "Sneaky"])?;
    press(&mut app, &ctx, SIZE, "Push 1 commit");
    let new = "Something is new since you looked. Check it, then push again.";
    label_pos(&wait_for(&mut app, &ctx, new), "Sneaky");
    assert_ne!(tip(&server, "main"), tip(&shop, "HEAD"));
    press(&mut app, &ctx, SIZE, "Push straight to main");
    press(&mut app, &ctx, SIZE, "Push 2 commits");
    wait_for(&mut app, &ctx, "Pushed 2 commits to origin/main.");
    assert_eq!(tip(&server, "main"), tip(&shop, "HEAD"));
    Ok(())
}

#[test]
fn commits_that_the_server_may_have_already_are_not_called_new() -> Result<()> {
    let (dir, shop, server, mut app, ctx) = served()?;
    let git = |args: &[&str]| fixture_git(&shop, args);
    git(&["push", "-q", "origin", "main"])?;
    git(&["remote", "rename", "origin", "work"])?;
    git(&["switch", "-qc", "fix"])?;
    git(&["commit", "-q", "--allow-empty", "-m", "Fix totals"])?;
    // Someone else adds to main.
    let from = server.to_string_lossy();
    fixture_git(dir.path(), &["clone", "-q", &from, "mate"])?;
    let mate = dir.path().join("mate");
    fixture_git(&mate, &["commit", "-q", "--allow-empty", "-m", "Theirs"])?;
    fixture_git(&mate, &["push", "-q", "origin", "main"])?;
    open(&mut app, &ctx);
    let hint = "9 of them were on the server at the last fetch, and it has changed since. \
                Run git fetch work in a terminal, then look again.";
    wait_for(&mut app, &ctx, hint);
    press(&mut app, &ctx, SIZE, "Close dialog");
    // A branch that is behind has no list that this could be about.
    git(&["switch", "-q", "main"])?;
    open(&mut app, &ctx);
    let behind = "The server has commits that this branch does not have.";
    let out = wait_for(&mut app, &ctx, behind);
    assert!(!mentions(&out, "at the last fetch"));
    press(&mut app, &ctx, SIZE, "Close dialog");
    git(&["switch", "-q", "fix"])?;
    git(&["fetch", "-q"])?;
    open(&mut app, &ctx);
    let out = wait_for(&mut app, &ctx, "New branch on work   ·   1 commit");
    assert!(!mentions(&out, "at the last fetch"));
    press(&mut app, &ctx, SIZE, "Close dialog");
    // One of them, when another branch there has the rest.
    git(&["push", "-q", "work", "main:base"])?;
    git(&["merge", "-q", "--no-edit", "work/main"])?;
    fixture_git(&mate, &["commit", "-q", "--allow-empty", "-m", "More"])?;
    fixture_git(&mate, &["push", "-q", "origin", "main"])?;
    open(&mut app, &ctx);
    let hint = "1 of them was on the server at the last fetch, and it has changed since. \
                Run git fetch work in a terminal, then look again.";
    wait_for(&mut app, &ctx, hint);
    Ok(())
}

#[test]
fn the_person_chooses_where_a_branch_goes_when_git_does_not_say_it() -> Result<()> {
    let (_dir, shop, server, mut app, ctx) = served()?;
    let git = |args: &[&str]| fixture_git(&shop, args);
    git(&["push", "-q", "origin", "main", "main:mira/fix"])?;
    git(&["fetch", "-q"])?;
    git(&["switch", "-qc", "fix", "--track", "origin/mira/fix"])?;
    git(&["commit", "-q", "--allow-empty", "-m", "Fix totals"])?;
    open(&mut app, &ctx);
    wait_for(&mut app, &ctx, "fix follows mira/fix on the server.");
    press(&mut app, &ctx, SIZE, "Update mira/fix");
    let out = wait_for(&mut app, &ctx, "1 commit on fix");
    label_pos(&out, "storefront   ·   fix → origin/mira/fix");
    press(&mut app, &ctx, SIZE, "Push 1 commit");
    wait_for(&mut app, &ctx, "Pushed 1 commit to origin/mira/fix.");
    assert_eq!(tip(&server, "mira/fix"), tip(&shop, "HEAD"));
    assert_eq!(tip(&server, "fix"), None);
    press(&mut app, &ctx, SIZE, "Close dialog");
    // The choice was for that branch and not for one made from it.
    git(&["switch", "-qc", "next"])?;
    git(&["commit", "-q", "--allow-empty", "-m", "Next"])?;
    app.open_push(&ctx, shop.clone());
    let out = wait_for(&mut app, &ctx, "New branch on origin   ·   1 commit");
    label_pos(&out, "storefront   ·   next → origin/next");
    press(&mut app, &ctx, SIZE, "Close dialog");

    git(&["remote", "rename", "origin", "work"])?;
    git(&["remote", "add", "home", "../nowhere"])?;
    git(&["switch", "-qc", "more"])?;
    open(&mut app, &ctx);
    wait_for(
        &mut app,
        &ctx,
        "Git does not say where this branch goes. Choose a remote.",
    );
    press(&mut app, &ctx, SIZE, "home");
    let out = wait_for(&mut app, &ctx, "Nothing can be pushed now");
    assert!(mentions(&out, "nowhere"));
    Ok(())
}

/// What the person agreed to is gone once something else is shown.
#[test]
fn a_tick_and_a_find_are_only_for_what_was_on_the_screen() -> Result<()> {
    use crate::workspace::push;
    let (_dir, shop, server, mut app, ctx) = served()?;
    let git = |args: &[&str]| fixture_git(&shop, args);
    git(&["push", "-q", "origin", "main"])?;
    let old = tip(&server, "main");
    git(&["commit", "-q", "--allow-empty", "-m", "One"])?;
    let tick = "Push straight to main";
    open(&mut app, &ctx);
    wait_for(&mut app, &ctx, "1 commit on main");
    press(&mut app, &ctx, SIZE, tick);
    press(&mut app, &ctx, SIZE, "Close dialog");
    git(&["commit", "-q", "--allow-empty", "-m", "Two"])?;
    app.open_push(&ctx, shop.clone());
    wait_for(&mut app, &ctx, "2 commits on main");
    press(&mut app, &ctx, SIZE, "Push 2 commits");
    assert!(app.git_work(std::slice::from_ref(&shop)).is_none());
    press(&mut app, &ctx, SIZE, tick);
    press(&mut app, &ctx, SIZE, "Ask the server again");
    let deadline = Instant::now() + Duration::from_secs(120);
    while app.pushes[&shop].asks() {
        assert!(Instant::now() < deadline, "the server never answered");
        now(&mut app, &ctx, SIZE);
        thread::sleep(Duration::from_millis(5));
    }
    press(&mut app, &ctx, SIZE, "Push 2 commits");
    assert!(app.git_work(std::slice::from_ref(&shop)).is_none());

    // The check found something. It is still there when the view opens again.
    let found = |app: &mut App| -> Result<()> {
        let look = push::look(&shop, &push::Want::default(), &false.into())?;
        let push::Look::Ready(plan) = look else {
            panic!("there is one remote");
        };
        let found = push::Found::made_up(&plan);
        let order = push::Order {
            root: shop.clone(),
            plan: *plan,
            straight: true,
            anyway: None,
            fine: Default::default(),
        };
        app.pushed(&ctx, Box::new(order), Ok(push::Done::Held(found)));
        Ok(())
    };
    found(&mut app)?;
    label_pos(&now(&mut app, &ctx, SIZE), "1a2b3c4   .env:1   a key");
    press(&mut app, &ctx, SIZE, "Close dialog");
    app.open_push(&ctx, shop.clone());
    wait_for(&mut app, &ctx, "Push anyway");
    press(&mut app, &ctx, SIZE, "Close dialog");
    // Nobody checked this one.
    git(&["commit", "-q", "--allow-empty", "-m", "Three"])?;
    app.open_push(&ctx, shop.clone());
    let out = wait_for(&mut app, &ctx, "3 commits on main");
    assert!(!shows(&out, "Push anyway") && shows(&out, "Push 3 commits"));
    assert_eq!(tip(&server, "main"), old);
    Ok(())
}

/// A remote can be an address with a token in it.
#[test]
fn no_token_of_an_address_is_on_the_screen() -> Result<()> {
    let (_dir, shop, server, mut app, ctx) = served()?;
    let git = |args: &[&str]| fixture_git(&shop, args);
    let token = ["made0up0", "name0as0token"].concat();
    let address = format!("https://mira:{token}@git.example.com/shop");
    git(&["switch", "-qc", "fix"])?;
    git(&["config", "branch.fix.pushRemote", &address])?;
    git(&["config", "url.../server.insteadOf", &address])?;
    let n = git(&["rev-list", "--count", "HEAD"])?;
    open(&mut app, &ctx);
    let out = wait_for(&mut app, &ctx, "To fix on git.example.com/shop");
    label_pos(&out, "storefront   ·   fix → fix on git.example.com/shop");
    assert!(!mentions(&out, &token));
    press(&mut app, &ctx, SIZE, &format!("Push {n} commits"));
    let said = format!("Pushed {n} commits to fix on git.example.com/shop.");
    let out = wait_for(&mut app, &ctx, &said);
    assert!(!mentions(&out, &token));
    assert_eq!(tip(&server, "fix"), tip(&shop, "HEAD"));

    // Such an address can even be the name of a remote.
    wait_for(&mut app, &ctx, "Everything is on the server.");
    git(&["config", "--unset", "branch.fix.pushRemote"])?;
    git(&["remote", "rename", "origin", "work"])?;
    git(&["config", &format!("remote.{address}.url"), "../server"])?;
    press(&mut app, &ctx, SIZE, "Ask the server again");
    let ask = "Git does not say where this branch goes. Choose a remote.";
    let out = wait_for(&mut app, &ctx, ask);
    assert!(!mentions(&out, &token));
    press(&mut app, &ctx, SIZE, "git.example.com/shop");
    let out = wait_for(&mut app, &ctx, "Everything is on the server.");
    assert!(!mentions(&out, &token));
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_running_push_holds_back_what_would_get_in_its_way() -> Result<()> {
    let (_dir, shop, server, mut app, ctx) = served()?;
    fixture_git(&shop, &["switch", "-qc", "totals"])?;
    let runs = || fs::read_to_string(shop.join(".git/runs")).map_or(0, |s| s.lines().count());
    hook(
        &shop.join(".git"),
        "pre-push",
        "echo >> .git/runs; exec sleep 30",
    )?;
    open(&mut app, &ctx);
    wait_for(&mut app, &ctx, "To totals on origin");
    let n = fixture_git(&shop, &["rev-list", "--count", "HEAD"])?;
    let name = format!("Push {n} commits");

    // An agent in the same folder can still change what a hook would test.
    app.desk.session_mut().title = "Cart totals".into();
    running(&mut app, &ctx, Provider::Claude, working(), 5);
    let out = press(&mut app, &ctx, SIZE, &name);
    label_pos(&out, "Off while “Cart totals” works in this folder.");
    assert_eq!(app.git_work(std::slice::from_ref(&shop)), None);
    app.jobs.clear();

    // The second click of a double-click neither stops it nor starts another.
    let button = place(&mut app, &ctx, SIZE, &name);
    click(&mut app, &ctx, SIZE, button);
    click(&mut app, &ctx, SIZE, button);
    wait_for(&mut app, &ctx, "Pushing…");
    let deadline = Instant::now() + Duration::from_secs(120);
    while runs() == 0 {
        assert!(Instant::now() < deadline, "the hook never ran");
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(app.git_work(std::slice::from_ref(&shop)), Some("push"));
    press(&mut app, &ctx, SIZE, "Close dialog");
    let s = app.desk.session_mut();
    s.queue.push_back(Pending::plain(s.order.clone(), "Go on"));
    label_pos(&now(&mut app, &ctx, SIZE), "Waiting for the push");
    app.review_file(&shop.join("price list.txt"));
    let out = now(&mut app, &ctx, SIZE);
    label_pos(&out, "Off while a push runs in this folder.");

    assert!(!app.ready_to_exit());
    commit_files::closing(&mut app, &ctx);
    press(&mut app, &ctx, SIZE, "Stop the push");
    wait_while(&mut app, &ctx, |app| !app.ready_to_exit());
    let said = "Not on the server yet. It may still arrive.";
    assert!(app.notice.contains(said), "{}", app.notice);
    assert_eq!((tip(&server, "totals"), runs()), (None, 1));
    app.desk.session_mut().queue.clear();
    app.dialog = Dialog::None;

    // It lands after all, and initd asks again by itself.
    hook(&shop.join(".git"), "pre-push", "exit 0")?;
    fixture_git(&shop, &["push", "-q", "origin", "totals"])?;
    let push = app.pushes.get_mut(&shop).unwrap();
    push.hurry();
    wait_while(&mut app, &ctx, |app| {
        !app.notice.contains("arrived at origin/totals")
    });
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_refusal_is_shown_in_full_and_a_link_from_the_server_opens_only_by_a_click() -> Result<()> {
    let (_dir, shop, server, mut app, ctx) = served()?;
    fixture_git(&shop, &["switch", "-qc", "totals"])?;
    hook(
        &server,
        "pre-receive",
        "echo 'Needs a review first.'; exit 1",
    )?;
    open(&mut app, &ctx);
    wait_for(&mut app, &ctx, "To totals on origin");
    let n = fixture_git(&shop, &["rev-list", "--count", "HEAD"])?;
    let name = format!("Push {n} commits");
    press(&mut app, &ctx, SIZE, &name);
    let out = wait_for(&mut app, &ctx, "The server refused the push");
    assert!(mentions(&out, "remote: Needs a review first."));

    fs::remove_file(server.join("hooks/pre-receive"))?;
    let link = "https://git.example.com/mira/shop/-/merge_requests/new?source=totals";
    hook(
        &server,
        "post-receive",
        &format!("echo; echo 'Visit:'; echo '  {link}'"),
    )?;
    press(&mut app, &ctx, SIZE, &name);
    let out = wait_for(&mut app, &ctx, link);
    let opens = |out: &egui::FullOutput| {
        let mut all = out.platform_output.commands.iter();
        all.any(|c| matches!(c, egui::OutputCommand::OpenUrl(open) if open.url == link))
    };
    assert!(!opens(&out));
    let at = label_pos(&out, link);
    let t = ctx.input(|i| i.time);
    frame(&mut app, &ctx, SIZE, t + 0.1, vec![primary(at, true)]);
    let out = frame(&mut app, &ctx, SIZE, t + 0.2, vec![primary(at, false)]);
    assert!(opens(&out));
    Ok(())
}

// Rendered by `previews` with INITD_SHOTS=push-dark,push-done-dark and so on.
#[cfg(unix)]
pub(super) fn shots(draw: provider_messages::Draw) -> Result<()> {
    use crate::store::Scheme::{Dark, Light};
    for (theme, scheme) in [("dark", Dark), ("light", Light)] {
        for (kind, size) in [("", [1250, 800]), ("-small", [790, 570])] {
            let (_dir, shop, server, mut app, ctx) = served()?;
            let mut draw =
                |app: &mut App, name: &str| draw(app, &format!("push-{name}{theme}{kind}"), size);
            app.desk.appearance.scheme = scheme;
            draw(&mut app, "row-")?;
            let git = |args: &[&str]| fixture_git(&shop, args);
            git(&["push", "-q", "origin", "main"])?;
            git(&["commit", "-q", "--allow-empty", "-m", "Straight to main"])?;
            app.open_push(&ctx, shop.clone());
            wait_for(&mut app, &ctx, "1 commit on main");
            draw(&mut app, "main-")?;
            let long = "feature/checkout-shows-every-price-in-the-currency-of-the-customer-and-rounds-it-once";
            git(&["switch", "-qc", long])?;
            for i in 1..30 {
                let subject = format!(
                    "Step {i} of showing every price in the currency of the customer, with the rate of the day"
                );
                git(&["commit", "-q", "--allow-empty", "-m", &subject])?;
            }
            app.open_push(&ctx, shop.clone());
            wait_for(&mut app, &ctx, "New branch on origin   ·   30 commits");
            draw(&mut app, "")?;
            let report = "for i in $(seq 9 30); do echo \"src/checkout/rounding.ts  $i:14  error  'price' is assigned a value but never used\"; done; exit 1";
            hook(&server, "pre-receive", report)?;
            press(&mut app, &ctx, size, "Push 30 commits");
            wait_for(&mut app, &ctx, "The server refused the push");
            draw(&mut app, "refused-")?;
            hook(&server, "pre-receive", "exec sleep 30")?;
            press(&mut app, &ctx, size, "Push 30 commits");
            draw(&mut app, "running-")?;
            press(&mut app, &ctx, size, "Stop");
            wait_while(&mut app, &ctx, |app| !app.ready_to_exit());
            draw(&mut app, "stopped-")?;
            hook(&server, "pre-receive", "")?;
            hook(
                &server,
                "post-receive",
                "echo 'To create a merge request, visit:'; echo '  https://git.example.com/mira/storefront/-/merge_requests/new?merge_request%5Bsource_branch%5D=feature%2Fcheckout-shows-every-price-in-the-currency-of-the-customer-and-rounds-it-once'",
            )?;
            press(&mut app, &ctx, size, "Push 30 commits");
            wait_for(&mut app, &ctx, "Everything is on the server.");
            draw(&mut app, "done-")?;
            git(&["commit", "-q", "--amend", "--allow-empty", "-m", "Changed"])?;
            app.open_push(&ctx, shop.clone());
            wait_for(
                &mut app,
                &ctx,
                "The server has commits that this branch does not have.",
            );
            draw(&mut app, "behind-")?;
        }
    }
    Ok(())
}
