//! Pull requests in the Push view, with stand-ins for the tools and a folder for the server.
use super::commit_files::{now, place, press, twice};
use super::commits::{SIZE, wait_for};
use super::pushes::served;
use super::*;
use crate::workspace::{
    fixture_git,
    host::{
        Tools,
        tests::{sent, tool},
    },
};
use serde_json::{Value, json};
use std::fs;

const GITHUB: &str = "git@github.com:mira/shop.git";

/// A pushed branch with one commit of its own, on a host with this address.
fn pushed(address: &str) -> Result<(tempfile::TempDir, PathBuf, App, Context)> {
    let (dir, shop, _, app, ctx) = served()?;
    let git = |args: &[&str]| fixture_git(&shop, args);
    git(&["config", "initd.server", "../server"])?;
    git(&["push", "-q", "origin", "main"])?;
    git(&["remote", "set-url", "origin", address])?;
    git(&["switch", "-qc", "totals"])?;
    git(&[
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "Round totals once",
        "-m",
        "Not twice.",
    ])?;
    git(&["push", "-q", "../server", "totals"])?;
    Ok((dir, shop, app, ctx))
}

fn repo(name: &str, parent: Value) -> Value {
    json!({ "id": 1, "full_name": name, "html_url": format!("https://github.com/{name}"),
        "default_branch": "main", "parent": parent })
}
fn pull(state: &str, sha: &str) -> Value {
    json!({ "number": 42, "title": "Round totals once", "state": state, "draft": false,
        "html_url": "https://github.com/acme/shop/pull/42", "closed_at": "2026-12-01T10:00:00Z",
        "merged_at": if state == "closed" { json!("2026-12-01T10:00:00Z") } else { Value::Null },
        "base": { "ref": "main", "repo": { "full_name": "acme/shop" } },
        "head": { "ref": "totals", "sha": sha, "repo": { "full_name": "mira/shop" } } })
}
const FORK: &str = "GET github.com repos/mira/shop";
const THERE: &str = "GET github.com repos/acme/shop/pulls?state=all&per_page=50&head=mira%3Atotals";
const HERE: &str = "GET github.com repos/mira/shop/pulls?state=all&per_page=50&head=mira%3Atotals";
const MAKE: &str = "POST github.com repos/acme/shop/pulls";

/// `gh` for a fork of acme/shop.
fn gh(app: &mut App, dir: &Path, mut answers: Vec<(&str, i32, Value)>) -> Result<PathBuf> {
    answers.push((FORK, 0, repo("mira/shop", repo("acme/shop", Value::Null))));
    answers.push((HERE, 0, json!([])));
    let gh = tool(dir, "gh", &["github.com"], answers)?;
    app.tools = Some(Tools {
        gh: Some(gh.clone()),
        glab: None,
    });
    Ok(gh)
}

/// Click it and give the address that a browser gets.
fn opens(app: &mut App, ctx: &Context, name: &str) -> Option<String> {
    let at = place(app, ctx, SIZE, name);
    let t = ctx.input(|i| i.time);
    let press = frame(app, ctx, SIZE, t + 0.1, vec![primary(at, true)]);
    let up = frame(app, ctx, SIZE, t + 0.2, vec![primary(at, false)]);
    let mut all = vec![press, up];
    // The text is checked first.
    let deadline = Instant::now() + Duration::from_secs(120);
    while !app.ready_to_exit() {
        assert!(Instant::now() < deadline, "Timed out");
        thread::sleep(Duration::from_millis(5));
        let t = ctx.input(|i| i.time);
        all.push(render(app, ctx, SIZE, t + 0.04));
    }
    let all = all.into_iter().flat_map(|out| out.platform_output.commands);
    let mut links = all.filter_map(|command| match command {
        egui::OutputCommand::OpenUrl(open) => Some(open.url),
        _ => None,
    });
    links.next()
}

fn fill(app: &mut App, ctx: &Context, field: &str, text: &str) {
    press(app, ctx, SIZE, field);
    frame(app, ctx, SIZE, ctx.input(|i| i.time) + 0.1, typed(text));
}

