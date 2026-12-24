//! What one reply changed on disk.
use super::background::{idle, send, until};
use super::commit_files::press;
use super::commits::{SIZE, changes, wait_for};
use super::*;
use crate::{
    engine::tests::Fixture,
    workspace::{fixture_git, turns},
};
use anyhow::Context as _;
use std::{collections::BTreeMap, fs};

/// The project of `changes`, with work that is not committed, and a stand-in for both CLIs.
fn shop() -> Result<(Fixture, tempfile::TempDir, PathBuf, App, Context)> {
    let f = Fixture::new()?;
    let (dir, shop, mut app, ctx) = changes()?;
    app.setup.info = f.providers.clone();
    ctx.enable_accesskit();
    Ok((f, dir, shop, app, ctx))
}

/// A turn that does this in the first folder.
fn run(app: &mut App, ctx: &Context, p: Provider, script: &str) -> Result<()> {
    send(app, ctx, p, &format!("sh {script}"))?;
    until(app, ctx, idle);
    Ok(())
}

fn last(app: &App) -> Option<model::Changes> {
    app.desk.session().history.last().unwrap().changes.clone()
}

fn sums(app: &App) -> Option<[usize; 3]> {
    last(app).map(|c| [c.files, c.added, c.removed])
}

/// Every file with its content and time.
fn all(dir: &Path) -> BTreeMap<PathBuf, (Vec<u8>, std::time::SystemTime)> {
    let files = walkdir::WalkDir::new(dir).into_iter().flatten();
    files
        .filter(|e| e.file_type().is_file())
        .map(|e| {
            let changed = e.metadata().unwrap().modified().unwrap();
            let path = e.into_path();
            (path.clone(), (fs::read(path).unwrap(), changed))
        })
        .collect()
}

/// Status, name and lines of everything that a reply shows.
fn shown(store: &Path, changes: &model::Changes) -> Result<Vec<(String, String, String)>> {
    let repos = turns::open(store, &changes.id)?;
    let row = |(n, (status, name))| {
        let lines = turns::lines(store, &changes.id, &repos, n)?.join("\n");
        Ok((status, name, lines))
    };
    turns::rows(&repos)
        .into_iter()
        .enumerate()
        .map(row)
        .collect()
}

fn names(app: &App) -> Result<Vec<String>> {
    let name = |(status, name, _)| format!("{status} {name}");
    let rows = shown(&app.changes_dir(), &last(app).context("no row")?)?;
    Ok(rows.into_iter().map(name).collect())
}

fn repository(root: &Path) -> Result<()> {
    fs::create_dir_all(root)?;
    fixture_git(root, &["init", "-q", "-b", "main"])?;
    Ok(())
}

#[test]
fn a_reply_shows_only_what_it_changed_itself() -> Result<()> {
    for p in BOTH {
        let (_f, _dir, shop, mut app, ctx) = shop()?;
        let cart = fs::read_to_string(shop.join("src/cart.ts"))?;
        fs::write(shop.join("src/cart.ts"), format!("// Mine\n{cart}"))?;
        fs::write(shop.join(".gitignore"), "*.log\n")?;
        let git = all(&shop.join(".git"));
        run(
            &mut app,
            &ctx,
            p,
            "echo '// Theirs' >> src/cart.ts; rm 'price list.txt'; mkdir docs; echo Hi > docs/new.md; echo x > a.log",
        )?;
        assert_eq!(sums(&app), Some([3, 2, 2]), "{p:?}");
        assert!(git == all(&shop.join(".git")), "the repository was touched");
        run(&mut app, &ctx, p, "cat README.md; echo y > a.log")?;
        assert!(last(&app).is_none(), "nothing changed");

        app = restart(app)?;
        wait_while(&mut app, &ctx, |app| {
            app.explorer.get(&0).is_some_and(|e| e.loading)
        });
        let out = press(&mut app, &ctx, SIZE, "3 files changed");
        assert!(mentions(&out, &format!("{}   ·   ", p.name())));
        press(&mut app, &ctx, SIZE, "src/cart.ts");
        let out = wait_for(&mut app, &ctx, "+// Theirs");
        label_pos(&out, "Changed files   3");
        assert!(!mentions(&out, "+// Mine"));
    }
    Ok(())
}

