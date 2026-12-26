//! What looks like a key or password holds a commit and a push. Every key here is made up.
use super::commit_files::{now, place, press, shop, write};
use super::commits::{SIZE, wait_for};
use super::*;
use crate::workspace::fixture_git;
use std::fs;

fn key(end: &str) -> String {
    ["ghp_", "Zq7Rk2Wm9Xc4Vb8Nj3Lp6Tf1Hd5Gs0YaAb", end].concat()
}

/// The commit view with one chosen file that has two made-up keys.
fn chosen() -> Result<(tempfile::TempDir, PathBuf, App, Context)> {
    let (dir, shop, mut app, ctx) = shop()?;
    let text = format!("one\n{}\n{}\n", key("01"), key("02"));
    fs::write(shop.join("price list.txt"), text)?;
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    press(&mut app, &ctx, SIZE, "Review and commit…");
    press(&mut app, &ctx, SIZE, "Choose price list.txt");
    write(&mut app, &ctx, SIZE, "List prices");
    Ok((dir, shop, app, ctx))
}

const HELD: &str = "Nothing was committed. This looks like a key or password";
const PUSH_HELD: &str = "Not pushed. This looks like a key or password";

#[test]
fn a_commit_with_a_key_waits_for_a_second_button() -> Result<()> {
    let (_dir, shop, mut app, ctx) = chosen()?;
    let head = || fixture_git(&shop, &["rev-parse", "HEAD"]);
    let before = head()?;
    // The second click of a double-click never agrees to what nobody has read.
    let button = place(&mut app, &ctx, SIZE, "Commit 1 file");
    click(&mut app, &ctx, SIZE, button);
    click(&mut app, &ctx, SIZE, button);
    let out = wait_for(&mut app, &ctx, HELD);
    label_pos(&out, "price list.txt:2   GitHub token");
    label_pos(&out, "price list.txt:3   GitHub token");
    label_pos(&out, "Commit anyway");
    assert_eq!(head()?, before);

    // One is no secret, and the other is for a look first.
    let out = press(&mut app, &ctx, SIZE, "Not a secret");
    assert_eq!(count(&out, "Not a secret"), 1);
    let profile = fs::read_to_string(app.store.dir.join("secrets.json"))?;
    assert!(!profile.contains(&key("01")));
    let out = press(&mut app, &ctx, SIZE, "Dismiss");
    assert!(shows(&out, "Commit 1 file") && !shows(&out, HELD));
    press(&mut app, &ctx, SIZE, "Commit 1 file");
    let out = wait_for(&mut app, &ctx, HELD);
    assert_eq!(count(&out, "Not a secret"), 1);
    assert_eq!(head()?, before);
    ctx.input_mut(|i| i.time += 1.);
    press(&mut app, &ctx, SIZE, "Commit anyway");
    let out = wait_for(&mut app, &ctx, "Committed 1 file to main.");
    assert!(!shows(&out, HELD));
    assert_ne!(head()?, before);
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_commit_without_a_check_says_so_and_waits() -> Result<()> {
    let (_dir, shop, mut app, ctx) = chosen()?;
    // It fails only in the place where the check makes its own commit.
    let clean = "test -z \"$GIT_OBJECT_DIRECTORY\" && cat";
    for (key, value) in [("clean", clean), ("required", "true")] {
        fixture_git(&shop, &["config", &format!("filter.odd.{key}"), value])?;
    }
    fs::create_dir_all(shop.join(".git/info"))?;
    fs::write(shop.join(".git/info/attributes"), "*.txt filter=odd\n")?;
    press(&mut app, &ctx, SIZE, "Commit 1 file");
    let title = "Nothing was committed, because it could not be checked";
    let out = wait_for(&mut app, &ctx, title);
    label_pos(&out, "Not checked for keys and passwords");
    assert!(!shows(&out, HELD) && !shows(&out, "Not a secret"));
    ctx.input_mut(|i| i.time += 1.);
    press(&mut app, &ctx, SIZE, "Commit anyway");
    // The finished commit can be read, and that has both keys.
    let out = wait_for(&mut app, &ctx, "price list.txt:2   GitHub token");
    assert!(shows(&out, "Committed 1 file to main.") && !shows(&out, title));
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_key_from_a_hook_is_told_and_then_holds_the_push() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, shop, mut app, ctx) = shop()?;
    let git = |args: &[&str]| fixture_git(&shop, args);
    fixture_git(
        shop.parent().unwrap(),
        &["init", "-q", "--bare", "-b", "main", "server"],
    )?;
    git(&["remote", "add", "origin", "../server"])?;
    git(&["push", "-q", "origin", "main"])?;
    git(&["switch", "-qc", "totals"])?;
    let hook = shop.join(".git/hooks/pre-commit");
    let script = format!(
        "#!/bin/sh\necho {} > made.txt\ngit add made.txt\n",
        key("03")
    );
    fs::create_dir_all(hook.parent().unwrap())?;
    fs::write(&hook, script)?;
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755))?;
    app.refresh(&ctx, 0);
    wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
    press(&mut app, &ctx, SIZE, "Review and commit…");
    press(&mut app, &ctx, SIZE, "Choose price list.txt");
    write(&mut app, &ctx, SIZE, "List prices");
    press(&mut app, &ctx, SIZE, "Commit 1 file");
    let told = "This is in the commit and looks like a key. Take it out before you push";
    let out = wait_for(&mut app, &ctx, told);
    label_pos(&out, "made.txt:1   GitHub token");
    press(&mut app, &ctx, SIZE, "Close");

    let tip = |app: &mut App, name: &str| {
        now(app, &ctx, SIZE);
        fixture_git(&shop, &["ls-remote", "origin", name])
    };
    app.open_push(&ctx, shop.clone());
    wait_for(&mut app, &ctx, "New branch on origin   ·   1 commit");
    press(&mut app, &ctx, SIZE, "Push 1 commit");
    let out = wait_for(&mut app, &ctx, PUSH_HELD);
    let id = git(&["rev-parse", "HEAD"])?;
    label_pos(&out, &format!("{}   made.txt:1   GitHub token", &id[..7]));
    label_pos(&out, "Push anyway");
    assert_eq!(tip(&mut app, "totals")?, "");
    // Nothing holds it once the person has said so, and the commit view has let go of it too.
    let out = press(&mut app, &ctx, SIZE, "Not a secret");
    assert!(shows(&out, "Push 1 commit") && !shows(&out, "Push anyway"));
    press(&mut app, &ctx, SIZE, "Push 1 commit");
    wait_for(&mut app, &ctx, "Pushed 1 commit to origin/totals.");
    assert!(tip(&mut app, "totals")?.starts_with(&id));
    press(&mut app, &ctx, SIZE, "Close dialog");
    press(&mut app, &ctx, SIZE, "Review and commit…");
    assert!(!shows(&now(&mut app, &ctx, SIZE), told));
    Ok(())
}