#[test]
fn a_pull_request_is_created_only_by_the_button_and_with_what_the_fields_say() -> Result<()> {
    let (dir, shop, mut app, ctx) = pushed(GITHUB)?;
    let head = fixture_git(&shop, &["rev-parse", "HEAD"])?;
    let answers = vec![(THERE, 0, json!([])), (MAKE, 0, pull("open", &head))];
    let gh = gh(&mut app, dir.path(), answers)?;
    app.open_push(&ctx, shop.clone());
    let out = wait_for(&mut app, &ctx, "Create pull request");
    label_pos(&out, "GitHub on github.com as mira");
    assert!(!shows(&out, "Not checked for keys"));
    fill(&mut app, &ctx, "Title", ", tested");
    press(&mut app, &ctx, SIZE, "Draft");
    let secrets = "Through workflows they may also reach the fork's secrets.";
    let tick = "Let maintainers of acme/shop push to this branch";
    assert!(!shows(&now(&mut app, &ctx, SIZE), secrets));
    label_pos(&press(&mut app, &ctx, SIZE, tick), secrets);
    assert!(sent(&gh).is_empty());
    press(&mut app, &ctx, SIZE, "Create pull request");
    wait_for(&mut app, &ctx, "Open #42");
    let bodies = sent(&gh);
    let [(to, body)] = &bodies[..] else {
        panic!("{bodies:?}");
    };
    assert_eq!(to, MAKE);
    assert_eq!(body["title"], "Round totals once, tested");
    assert_eq!(body["body"], "Not twice.");
    assert_eq!(
        (&body["draft"], &body["base"]),
        (&json!(true), &json!("main"))
    );
    assert_eq!(body["maintainer_can_modify"], true);
    // The form is gone, and the page is one click away.
    assert!(!shows(&now(&mut app, &ctx, SIZE), "Create pull request"));
    let link = opens(&mut app, &ctx, "Open #42");
    assert_eq!(
        link.as_deref(),
        Some("https://github.com/acme/shop/pull/42")
    );
    // Another branch has none.
    fixture_git(&shop, &["switch", "-qc", "next"])?;
    fixture_git(&shop, &["push", "-q", "../server", "next"])?;
    app.open_push(&ctx, shop);
    let out = wait_for(&mut app, &ctx, "Open on GitHub");
    assert!(!mentions(&out, "#42"));
    Ok(())
}

/// They could change the workflows of the fork, and those can read its secrets.
#[test]
fn the_tick_for_maintainers_is_off_at_first() -> Result<()> {
    let (dir, shop, mut app, ctx) = pushed(GITHUB)?;
    let head = fixture_git(&shop, &["rev-parse", "HEAD"])?;
    let answers = vec![(THERE, 0, json!([])), (MAKE, 0, pull("open", &head))];
    let gh = gh(&mut app, dir.path(), answers)?;
    app.open_push(&ctx, shop);
    wait_for(&mut app, &ctx, "Create pull request");
    press(&mut app, &ctx, SIZE, "Create pull request");
    wait_for(&mut app, &ctx, "Open #42");
    assert_eq!(sent(&gh)[0].1["maintainer_can_modify"], false);
    Ok(())
}

/// Hold the real result until the test has exercised the app with a pending request.
fn create_and_hold(app: &mut App, ctx: &Context) -> Result<Message> {
    let (tx, rx) = std::sync::mpsc::channel();
    let original = std::mem::replace(&mut app.tx, tx);
    press(app, ctx, SIZE, "Create pull request");
    app.tx = original;
    loop {
        match rx.recv_timeout(Duration::from_secs(30))? {
            done @ Message::Requested(..) => return Ok(done),
            other => app.tx.send(other)?,
        }
    }
}