#[test]
fn every_kind_of_turn_and_folder_counts() -> Result<()> {
    use Provider::{Claude, Codex};
    let (f, dir, mut app, ctx) = super::background::stand_in()?;
    let dir = model::normalise(dir.path())?;
    // One repository has no commit yet, one is inside a folder and one is around it.
    let (new, outer, plain) = (dir.join("new"), dir.join("outer"), dir.join("plain"));
    let part = outer.join("packages/part");
    let inner = plain.join("deep/inner");
    for root in [&new, &outer, &inner] {
        repository(root)?;
    }
    fs::create_dir_all(&part)?;
    app.desk.session_mut().folders = vec![new.clone(), part.clone(), plain.clone()];
    for p in BOTH {
        let script = format!(
            "echo {} | tee a.txt '{}/b.txt' '{}/root.txt' '{}/c.txt' '{}/outside.txt'",
            p.name(),
            part.display(),
            outer.display(),
            inner.display(),
            plain.display()
        );
        run(&mut app, &ctx, p, &script)?;
        let mut found: Vec<String> = names(&app)?.into_iter().map(|n| n[2..].into()).collect();
        found.sort();
        // What is above the folder of the chat is not a part of it.
        assert_eq!(found, ["inner/c.txt", "new/a.txt", "part/b.txt"], "{p:?}");
    }

    app.desk.session_mut().folders = vec![new.clone()];
    for p in BOTH {
        run(
            &mut app,
            &ctx,
            p,
            &format!("echo {p:?} > failed.txt; exit 3"),
        )?;
        assert!(app.desk.session().history.last().unwrap().failed);
        assert!(names(&app)?[0].ends_with(" failed.txt"), "{p:?}");
        app.desk.session_mut().paused = false;

        send(
            &mut app,
            &ctx,
            p,
            &format!("sh echo {p:?} > stopped.txt; exec sleep 40"),
        )?;
        until(&mut app, &ctx, |_| {
            fs::read_to_string(new.join("stopped.txt")).is_ok_and(|s| s.trim() == format!("{p:?}"))
        });
        app.jobs[&0].stop();
        until(&mut app, &ctx, idle);
        assert!(names(&app)?[0].ends_with(" stopped.txt"), "{p:?}");
        app.desk.session_mut().paused = false;

        // The follow-up goes to a process that is still running.
        fs::remove_file(new.join("followed")).ok();
        send(&mut app, &ctx, p, "bg-reuse")?;
        send(&mut app, &ctx, p, "Follow up now.")?;
        until(&mut app, &ctx, idle);
        let of = |body: &str| {
            let mut rows = app.desk.session().history.iter().rev();
            rows.find(|e| e.body == body).unwrap().changes.clone()
        };
        assert!(of("Started the review.").is_none());
        assert_eq!(of("Same conversation.").map(|c| c.files), Some(1), "{p:?}");
    }

    // Both see everything, and each names the other.
    send(
        &mut app,
        &ctx,
        Claude,
        "sh echo hi > group.txt # with @Codex",
    )?;
    until(&mut app, &ctx, idle);
    let history = &app.desk.session().history;
    let claude = history.iter().rfind(|e| e.author == "Claude").unwrap();
    let changes = claude.changes.as_ref().unwrap();
    assert_eq!(
        (changes.files, &*changes.beside),
        (1, &[Codex.name().to_owned()][..])
    );
    drop(f);
    Ok(())
}

#[test]
fn another_chat_in_the_same_folder_is_named() -> Result<()> {
    let (_f, _dir, shop, mut app, ctx) = shop()?;
    app.desk.session_mut().title = "Cart totals".into();
    running(&mut app, &ctx, Provider::Codex, working(), 5);
    app.desk.new_session(false);
    app.desk.session_mut().folders = vec![shop.join("src")];
    app.desk.session_mut().title = "Rounding".into();
    app.explorer.entry(1).or_default();
    send(
        &mut app,
        &ctx,
        Provider::Claude,
        "sh echo '// Hi' >> cart.ts",
    )?;
    until(&mut app, &ctx, |a| !a.jobs.contains_key(&1));
    assert_eq!(app.jobs[&0].beside, ["“Rounding”"]);
    press(&mut app, &ctx, SIZE, "1 file changed");
    wait_for(
        &mut app,
        &ctx,
        "“Cart totals” worked in the same folder meanwhile. Those changes are here too.",
    );
    Ok(())
}