/// A partial clone can lack files. The push says so and still has a way on.
#[test]
fn what_nobody_could_check_is_said_and_can_be_pushed_all_the_same() -> Result<()> {
    let (_dir, shop, mut app, ctx) = shop()?;
    let git = |args: &[&str]| fixture_git(&shop, args);
    let above = shop.parent().unwrap();
    fixture_git(above, &["init", "-q", "--bare", "-b", "main", "server"])?;
    git(&["remote", "add", "origin", "../server"])?;
    git(&["push", "-q", "origin", "main"])?;
    git(&["switch", "-qc", "totals"])?;
    fs::write(shop.join("far.txt"), "far away\n")?;
    git(&["add", "far.txt"])?;
    git(&["commit", "-qm", "Far"])?;
    // As a partial clone has it, but here the server has the file already.
    git(&["push", "-q", "origin", "totals:refs/keep/totals"])?;
    let blob = git(&["rev-parse", "HEAD:far.txt"])?;
    let file = shop.join(".git/objects").join(&blob[..2]).join(&blob[2..]);
    let aside = above.join("aside");
    fs::rename(&file, &aside)?;
    app.open_push(&ctx, shop.clone());
    wait_for(&mut app, &ctx, "New branch on origin   ·   1 commit");
    press(&mut app, &ctx, SIZE, "Push 1 commit");
    let out = wait_for(&mut app, &ctx, "Not checked for keys and passwords");
    let id = git(&["rev-parse", "HEAD"])?;
    let row = format!("Commit {}: far.txt is not in this clone.", &id[..7]);
    label_pos(&out, &row);
    assert!(!shows(&out, PUSH_HELD));
    // Asking again also checks again, since the file could be here by now.
    press(&mut app, &ctx, SIZE, "Ask the server again");
    wait_for(&mut app, &ctx, "Push 1 commit");
    let deadline = Instant::now() + Duration::from_secs(120);
    while app.pushes[&shop].asks() {
        assert!(Instant::now() < deadline, "the server never answered");
        now(&mut app, &ctx, SIZE);
        thread::sleep(Duration::from_millis(5));
    }
    press(&mut app, &ctx, SIZE, "Push 1 commit");
    wait_for(&mut app, &ctx, &row);
    fs::rename(&aside, &file)?;
    ctx.input_mut(|i| i.time += 1.);
    press(&mut app, &ctx, SIZE, "Push anyway");
    wait_for(&mut app, &ctx, "Pushed 1 commit to origin/totals.");
    Ok(())
}

type Draw<'a> = &'a mut dyn FnMut(&mut App, &str, [u32; 2]) -> Result<()>;

// Rendered by `previews` with INITD_SHOTS=leaks-dark,leaks-push-dark and so on.
pub(super) fn shots(draw: Draw) -> Result<()> {
    use crate::store::Scheme::{Dark, Light};
    for (theme, scheme) in [("dark", Dark), ("light", Light)] {
        for (kind, size) in [("", [1250, 800]), ("-small", [790, 570])] {
            let (_dir, shop, mut app, ctx) = chosen()?;
            let mut draw =
                |app: &mut App, name: &str| draw(app, &format!("leaks-{name}{theme}{kind}"), size);
            app.desk.appearance.scheme = scheme;
            press(&mut app, &ctx, size, "Commit 1 file");
            wait_for(&mut app, &ctx, HELD);
            draw(&mut app, "")?;
            let long = "packages/checkout/src/currency/rounding/prices-of-every-country.test.ts";
            fs::create_dir_all(shop.join(long).parent().unwrap())?;
            let all: String = (10..99).map(|n| key(&format!("{n}\n"))).collect();
            fs::write(shop.join(long), all)?;
            fixture_git(&shop, &["add", "price list.txt", long])?;
            fixture_git(&shop, &["commit", "-qm", "List prices"])?;
            press(&mut app, &ctx, size, "Close");
            let above = shop.parent().unwrap();
            fixture_git(above, &["init", "-q", "--bare", "-b", "main", "server"])?;
            fixture_git(&shop, &["remote", "add", "origin", "../server"])?;
            fixture_git(&shop, &["switch", "-qc", "prices"])?;
            app.open_push(&ctx, shop.clone());
            let n = fixture_git(&shop, &["rev-list", "--count", "HEAD"])?;
            wait_for(&mut app, &ctx, &format!("Push {n} commits"));
            press(&mut app, &ctx, size, &format!("Push {n} commits"));
            wait_for(&mut app, &ctx, PUSH_HELD);
            draw(&mut app, "push-")?;
        }
    }
    Ok(())
}