#[test]
fn a_move_waits_for_the_answer_about_a_pull_request_in_a_subfolder() -> Result<()> {
    let (dir, shop, mut app, ctx) = pushed(GITHUB)?;
    let temporary = crate::workspace::loose::create(&app.store.dir)?;
    let repo = temporary.join("storefront");
    fs::rename(shop.with_file_name("server"), temporary.join("server"))?;
    fs::rename(&shop, &repo)?;
    app.desk.session_mut().folders = vec![temporary.clone()];
    app.refresh(&ctx, 0);
    let head = fixture_git(&repo, &["rev-parse", "HEAD"])?;
    let gh = gh(
        &mut app,
        dir.path(),
        vec![(THERE, 0, json!([])), (MAKE, 0, pull("open", &head))],
    )?;
    app.open_push(&ctx, repo.clone());
    wait_for(&mut app, &ctx, "Create pull request");
    let answer = create_and_hold(&mut app, &ctx)?;
    press(&mut app, &ctx, SIZE, "Close dialog");
    assert!(app.pushes[&repo].asking_host() && !app.ready_to_exit());
    let to = model::normalise(dir.path())?.join("kept");
    let result = app.keep_in(&ctx, to.clone(), true);
    wait_while(&mut app, &ctx, |app| app.keeping.is_some());
    app.tx.send(answer)?;
    app.messages(&ctx);
    assert!(
        app.ready_to_exit(),
        "The answer must release the pending request"
    );
    assert!(result.unwrap_err().to_string().contains("request"));
    assert!(repo.join(".git").exists() && !to.exists());
    assert_eq!(sent(&gh).len(), 1);
    app.keep_in(&ctx, to.clone(), true)?;
    wait_while(&mut app, &ctx, |app| app.keeping.is_some());
    assert!(to.join("storefront/.git").exists() && !temporary.exists());
    assert!(!app.pushes[&to.join("storefront")].asking_host() && app.ready_to_exit());
    Ok(())
}

#[test]
fn an_answer_is_told_after_the_view_is_closed_and_the_window_waits_for_it() -> Result<()> {
    let (dir, shop, mut app, ctx) = pushed(GITHUB)?;
    let refused = json!({ "message": "No commits between main and totals" });
    let answers = vec![(THERE, 0, json!([])), (MAKE, 422, refused)];
    gh(&mut app, dir.path(), answers)?;
    app.open_push(&ctx, shop.clone());
    wait_for(&mut app, &ctx, "Create pull request");
    let answer = create_and_hold(&mut app, &ctx)?;
    assert!(!app.ready_to_exit());
    press(&mut app, &ctx, SIZE, "Close dialog");
    app.tx.send(answer)?;
    wait_while(&mut app, &ctx, |app| !app.ready_to_exit());
    assert!(
        app.notice.contains("No pull request was created."),
        "{}",
        app.notice
    );
    assert!(
        app.notice.contains("No commits between main and totals"),
        "{}",
        app.notice
    );

    // The notice can lie over the button.
    press(&mut app, &ctx, SIZE, "Dismiss");
    // The person wrote a text, and it is still there for the next try.
    app.open_push(&ctx, shop.clone());
    let out = wait_for(&mut app, &ctx, "Create pull request");
    assert!(mentions(&out, "No commits between main and totals"));

    // An answer for one branch is never shown at another one.
    let answer = create_and_hold(&mut app, &ctx)?;
    assert!(!app.ready_to_exit());
    fixture_git(&shop, &["switch", "-qc", "next"])?;
    fixture_git(&shop, &["push", "-q", "../server", "next"])?;
    press(&mut app, &ctx, SIZE, "Close dialog");
    app.notice.clear();
    app.open_push(&ctx, shop.clone());
    app.tx.send(answer)?;
    wait_while(&mut app, &ctx, |app| app.notice.is_empty());
    assert!(
        app.notice
            .starts_with("totals of storefront: No pull request"),
        "{}",
        app.notice
    );
    app.notice.clear();
    // The stand-in knows nothing about that branch.
    let out = wait_for(&mut app, &ctx, "Open on GitHub");
    assert!(!mentions(&out, "No commits between"));
    Ok(())
}