/// What a repository can hold beside plain text files. The diff has to be what happened on
/// disk, and nothing that the repository configures may run.
#[test]
fn the_diff_is_true_for_every_kind_of_file() -> Result<()> {
    let (_f, dir, shop, ..) = shop()?;
    let git = |args: &[&str]| fixture_git(&shop, args);
    let ran = model::normalise(dir.path())?.join("ran");
    let spy = format!("touch '{}'; cat", ran.display());
    fs::write(
        shop.join(".gitattributes"),
        "*.txt text\n*.psd filter=lfs diff=lfs merge=lfs -text\n*.keep filter=spy\n*.id ident\n",
    )?;
    fs::write(shop.join("windows.txt"), "one\r\ntwo\r\n")?;
    fs::write(shop.join("version.id"), "$Id$\n")?;
    fs::write(shop.join("art.psd"), "a picture\n")?;
    fs::write(shop.join("same.psd"), "a picture\n")?;
    fs::write(shop.join("run.sh"), "echo\n")?;
    fs::write(shop.join("Later.md"), "kept\n")?;
    fs::write(shop.join("sparse.txt"), "far away\n")?;
    std::os::unix::fs::symlink("README.md", shop.join("link"))?;
    let nested = shop.join("tax/rates");
    repository(&nested)?;
    fs::write(nested.join("lib.c"), "int a;\n")?;
    fixture_git(&nested, &["add", "."])?;
    fixture_git(&nested, &["commit", "-qm", "Base"])?;
    git(&["add", "."])?;
    git(&["commit", "-qm", "Everything"])?;
    git(&["update-index", "--skip-worktree", "sparse.txt"])?;
    fs::remove_file(shop.join("sparse.txt"))?;
    fs::write(shop.join("secret.env"), "KEY=1\n")?;
    fs::write(shop.join(".gitignore"), "*.env\nbuild/\n")?;
    fs::create_dir(shop.join("build"))?;
    fs::write(shop.join("build/out"), "1\n")?;
    for (key, value) in [
        ("core.autocrlf", "true"),
        ("core.fsmonitor", &spy),
        ("core.hooksPath", ".hooks"),
        ("filter.spy.clean", &spy),
        ("filter.spy.smudge", &spy),
        ("filter.lfs.clean", &spy),
        ("diff.external", &spy),
        ("diff.lfs.textconv", &spy),
    ] {
        git(&["config", key, value])?;
    }
    fs::create_dir(shop.join(".git/info"))?;
    fs::write(shop.join(".git/info/exclude"), "Later.md\n")?;
    fs::write(shop.join("Notes.md"), "Tea\n")?;

    let script = "mv ../ran ../early; printf 'three\r\n' >> windows.txt; echo changed >> version.id; echo more >> art.psd; echo new > b.keep
        chmod +x run.sh; ln -sfn src link; git rm -q --cached Later.md; mv Notes.md N; mv N notes.md; touch same.psd
        : > .gitignore; echo 2 > build/out; echo 'int b;' >> tax/rates/lib.c
        head -c 11000000 /dev/zero > big.bin; mkdir -p 'a b'; echo x > 'a b/\"quoted\" ü.md'; rm -f ../ran";
    // Without the app, because its own Git status does run filters.
    let store = dir.path().join("changes");
    let before = turns::begin(std::slice::from_ref(&shop), &store).unwrap();
    let mut sh = std::process::Command::new("/bin/sh");
    let done = sh.current_dir(&shop).args(["-c", script]).output()?;
    assert!(done.status.success(), "{done:?}");
    let (changes, _) = turns::finish(before, &store).unwrap();
    let rows = shown(&store, &changes)?;
    let lines = |name: &str| {
        let row = rows.iter().find(|r| r.1.ends_with(name));
        row.unwrap_or_else(|| panic!("no {name}")).2.as_str()
    };
    let changed = |name: &str| {
        let lines = lines(name).lines();
        let lines = lines.filter(|l| {
            l.starts_with(['+', '-']) && !l.starts_with("+++") && !l.starts_with("---")
        });
        lines.collect::<Vec<_>>().join(" ")
    };
    let notes = |r: &&(String, String, String)| r.1.to_lowercase().ends_with("notes.md");
    let notes: Vec<_> = rows.iter().filter(notes).map(|r| &r.1[11..]).collect();
    assert_eq!(notes, ["Notes.md", "notes.md"]);
    assert_eq!(changed("windows.txt").trim_end(), "+three");
    assert_eq!(changed("version.id"), "+changed");
    assert!(lines("run.sh").contains("new mode 100755"));
    assert_eq!(changed("link"), "-README.md +src");
    assert_eq!(changed("lib.c"), "+int b;");
    assert_eq!(changed("\"quoted\" ü.md"), "+x");
    let refused = "A Git filter such as LFS handles it, so initd kept no copy.";
    assert_eq!((lines("art.psd"), lines("b.keep")), (refused, refused));
    assert_eq!(
        lines("big.bin"),
        "It is larger than 10 MB, so initd kept no copy."
    );
    // These were there before, so the reply did not make or delete them.
    for name in [
        "sparse.txt",
        "secret.env",
        "build/out",
        "Later.md",
        "same.psd",
    ] {
        assert!(!rows.iter().any(|r| r.1.ends_with(name)), "{name}");
    }
    assert!(
        !ran.exists() && !ran.with_file_name("early").exists(),
        "the repository ran something"
    );
    Ok(())
}

