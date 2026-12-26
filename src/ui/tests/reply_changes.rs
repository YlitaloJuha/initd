//! What one reply changed on disk.
use super::background::{idle, send, until};
use super::commit_files::{now, place, press};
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

/// The ID of the changes of the first reply that has some.
fn reply(app: &App) -> String {
    let mut changes = app
        .desk
        .session()
        .history
        .iter()
        .filter_map(|e| e.changes.as_ref());
    changes.next().unwrap().id.clone()
}

fn sums(app: &App) -> Option<[usize; 3]> {
    last(app).map(|c| [c.files, c.added, c.removed])
}

/// What a screen reader calls the row under the last reply.
fn row(app: &App) -> String {
    let [files, added, removed] = sums(app).unwrap();
    format!("{files} files changed +{added} −{removed}")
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
        let rows = turns::lines(store, &changes.id, &repos, n)?;
        let lines = rows.into_iter().map(|row| row.text).collect::<Vec<_>>();
        Ok((status, name, lines.join("\n")))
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
        // A screen reader says all that the row shows.
        let out = press(&mut app, &ctx, SIZE, "3 files changed +2 −2");
        assert!(mentions(&out, &format!("{}   ·   ", p.name())));
        wait_for(&mut app, &ctx, "Changed files   3");
        press(&mut app, &ctx, SIZE, "src/cart.ts");
        let out = wait_for(&mut app, &ctx, "+// Theirs");
        assert!(!mentions(&out, "+// Mine"));
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_backslash_in_a_name_is_not_a_folder() -> Result<()> {
    let (_f, _dir, shop, mut app, ctx) = shop()?;
    run(&mut app, &ctx, Provider::Claude, "echo x > 'a\\b.txt'")?;
    let id = reply(&app);
    let repos = turns::open(&app.changes_dir(), &id)?;
    assert_eq!(turns::rows(&repos)[0].1, "a\\b.txt");
    assert_eq!(turns::file(&repos, 0).1, "a\\b.txt");
    assert_eq!(fs::read_to_string(turns::path(&repos, 0))?, "x\n");
    assert!(turns::path(&repos, 0).starts_with(&shop));
    // The button is on, so it was found.
    app.show_reply(&ctx, &id);
    wait_for(&mut app, &ctx, "+x");
    press(&mut app, &ctx, SIZE, "Open file");
    assert!(app.dialog == Dialog::None);
    Ok(())
}

#[test]
fn a_file_is_listed_once_under_a_reply() -> Result<()> {
    let (_f, _dir, _shop, mut app, ctx) = shop()?;
    // The agent says that it wrote app.txt.
    for (name, others) in [("app.txt", 0), ("other.txt", 1)] {
        let text = format!("tools\nsh echo x > {name}");
        send(&mut app, &ctx, Provider::Claude, &text)?;
        until(&mut app, &ctx, idle);
        let reply = app.desk.session().history.last().unwrap();
        assert_eq!(reply.files, [PathBuf::from("app.txt")]);
        let out = now(&mut app, &ctx, SIZE);
        label_pos(&out, "1 file changed");
        assert_eq!(mentions(&out, "Files and media   1"), others == 1);
        // Later the changes cannot name it any more.
        fs::remove_dir_all(app.changes_dir())?;
        assert!(mentions(&now(&mut app, &ctx, SIZE), "Files and media   1"));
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
    press(&mut app, &ctx, SIZE, "1 file changed +1");
    wait_for(
        &mut app,
        &ctx,
        "“Cart totals” worked in the same folder meanwhile. Those changes are here too.",
    );
    Ok(())
}

#[test]
fn the_view_names_the_prompt_and_not_a_later_correction() -> Result<()> {
    let (_f, _dir, _shop, mut app, ctx) = shop()?;
    run(&mut app, &ctx, Provider::Claude, "echo x > a.txt")?;
    let mut steer = Entry::output("You · Steered Claude", "Yes, go on");
    steer.input = true;
    app.desk.session_mut().history.insert(1, steer);
    let out = press(&mut app, &ctx, SIZE, "1 file changed +1");
    assert!(mentions(&out, "   ·   “sh echo x > a.txt”"));
    Ok(())
}

/// What a repository can hold beside plain text files. The diff has to be what happened on
/// disk, and nothing that the repository configures may run.
#[test]
fn the_diff_is_true_for_every_kind_of_file() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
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
    fs::write(shop.join("tests/tax.test.ts"), "\n")?;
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
    fs::write(shop.join("same.psd"), "a new picture\n")?;
    fs::create_dir(shop.join("logs"))?;
    fs::write(shop.join("logs/only.env"), "KEY=2\n")?;
    fs::write(shop.join("closed.txt"), "Nobody reads this\n")?;
    fs::set_permissions(shop.join("closed.txt"), fs::Permissions::from_mode(0o000))?;

    let script = "mv ../ran ../early; printf 'three\r\n' >> windows.txt; echo changed >> version.id; echo more >> art.psd; echo new > b.keep
        chmod +x run.sh; ln -sfn src link; git rm -q --cached Later.md; mv Notes.md N; mv N notes.md; touch same.psd; echo Log > logs/new.md
        mv tests ../away; ln -s ../away tests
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
    assert_eq!(changed("logs/new.md"), "+Log");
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
    // What a link leads to is not in the repository.
    let status = |name: &str| {
        rows.iter()
            .find(|r| r.1.ends_with(name))
            .map(|r| r.0.as_str())
    };
    assert_eq!(
        (status("tests/tax.test.ts"), status("/tests")),
        (Some("D"), Some("A"))
    );
    // These were there before, so the reply did not make or delete them.
    for name in [
        "sparse.txt",
        "secret.env",
        "logs/only.env",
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
    let hurry = store.join(crate::workspace::turns::HURRY);
    fs::write(&hurry, "")?;
    run(&mut app, &ctx, p, "echo 2 > a.txt")?;
    fs::remove_file(hurry)?;
    drop(lock);
    assert!(last(&app).is_none());
    let reply = || app.desk.session().history.last().unwrap();
    assert!(!reply().failed);

    // Copies that are gone take only the diff with them.
    let copies = store.join(self::reply(&app));
    let old = std::time::SystemTime::now() - Duration::from_secs(31 * 24 * 60 * 60);
    // The reading that was held up may still be at work there.
    for entry in walkdir::WalkDir::new(&store).into_iter().flatten() {
        if let Ok(file) = fs::File::open(entry.path()) {
            file.set_modified(old)?;
        }
    }
    run(&mut app, &ctx, p, "echo 3 | tee a.txt b.txt")?;
    wait_while(&mut app, &ctx, |_| copies.exists());
    press(&mut app, &ctx, SIZE, "1 file changed +1");
    let gone = "initd deleted its copies for this reply, so its changes cannot be shown any more.";
    wait_for(&mut app, &ctx, gone);
    press(&mut app, &ctx, SIZE, "Close");
    press(&mut app, &ctx, SIZE, "2 files changed +2 −1");
    wait_for(&mut app, &ctx, "+3");
    Ok(())
}

/// A server that the agent started can keep the provider running for days.
#[test]
fn old_copies_are_deleted_while_the_provider_runs_on() -> Result<()> {
    for p in BOTH {
        let (_f, _dir, mut app, ctx) = super::background::stand_in()?;
        let old = app.changes_dir().join("old");
        fs::create_dir_all(&old)?;
        let month = Duration::from_secs(31 * 24 * 60 * 60);
        fs::File::open(&old)?.set_modified(std::time::SystemTime::now() - month)?;
        send(&mut app, &ctx, p, "bg-stay")?;
        until(&mut app, &ctx, |_| !old.exists());
        until(&mut app, &ctx, |a| a.background_jobs.contains_key(&(0, p)));
    }
    Ok(())
}

/// What a person has in the folder: every link, folder and file with its mode and content.
fn disk(root: &Path) -> BTreeMap<String, (u32, Vec<u8>)> {
    use std::os::unix::{ffi::OsStrExt, fs::PermissionsExt};
    let entries = walkdir::WalkDir::new(root).into_iter();
    let entries = entries.filter_entry(|e| e.file_name() != ".git").flatten();
    let row = |e: walkdir::DirEntry| {
        let (meta, path) = (e.metadata().unwrap(), e.path());
        let content = match () {
            () if meta.is_symlink() => fs::read_link(path).unwrap().as_os_str().as_bytes().into(),
            () if meta.is_file() => fs::read(path).unwrap(),
            () => vec![],
        };
        let name = path.strip_prefix(root).unwrap().to_string_lossy().into();
        (name, (meta.permissions().mode(), content))
    };
    entries.map(row).collect()
}

/// Presses "Undo these changes…" and waits for the list.
fn ask(app: &mut App, ctx: &Context) -> egui::FullOutput {
    wait_for(app, ctx, "Undo these changes…");
    press(app, ctx, SIZE, "Undo these changes…");
    wait_for(app, ctx, "The agent is not told.");
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        let out = now(app, ctx, SIZE);
        if !shows(&out, "Checking files…") {
            return out;
        }
        assert!(Instant::now() < deadline, "still checking");
    }
}

fn go(app: &mut App, ctx: &Context, button: &str) {
    wait_for(app, ctx, button);
    press(app, ctx, SIZE, button);
    wait_while(app, ctx, |app| !app.ready_to_exit());
}

#[test]
fn an_undo_and_its_undo_bring_back_exactly_what_was_there() -> Result<()> {
    let (_f, _dir, shop, mut app, ctx) = shop()?;
    use std::os::unix::fs::{PermissionsExt, symlink};
    let mode =
        |name: &str, mode| fs::set_permissions(shop.join(name), fs::Permissions::from_mode(mode));
    fs::write(shop.join(".gitattributes"), "*.txt text ident\n")?;
    fs::write(shop.join("windows.txt"), "one $Id$\r\ntwo\r\n")?;
    fs::write(shop.join("private.txt"), "mine\n")?;
    fs::write(shop.join("place"), "a file\n")?;
    fs::write(shop.join("Case.md"), "Case\n")?;
    fs::create_dir_all(shop.join("only/here"))?;
    fs::write(shop.join("only/here/one.txt"), "1\n")?;
    mode("private.txt", 0o600)?;
    symlink("README.md", shop.join("link"))?;
    fixture_git(&shop, &["config", "core.autocrlf", "true"])?;
    let before = disk(&shop);
    let script = "echo three >> windows.txt; rm private.txt; chmod +x README.md; ln -sfn src link
        mkdir -p docs/deep; echo Hi > docs/deep/new.md; mv src/cart.ts src/basket.ts; rm -r only
        rm place; mkdir place; echo x > place/inside; mv Case.md C; mv C case.md; mkdir empty
        git add -A; git -c user.name=A -c user.email=a@example.invalid commit -qm Agent";
    run(&mut app, &ctx, Provider::Codex, script)?;
    app.open_file(&ctx, shop.join("windows.txt"));
    wait_while(&mut app, &ctx, |app| app.explorer[&0].docs.is_empty());
    let after = disk(&shop);
    let git = all(&shop.join(".git"));
    let row = row(&app);
    press(&mut app, &ctx, SIZE, &row);
    wait_for(&mut app, &ctx, "Changed files   12");
    let out = ask(&mut app, &ctx);
    for text in [
        "Put back as they were before this reply   8",
        "Removed, because they are new in this reply   4",
        "docs/deep/new.md",
        "Commits and branches stay as this reply left them.",
    ] {
        label_pos(&out, text);
    }
    press(&mut app, &ctx, SIZE, "Cancel");
    assert!(disk(&shop) == after, "asking changes nothing");
    ask(&mut app, &ctx);
    go(&mut app, &ctx, "Undo 12 files");
    let mut expected = before.clone();
    // It was empty, so the reply does not show it.
    expected.insert("empty".into(), after["empty"].clone());
    let found = disk(&shop);
    assert_eq!(
        found.keys().collect::<Vec<_>>(),
        expected.keys().collect::<Vec<_>>()
    );
    assert!(found == expected);
    wait_while(&mut app, &ctx, |app| {
        app.explorer[&0].docs[0].text().contains("three")
    });
    wait_for(
        &mut app,
        &ctx,
        "12 files were put back as they were before this reply.",
    );

    app = restart(app)?;
    wait_while(&mut app, &ctx, |app| {
        app.explorer.get(&0).is_some_and(|e| e.loading)
    });
    press(&mut app, &ctx, SIZE, &row);
    wait_for(&mut app, &ctx, "Put them back");
    go(&mut app, &ctx, "Put them back");
    let found = disk(&shop);
    assert_eq!(
        found.keys().collect::<Vec<_>>(),
        after.keys().collect::<Vec<_>>()
    );
    assert!(found == after);
    // Git sees files that were written again and tends to note that in the index.
    workspace::line_changes(&shop, &shop.join("README.md"))?;
    assert!(git == all(&shop.join(".git")), "the repository was touched");
    wait_for(&mut app, &ctx, "Undo these changes…");
    Ok(())
}

#[test]
fn the_question_warns_when_a_file_for_keys_went() -> Result<()> {
    let (_f, _dir, shop, mut app, ctx) = shop()?;
    fs::write(shop.join(".env"), "KEY=made-up\n")?;
    let warning = "What it held may now be only in a file listed here";
    for (script, warns) in [
        ("echo Agent > notes.md", false),
        ("sed s/KEY/NAME/ .env > config.txt; rm .env", true),
    ] {
        run(&mut app, &ctx, Provider::Claude, script)?;
        let id = last(&app).unwrap().id;
        app.show_reply(&ctx, &id);
        let out = ask(&mut app, &ctx);
        assert_eq!(mentions(&out, warning), warns, "{script}");
        press(&mut app, &ctx, SIZE, "Cancel");
        app.dialog = Dialog::None;
    }
    Ok(())
}

/// Every way in which a file can stop being what the reply left behind. The undo names it and
/// leaves it alone.
#[test]
fn an_undo_never_touches_what_is_no_longer_the_work_of_the_reply() -> Result<()> {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let (_f, dir, shop, mut app, ctx) = shop()?;
    let away = model::normalise(dir.path())?.join("away");
    for name in [
        "edited", "deleted", "chmod", "linked", "unsaved", "late", "swapped",
    ] {
        fs::write(shop.join(name), "before\n")?;
    }
    for name in ["taken", "gone/one", "moved/one"] {
        fs::create_dir_all(shop.join(name).parent().unwrap())?;
        fs::write(shop.join(name), "before\n")?;
    }
    fs::write(shop.join(".gitattributes"), "*.psd filter=lfs\n")?;
    fs::write(away.with_file_name("elsewhere.txt"), "my own\n")?;
    let script = "for f in edited deleted chmod linked unsaved late swapped moved/one; do echo after > $f; done
        rm taken; rm -r gone; echo new > new.txt; echo new > new-edited.txt; echo new > art.psd
        head -c 11000000 /dev/zero > big.bin; mv ../elsewhere.txt .; echo fine > fine.txt";
    run(&mut app, &ctx, Provider::Claude, script)?;

    fs::write(shop.join("edited"), "after\nmine\n")?;
    fs::remove_file(shop.join("deleted"))?;
    fs::set_permissions(shop.join("chmod"), fs::Permissions::from_mode(0o600))?;
    fs::hard_link(shop.join("linked"), dir.path().join("other name"))?;
    fs::write(shop.join("taken"), "mine\n")?;
    symlink(dir.path(), shop.join("gone"))?;
    fs::rename(shop.join("moved"), &away)?;
    symlink(&away, shop.join("moved"))?;
    fs::write(shop.join("new-edited.txt"), "new\nmine\n")?;
    fs::remove_file(shop.join("swapped"))?;
    symlink("edited", shop.join("swapped"))?;
    app.open_file(&ctx, shop.join("unsaved"));
    wait_while(&mut app, &ctx, |app| app.explorer[&0].docs.is_empty());
    app.explorer.get_mut(&0).unwrap().docs[0].edit(|text| text.push_str("mine\n"));

    let row = row(&app);
    press(&mut app, &ctx, SIZE, &row);
    wait_for(&mut app, &ctx, "Undo these changes…");
    // The list is long, so it is read from the plan itself.
    let (store, id) = (app.changes_dir(), last(&app).unwrap().id);
    let unsaved = [shop.join("unsaved")];
    let plan = turns::restore(&store, &id, false, &unsaved, None)?;
    let rows = turns::rows(&turns::open(&store, &id)?);
    let named = |list: &[usize]| list.iter().map(|&n| rows[n].1.as_str()).collect::<Vec<_>>();
    assert_eq!(named(&plan.done), ["late", "fine.txt", "new.txt"]);
    let left = plan
        .left
        .iter()
        .map(|(n, why)| (rows[*n].1.as_str(), why.as_str()));
    let left: BTreeMap<_, _> = left.collect();
    for (name, why) in [
        ("edited", "It was changed since."),
        ("new-edited.txt", "It was changed since."),
        ("chmod", "It was changed since."),
        ("swapped", "It was changed since."),
        ("deleted", "It was deleted since."),
        ("linked", "It has several hard links."),
        ("taken", "Another file has its name now."),
        ("gone/one", "Its folder was replaced since."),
        ("moved/one", "Its folder was replaced since."),
        ("unsaved", "It has unsaved edits in the editor."),
        (
            "elsewhere.txt",
            "It was made before this reply, so it may be yours.",
        ),
        (
            "art.psd",
            "A Git filter such as LFS handles it, so initd kept no copy.",
        ),
        ("big.bin", "It is larger than 10 MB, so initd kept no copy."),
    ] {
        assert_eq!(left.get(name), Some(&why), "{name}");
    }
    assert_eq!(left.len(), 13);

    // Even after the list was shown.
    let out = ask(&mut app, &ctx);
    label_pos(&out, "Left alone   13");
    fs::write(shop.join("late"), "mine\n")?;
    let (mine, others) = (disk(&shop), disk(&away));
    go(&mut app, &ctx, "Undo 3 files");
    let out = wait_for(&mut app, &ctx, "Left alone   1");
    label_pos(&out, "late");
    label_pos(&out, "It was changed since.");
    let mut expected = mine.clone();
    expected.retain(|name, _| !["fine.txt", "new.txt"].contains(&name.as_str()));
    assert!(disk(&shop) == expected && disk(&away) == others);

    // Taking it back follows the same rules.
    fs::write(shop.join("fine.txt"), "mine\n")?;
    press(&mut app, &ctx, SIZE, "Back");
    wait_for(
        &mut app,
        &ctx,
        "2 files were put back as they were before this reply.",
    );
    go(&mut app, &ctx, "Put them back");
    let out = wait_for(&mut app, &ctx, "Left alone   1");
    label_pos(&out, "Another file has its name now.");
    assert_eq!(fs::read_to_string(shop.join("fine.txt"))?, "mine\n");
    assert_eq!(fs::read_to_string(shop.join("new.txt"))?, "new\n");
    Ok(())
}

#[test]
fn an_undo_waits_for_agents_and_can_be_tried_again() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let (_f, _dir, shop, mut app, ctx) = shop()?;
    fs::write(shop.join("docs.md"), "before\n")?;
    fs::create_dir(shop.join("locked"))?;
    fs::write(shop.join("locked/a.txt"), "before\n")?;
    let lock = |mode| fs::set_permissions(shop.join("locked"), fs::Permissions::from_mode(mode));
    run(
        &mut app,
        &ctx,
        Provider::Claude,
        "echo after | tee docs.md locked/a.txt",
    )?;
    app.desk.session_mut().title = "Cart totals".into();
    press(&mut app, &ctx, SIZE, "2 files changed +2 −2");
    wait_for(&mut app, &ctx, "Undo these changes…");

    // The second click of a double-click lands on the button that confirms.
    let at = place(&mut app, &ctx, SIZE, "Undo these changes…");
    let t = ctx.input(|i| i.time);
    tap(&mut app, &ctx, SIZE, at, egui::PointerButton::Primary);
    let deadline = Instant::now() + Duration::from_secs(120);
    while !shows(&render(&mut app, &ctx, SIZE, t + 0.15), "Undo 2 files") {
        assert!(Instant::now() < deadline, "still checking");
        thread::sleep(Duration::from_millis(5));
    }
    tap(&mut app, &ctx, SIZE, at, egui::PointerButton::Primary);
    assert!(app.undoing.is_none());

    // Another chat starts in a folder below while the list is on the screen.
    running(&mut app, &ctx, Provider::Codex, working(), 5);
    settled(&mut app, &ctx, SIZE, t + 2.);
    let out = press(&mut app, &ctx, SIZE, "Undo 2 files");
    label_pos(&out, "Off while “Cart totals” works in this folder.");
    assert_eq!(fs::read_to_string(shop.join("docs.md"))?, "after\n");
    app.jobs.clear();

    // A prompt waits for the undo.
    app.undoing = Some(vec![shop.clone()]);
    send(&mut app, &ctx, Provider::Claude, "Go on")?;
    assert!(app.jobs.is_empty() && !app.ready_to_exit());
    let out = now(&mut app, &ctx, SIZE);
    assert!(shows(&out, "Waiting for files to be put back"));
    app.undoing = None;
    until(&mut app, &ctx, idle);

    // Without a way back nothing is touched.
    let copies = app.changes_dir().join(reply(&app));
    fs::set_permissions(&copies, fs::Permissions::from_mode(0o500))?;
    go(&mut app, &ctx, "Undo 2 files");
    wait_for(&mut app, &ctx, "Back");
    assert_eq!(fs::read_to_string(shop.join("docs.md"))?, "after\n");
    fs::set_permissions(&copies, fs::Permissions::from_mode(0o700))?;
    // As if initd was cut off just after it began.
    let mut record = fs::read_to_string(copies.join("changes.json"))?;
    for name in ["undone", "busy"] {
        record = record.replace(&format!("\"{name}\":false"), &format!("\"{name}\":true"));
    }
    fs::write(copies.join("changes.json"), record)?;
    press(&mut app, &ctx, SIZE, "Close");
    press(&mut app, &ctx, SIZE, "2 files changed +2 −2");
    let some = "This was cut short, so only some of the files were put back.";
    wait_for(&mut app, &ctx, some);
    wait_for(&mut app, &ctx, "Put them back");
    go(&mut app, &ctx, "Put them back");
    assert_eq!(fs::read_to_string(shop.join("docs.md"))?, "after\n");
    ask(&mut app, &ctx);

    lock(0o555)?;
    go(&mut app, &ctx, "Undo 2 files");
    let out = wait_for(&mut app, &ctx, "Left alone   1");
    label_pos(&out, "locked/a.txt");
    lock(0o755)?;
    assert_eq!(fs::read_to_string(shop.join("docs.md"))?, "before\n");
    assert_eq!(fs::read_to_string(shop.join("locked/a.txt"))?, "after\n");
    press(&mut app, &ctx, SIZE, "Back");
    ask(&mut app, &ctx);
    // The view can be closed before it is done.
    press(&mut app, &ctx, SIZE, "Undo 1 file");
    press(&mut app, &ctx, SIZE, "Close");
    wait_while(&mut app, &ctx, |app| !app.ready_to_exit());
    assert_eq!(fs::read_to_string(shop.join("locked/a.txt"))?, "before\n");
    assert_eq!(fs::read_dir(shop.join("locked"))?.count(), 1);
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
            changes.beside = vec!["“Move the storefront to the new checkout service”".into()];
            draw(&mut app, "row-")?;
            let row = row(&app);
            press(&mut app, &ctx, size, &row);
            wait_for(&mut app, &ctx, "Changed files   4");
            press(&mut app, &ctx, size, "src/checkout.ts");
            wait_for(&mut app, &ctx, "+++ b/src/checkout.ts");
            draw(&mut app, "")?;
            running(&mut app, &ctx, Provider::Claude, working(), 60);
            draw(&mut app, "held-")?;
            app.jobs.clear();
            fs::write(shop.join("src/shipping/rates/international-express.ts"), "")?;
            ask(&mut app, &ctx);
            draw(&mut app, "ask-")?;
            fs::write(shop.join("src/checkout.ts"), "export {};\n")?;
            press(&mut app, &ctx, size, "Undo 3 files");
            wait_while(&mut app, &ctx, |app| !app.ready_to_exit());
            wait_for(&mut app, &ctx, "Left alone   1");
            draw(&mut app, "left-")?;
            press(&mut app, &ctx, size, "Back");
            wait_for(&mut app, &ctx, "Put them back");
            draw(&mut app, "undone-")?;
        }
    }
    Ok(())
}