#[test]
fn the_chosen_target_stays_when_others_appear() -> Result<()> {
    let (_dir, shop, mut app, ctx) = pushed(GITHUB)?;
    let add = |name: &str| {
        let address = format!("git@github.com:{name}/shop.git");
        fixture_git(&shop, &["remote", "add", name, &address])
    };
    add("team")?;
    app.open_push(&ctx, shop.clone());
    wait_for(&mut app, &ctx, "Open on GitHub");
    press(&mut app, &ctx, SIZE, "team/shop");
    add("upstream")?;
    app.open_push(&ctx, shop.clone());
    wait_for(&mut app, &ctx, "upstream/shop");
    let link = opens(&mut app, &ctx, "Open on GitHub").unwrap();
    assert!(link.starts_with("https://github.com/team/shop/"), "{link}");
    Ok(())
}

#[test]
fn a_line_that_gitlab_would_run_is_named() -> Result<()> {
    let (_dir, shop, mut app, ctx) = pushed("git@gitlab.com:mira/shop.git")?;
    app.open_push(&ctx, shop);
    let out = wait_for(&mut app, &ctx, "Open on GitLab");
    assert!(!mentions(&out, "will run"));
    fill(&mut app, &ctx, "Description", "\n/target_branch production");
    let out = now(&mut app, &ctx, SIZE);
    label_pos(&out, "GitLab will run /target_branch production");
    Ok(())
}

#[test]
fn another_remote_with_the_same_commit_gets_its_own_look() -> Result<()> {
    let (dir, shop, mut app, ctx) = pushed(GITHUB)?;
    gh(&mut app, dir.path(), vec![(THERE, 0, json!([]))])?;
    app.open_push(&ctx, shop.clone());
    wait_for(&mut app, &ctx, "Create pull request");
    let other = "git@github.com:acme/other.git";
    fixture_git(&shop, &["remote", "set-url", "origin", other])?;
    // As after a push: only the server is asked again.
    app.pushes.get_mut(&shop).unwrap().look_again(&ctx, &shop);
    let out = wait_for(&mut app, &ctx, "Open on GitHub");
    label_pos(&out, "github.com:acme/other");
    assert!(!shows(&out, "Create pull request") && !mentions(&out, "acme/shop"));
    Ok(())
}

#[test]
fn a_pull_request_from_another_branch_is_not_taken_for_this_one() -> Result<()> {
    let (dir, shop, mut app, ctx) = pushed(GITHUB)?;
    let head = fixture_git(&shop, &["rev-parse", "HEAD"])?;
    let mut other = pull("open", &head);
    other["head"]["repo"]["full_name"] = "acme/shop".into();
    gh(
        &mut app,
        dir.path(),
        vec![(THERE, 0, json!([])), (MAKE, 0, other)],
    )?;
    app.open_push(&ctx, shop);
    wait_for(&mut app, &ctx, "Create pull request");
    press(&mut app, &ctx, SIZE, "Create pull request");
    wait_for(
        &mut app,
        &ctx,
        "#42 is not from this branch and commit. Check it.",
    );
    let link = opens(&mut app, &ctx, "Open #42");
    assert_eq!(
        link.as_deref(),
        Some("https://github.com/acme/shop/pull/42")
    );
    assert!(!shows(&now(&mut app, &ctx, SIZE), "Create pull request"));
    Ok(())
}

#[test]
fn a_lost_answer_is_looked_up_before_the_next_try() -> Result<()> {
    let (dir, shop, mut app, ctx) = pushed(GITHUB)?;
    let answers = vec![
        (THERE, 0, json!([])),
        (THERE, 1, Value::Null),
        (THERE, 0, json!([pull("open", "1")])),
        (MAKE, 1, Value::Null),
    ];
    gh(&mut app, dir.path(), answers)?;
    app.open_push(&ctx, shop.clone());
    wait_for(&mut app, &ctx, "Create pull request");
    press(&mut app, &ctx, SIZE, "Create pull request");
    wait_for(
        &mut app,
        &ctx,
        "initd does not know whether the pull request was created.",
    );
    wait_for(&mut app, &ctx, "Open #42");
    assert!(!shows(&now(&mut app, &ctx, SIZE), "Create pull request"));
    Ok(())
}