#[test]
fn a_turn_never_waits_long_or_fails_because_of_the_copies() -> Result<()> {
    let (_f, _dir, _shop, mut app, ctx) = shop()?;
    let p = Provider::Claude;
    run(&mut app, &ctx, p, "echo 1 > a.txt")?;
    let store = app.changes_dir();
    let mut locks = fs::read_dir(&store)?.map(|e| e.unwrap().path().join("lock"));
    let lock = locks.find(|l| l.exists()).unwrap();
    let lock = fs::File::open(lock)?;
    fs2::FileExt::lock_exclusive(&lock)?;
    let start = Instant::now();
    run(&mut app, &ctx, p, "echo 2 > a.txt")?;
    assert!(start.elapsed() < Duration::from_secs(5));
    drop(lock);
    assert!(last(&app).is_none());
    let reply = || app.desk.session().history.last().unwrap();
    assert!(!reply().failed);

    // Copies that are gone take only the diff with them.
    let old = std::time::SystemTime::now() - Duration::from_secs(31 * 24 * 60 * 60);
    for entry in walkdir::WalkDir::new(&store) {
        fs::File::open(entry?.path())?.set_modified(old)?;
    }
    run(&mut app, &ctx, p, "echo 3 | tee a.txt b.txt")?;
    press(&mut app, &ctx, SIZE, "1 file changed");
    let gone = "initd deleted its copies for this reply, so its changes cannot be shown any more.";
    wait_for(&mut app, &ctx, gone);
    press(&mut app, &ctx, SIZE, "Close");
    press(&mut app, &ctx, SIZE, "2 files changed");
    wait_for(&mut app, &ctx, "+3");
    Ok(())
}

pub(super) fn shots(draw: provider_messages::Draw) -> Result<()> {
    use crate::store::Scheme::{Dark, Light};
    for (theme, scheme) in [("dark", Dark), ("light", Light)] {
        for (kind, size) in [("", [1250, 800]), ("-small", [790, 570])] {
            let (_f, _dir, shop, mut app, ctx) = shop()?;
            let mut draw =
                |app: &mut App, name: &str| draw(app, &format!("reply-{name}{theme}{kind}"), size);
            app.desk.appearance.scheme = scheme;
            app.desk.session_mut().title = "Rounding".into();
            let edit = "sed -i '' 's/1890/1900/;s/2690/2700/' src/shipping/rates/*.ts; echo 'export const round = (cents: number) => Math.round(cents / 5) * 5;' >> src/checkout.ts; mkdir docs; echo '# Rounding' > docs/rounding.md; rm 'price list.txt'";
            run(&mut app, &ctx, Provider::Claude, edit)?;
            app.refresh(&ctx, 0);
            wait_while(&mut app, &ctx, |app| app.explorer[&0].loading);
            let s = app.desk.session_mut();
            let n = s.history.len();
            s.history[n - 2].body = "Round every price to five cents.".into();
            s.history[n - 1].body = "Prices are now rounded to five cents, and `docs/rounding.md` says how.\n\nI removed the old price list because nothing read it any more.".into();
            s.history[n - 1].files = vec![shop.join("docs/rounding.md"), "../notes.md".into()];
            let changes = s.history[n - 1].changes.as_mut().unwrap();
            changes.others = vec!["../notes.md".into()];
            draw(&mut app, "row-")?;
            press(&mut app, &ctx, size, "4 files changed");
            press(&mut app, &ctx, size, "src/checkout.ts");
            wait_for(&mut app, &ctx, "+++ b/src/checkout.ts");
            draw(&mut app, "")?;
        }
    }
    Ok(())
}