#[test]
fn a_merged_one_is_over_once_the_branch_has_more() -> Result<()> {
    let (dir, shop, mut app, ctx) = pushed(GITHUB)?;
    let head = fixture_git(&shop, &["rev-parse", "HEAD"])?;
    gh(
        &mut app,
        dir.path(),
        vec![(THERE, 0, json!([pull("closed", &head)]))],
    )?;
    app.open_push(&ctx, shop.clone());
    let out = wait_for(&mut app, &ctx, "merged on 2026-12-01");
    assert!(!shows(&out, "Create pull request"));
    fixture_git(&shop, &["commit", "-q", "--allow-empty", "-m", "More"])?;
    app.open_push(&ctx, shop.clone());
    wait_for(&mut app, &ctx, "Push first to open a pull request.");
    fixture_git(&shop, &["push", "-q", "../server", "totals"])?;
    app.open_push(&ctx, shop.clone());
    let out = wait_for(&mut app, &ctx, "Create pull request");
    label_pos(&out, "merged on 2026-12-01");
    // The branch that others go into has none.
    fixture_git(&shop, &["switch", "-q", "main"])?;
    app.open_push(&ctx, shop.clone());
    let out = wait_for(&mut app, &ctx, "Everything is on the server.");
    assert!(!mentions(&out, "pull request") && !mentions(&out, "GitHub"));
    Ok(())
}

/// The answer about pull requests can come while someone clicks.
#[test]
fn push_stays_in_its_place_and_no_click_is_lost() -> Result<()> {
    let folder = "../server";
    for (address, trouble) in [(GITHUB, false), (GITHUB, true), (folder, false)] {
        let (dir, shop, mut app, ctx) = pushed(address)?;
        let head = fixture_git(&shop, &["rev-parse", "HEAD"])?;
        let there = match trouble {
            true => (THERE, 500, json!({ "message": "Broken\n".repeat(9) })),
            false => (THERE, 0, json!([pull("open", &head)])),
        };
        let gh = gh(&mut app, dir.path(), vec![there])?;
        let go = dir.path().join("go");
        let wait = format!(
            "import json, os, sys, time\nwhile not os.path.exists({:?}): time.sleep(0.01)\n",
            go.to_str().unwrap()
        );
        let script = fs::read_to_string(&gh)?;
        fs::write(&gh, script.replace("import json, os, sys\n", &wait))?;
        fixture_git(&shop, &["commit", "-q", "--allow-empty", "-m", "More"])?;
        app.open_push(&ctx, shop.clone());
        let button = "Push 1 commit";
        wait_for(&mut app, &ctx, button);
        let at = place(&mut app, &ctx, SIZE, button);

        let t = ctx.input(|i| i.time);
        frame(&mut app, &ctx, SIZE, t + 0.1, vec![primary(at, true)]);
        fs::write(&go, "")?;
        let deadline = Instant::now() + Duration::from_secs(120);
        loop {
            // No time passes for the click.
            let out = frame(&mut app, &ctx, SIZE, t + 0.11, vec![]);
            let done = match address {
                GITHUB if trouble => shows(&out, "github.com did not answer as expected"),
                GITHUB => shows(&out, "Open #42"),
                _ => app.pushes[&shop].answered(),
            };
            if done {
                break;
            }
            assert!(Instant::now() < deadline, "Timed out");
            thread::sleep(Duration::from_millis(5));
        }
        for _ in 0..3 {
            frame(&mut app, &ctx, SIZE, t + 0.12, vec![]);
        }
        frame(&mut app, &ctx, SIZE, t + 0.2, vec![primary(at, false)]);
        assert!(app.pushes[&shop].running(), "{address}: the click was lost");
        wait_for(&mut app, &ctx, "Pushed 1 commit to origin/totals.");

        // Nor does it move in a small window, where the list is long.
        for n in 0..30 {
            let text = format!("Commit {n}");
            fixture_git(&shop, &["commit", "-q", "--allow-empty", "-m", &text])?;
        }
        for size in [SIZE, [790, 570], [600, 420]] {
            fs::remove_file(&go)?;
            app.open_push(&ctx, shop.clone());
            let button = "Push 30 commits";
            wait_for(&mut app, &ctx, button);
            now(&mut app, &ctx, size);
            let before = place(&mut app, &ctx, size, button);
            fs::write(&go, "")?;
            let deadline = Instant::now() + Duration::from_secs(120);
            while !app.pushes[&shop].answered() {
                assert!(Instant::now() < deadline, "Timed out");
                now(&mut app, &ctx, size);
            }
            let after = place(&mut app, &ctx, size, button);
            assert_eq!(before, after, "{address} {size:?}");
            press(&mut app, &ctx, SIZE, "Close dialog");
        }
    }
    Ok(())
}

#[test]
fn a_host_that_nobody_knows_gets_its_page_after_the_person_says_what_it_is() -> Result<()> {
    let (_dir, shop, mut app, ctx) = pushed("ssh://git@git.example.com:2222/mira/shop.git")?;
    app.open_push(&ctx, shop.clone());
    wait_for(&mut app, &ctx, "What runs on git.example.com?");
    press(&mut app, &ctx, SIZE, "Gitea");
    wait_for(&mut app, &ctx, "Gitea on git.example.com");
    // Nothing opens before the address of the pages is right.
    assert!(!shows(&now(&mut app, &ctx, SIZE), "Open on Gitea"));
    press(&mut app, &ctx, SIZE, "Use this address");
    wait_for(&mut app, &ctx, "Open on Gitea");
    let link = opens(&mut app, &ctx, "Open on Gitea").unwrap();
    let start = "https://git.example.com/mira/shop/compare/main...totals?expand=1&title=Round";
    assert!(link.starts_with(start), "{link}");
    // The answer is for the host and outlives the app, and it can be changed.
    let saved = serde_json::to_string(&app.desk)?;
    app.desk = serde_json::from_str(&saved)?;
    app.open_push(&ctx, shop.clone());
    wait_for(&mut app, &ctx, "Open on Gitea");
    press(&mut app, &ctx, SIZE, "Change");
    press(&mut app, &ctx, SIZE, "Forgejo");
    // The first address may have been wrong too.
    wait_for(&mut app, &ctx, "Use this address");
    press(&mut app, &ctx, SIZE, "Use this address");
    wait_for(&mut app, &ctx, "Open on Forgejo");
    let link = opens(&mut app, &ctx, "Open on Forgejo");
    assert_eq!(
        link.as_deref(),
        Some("https://git.example.com/mira/shop/compare/main...totals")
    );
    press(&mut app, &ctx, SIZE, "Change");
    press(&mut app, &ctx, SIZE, "Something else");
    wait_for(&mut app, &ctx, "Open git.example.com");
    let link = opens(&mut app, &ctx, "Open git.example.com");
    assert_eq!(link.as_deref(), Some("https://git.example.com/mira/shop"));
    Ok(())
}

#[test]
fn a_missing_or_signed_out_tool_is_explained_and_the_browser_stays() -> Result<()> {
    let (dir, shop, mut app, ctx) = pushed(GITHUB)?;
    app.tools = Some(Tools::default());
    app.open_push(&ctx, shop.clone());
    let out = wait_for(&mut app, &ctx, "Open on GitHub");
    assert!(mentions(&out, "Install gh to create it here."));
    let link = opens(&mut app, &ctx, "Open on GitHub").unwrap();
    assert!(
        link.starts_with("https://github.com/mira/shop/compare/main...totals?"),
        "{link}"
    );
    let gh = tool(dir.path(), "gh", &[], vec![])?;
    app.tools.as_mut().unwrap().gh = Some(gh);
    app.open_push(&ctx, shop.clone());
    let out = wait_for(&mut app, &ctx, "gh auth login --hostname github.com");
    label_pos(&out, "Open on GitHub");
    Ok(())
}

#[test]
fn a_key_in_the_text_stays_here_until_the_person_agrees() -> Result<()> {
    // Made up, and in parts so that no check reports this file.
    let token = |end: &str| ["ghp_", "Zq7Rk2Wm9Xc4Vb8Nj3Lp6Tf1Hd5Gs0YaAb", end].concat();
    let (dir, shop, mut app, ctx) = pushed(GITHUB)?;
    let answers = vec![(THERE, 0, json!([])), (MAKE, 0, pull("open", "1"))];
    let gh = gh(&mut app, dir.path(), answers)?;
    let held = "This looks like a key or password";
    app.open_push(&ctx, shop.clone());
    wait_for(&mut app, &ctx, "Create pull request");
    fill(&mut app, &ctx, "Title", &format!(" {}", token("01")));
    fill(&mut app, &ctx, "Description", &format!("\n{}", token("02")));
    let out = twice(&mut app, &ctx, "Create pull request", "Create anyway");
    label_pos(&out, held);
    label_pos(&out, "title   GitHub token");
    label_pos(&out, "description, line 2   GitHub token");
    label_pos(&out, "Create anyway");
    assert!(sent(&gh).is_empty());
    let out = press(&mut app, &ctx, SIZE, "Not a secret");
    assert_eq!(count(&out, "Not a secret"), 1);
    // Agreeing counts for exactly this text.
    press(&mut app, &ctx, SIZE, "Title");
    let t = ctx.input(|i| i.time);
    frame(&mut app, &ctx, SIZE, t + 0.1, vec![key(Key::End)]);
    frame(&mut app, &ctx, SIZE, t + 0.2, typed("."));
    assert!(!shows(&now(&mut app, &ctx, SIZE), "Create anyway"));
    press(&mut app, &ctx, SIZE, "Create pull request");
    wait_for(&mut app, &ctx, held);
    assert!(sent(&gh).is_empty());
    ctx.input_mut(|i| i.time += 1.);
    press(&mut app, &ctx, SIZE, "Create anyway");
    wait_for(&mut app, &ctx, "Open #42");
    assert_eq!(sent(&gh).len(), 1);
    Ok(())
}

#[test]
fn no_key_gets_into_an_address_for_the_browser_unasked() -> Result<()> {
    let key = ["ghp_", "Zq7Rk2Wm9Xc4Vb8Nj3Lp6Tf1Hd5Gs0YaAb03"].concat();
    let (_dir, shop, mut app, ctx) = pushed(GITHUB)?;
    app.tools = Some(Tools::default());
    app.open_push(&ctx, shop.clone());
    wait_for(&mut app, &ctx, "Open on GitHub");
    fill(&mut app, &ctx, "Title", &format!(" {key}"));
    // Neither click of a double-click opens it.
    let at = place(&mut app, &ctx, SIZE, "Open on GitHub");
    for _ in 0..2 {
        let t = ctx.input(|i| i.time);
        for (after, down) in [(0.03, true), (0.06, false)] {
            let out = frame(&mut app, &ctx, SIZE, t + after, vec![primary(at, down)]);
            let mut all = out.platform_output.commands.iter();
            assert!(!all.any(|c| matches!(c, egui::OutputCommand::OpenUrl(_))));
        }
    }
    wait_for(&mut app, &ctx, "title   GitHub token");
    ctx.input_mut(|i| i.time += 1.);
    let link = opens(&mut app, &ctx, "Open anyway").unwrap();
    assert!(link.contains(&key), "{link}");
    // It is no secret after all.
    press(&mut app, &ctx, SIZE, "Not a secret");
    let link = opens(&mut app, &ctx, "Open on GitHub").unwrap();
    assert!(link.contains(&key), "{link}");
    Ok(())
}

#[test]
fn a_text_for_the_browser_is_checked_without_holding_up_the_window() -> Result<()> {
    let (_dir, shop, mut app, ctx) = pushed(GITHUB)?;
    app.tools = Some(Tools::default());
    app.open_push(&ctx, shop);
    wait_for(&mut app, &ctx, "Open on GitHub");
    fill(&mut app, &ctx, "Description", &" word".repeat(2000));
    let at = place(&mut app, &ctx, SIZE, "Open on GitHub");
    let t = ctx.input(|i| i.time);
    frame(&mut app, &ctx, SIZE, t + 0.1, vec![primary(at, true)]);
    let out = frame(&mut app, &ctx, SIZE, t + 0.2, vec![primary(at, false)]);
    // The click only starts it.
    assert!(!app.ready_to_exit());
    assert!(out.platform_output.commands.is_empty());
    let long = "Too long for the address. Copy the description.";
    wait_for(&mut app, &ctx, long);
    let link = opens(&mut app, &ctx, "Open on GitHub").unwrap();
    assert!(!link.contains("word"), "{link}");
    Ok(())
}

// Rendered by `previews` with INITD_SHOTS=request-dark and so on.
pub(super) fn shots(draw: provider_messages::Draw) -> Result<()> {
    use crate::store::Scheme::{Dark, Light};
    for (theme, scheme) in [("dark", Dark), ("light", Light)] {
        for (kind, size) in [("", [1250, 800]), ("-small", [790, 570])] {
            let mut draw = |app: &mut App, name: &str| {
                draw(app, &format!("request-{name}{theme}{kind}"), size)
            };
            let (dir, shop, mut app, ctx) = pushed(GITHUB)?;
            app.desk.appearance.scheme = scheme;
            let head = fixture_git(&shop, &["rev-parse", "HEAD"])?;
            let refused = json!({ "message": "Validation Failed",
                "errors": [{ "message": "No commits between main and totals" }] });
            let answers = vec![
                (THERE, 0, json!([])),
                (THERE, 0, json!([])),
                (THERE, 0, json!([pull("open", &head)])),
                (MAKE, 422, refused),
                (MAKE, 0, pull("open", &head)),
            ];
            gh(&mut app, dir.path(), answers)?;
            app.open_push(&ctx, shop.clone());
            wait_for(&mut app, &ctx, "Create pull request");
            draw(&mut app, "")?;
            fill(&mut app, &ctx, "Title", " and only once");
            let tick = "Let maintainers of acme/shop push to this branch";
            press(&mut app, &ctx, SIZE, tick);
            press(&mut app, &ctx, SIZE, "Create pull request");
            wait_for(&mut app, &ctx, "No pull request was created.");
            draw(&mut app, "refused-")?;
            press(&mut app, &ctx, SIZE, "Create pull request");
            wait_for(&mut app, &ctx, "Open #42");
            draw(&mut app, "done-")?;
            fixture_git(&shop, &["commit", "-q", "--allow-empty", "-m", "Say why"])?;
            app.open_push(&ctx, shop.clone());
            wait_for(&mut app, &ctx, "Open #42");
            draw(&mut app, "more-")?;
            fixture_git(&shop, &["push", "-q", "../server", "totals"])?;

            let signed_out = tool(dir.path(), "gh", &[], vec![])?;
            app.tools.as_mut().unwrap().gh = Some(signed_out);
            app.open_push(&ctx, shop.clone());
            wait_for(&mut app, &ctx, "Open on GitHub");
            draw(&mut app, "browser-")?;
            let key = ["ghp_", "Zq7Rk2Wm9Xc4Vb8Nj3Lp6Tf1Hd5Gs0YaAb04"].concat();
            fill(&mut app, &ctx, "Title", &format!(" {key}"));
            fill(&mut app, &ctx, "Description", &format!("\n{key}"));
            press(&mut app, &ctx, SIZE, "Open on GitHub");
            wait_for(&mut app, &ctx, "title   GitHub token");
            draw(&mut app, "held-")?;

            let long = "feature/checkout-shows-every-price-in-the-currency-of-the-customer-and-rounds-it-once";
            fixture_git(&shop, &["switch", "-qc", long])?;
            fixture_git(&shop, &["push", "-q", "../server", long])?;
            let address = "ssh://git@git.example.com:2222/mira/shop.git";
            fixture_git(&shop, &["remote", "set-url", "origin", address])?;
            app.open_push(&ctx, shop.clone());
            wait_for(&mut app, &ctx, "What runs on git.example.com?");
            draw(&mut app, "ask-")?;
            press(&mut app, &ctx, SIZE, "Bitbucket Data Center");
            wait_for(&mut app, &ctx, "Use this address");
            draw(&mut app, "web-")?;
            press(&mut app, &ctx, SIZE, "Use this address");
            wait_for(&mut app, &ctx, "Open on Bitbucket Data Center");
            draw(&mut app, "plain-")?;
        }
    }
    Ok(())
}
