//! Commit chosen files as they are on disk, with the person's own hooks and signing.
//! `git commit --only` keeps what is staged for other files out of it.
use super::{Change, changes, history, process, trees};
use anyhow::{Context, Result, anyhow, bail, ensure};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant, SystemTime},
};

const MINUTES: u64 = 30;

/// Tells whether a file was written again. A deleted file has none.
pub(crate) type Stamp = Option<(u64, SystemTime)>;
pub(crate) fn stamp(file: &Path) -> Stamp {
    let meta = file.symlink_metadata().ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

pub(crate) struct Order {
    pub root: PathBuf,
    pub branch: String,
    /// Each file with its stamp from when its changes were shown, if they were.
    pub files: Vec<(String, Option<Stamp>)>,
    pub message: String,
}

/// Returns the first file that changed after it was shown. Then nothing is committed.
pub(crate) fn commit(order: &Order, stop: &AtomicBool) -> Result<Option<String>> {
    let root = &order.root;
    ensure!(root.is_dir(), "This folder is no longer there.");
    // In a terminal the PATH is the person's own already. The shell can take seconds to
    // start, so what the person has seen is compared with the disk only after it.
    #[cfg(unix)]
    let path = std::env::var_os("SHELL")
        .filter(|_| std::env::var_os("TERM").is_none())
        .and_then(|shell| process::shell_path(Path::new(&shell)));
    trees::root(root)
        .ok()
        .context("This folder is no longer a Git repository.")?;
    let dir = trees::admin(root)?;
    if let Some(what) = trees::unfinished(&dir)? {
        bail!("A {what} is not finished here. Finish or cancel it in a terminal first.");
    }
    let (index, lock) = (dir.join("index"), dir.join("index.lock"));
    ensure!(
        !lock.try_exists()?,
        "Another Git command is using this repository. If none is running, delete {}",
        lock.display()
    );
    let (branch, rows) = changes(root).map(|(branch, _, rows)| (branch, rows))?;
    ensure!(
        branch == order.branch,
        "This folder is now on {branch}, not {}. Check the changes and commit again.",
        order.branch
    );
    let chosen = choose(root, &order.files, &rows)?;
    for (file, seen) in &order.files {
        if seen.is_some_and(|seen| seen != stamp(&root.join(file))) {
            return Ok(Some(file.clone()));
        }
    }

    let exe = process::locate("git").context("Git is missing")?;
    let run = |args: &[&str]| -> Result<String> {
        let mut cmd = process::detached(&exe);
        cmd.current_dir(root).args(args);
        for name in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_INDEX_FILE",
            "GIT_LITERAL_PATHSPECS",
            "GIT_ICASE_PATHSPECS",
            "GPG_TTY",
        ] {
            cmd.env_remove(name);
        }
        #[cfg(unix)]
        if let Some(path) = &path {
            cmd.env("PATH", path);
        }
        let (status, text) = process::run(cmd, MINUTES * 60, stop)?;
        let text = plain(&text);
        match status {
            Some(status) if status.success() => Ok(text),
            Some(status) if text.is_empty() => bail!("Git gave no reason ({status})."),
            Some(_) => bail!(text),
            None if stop.load(Ordering::Acquire) => bail!("Stopped."),
            None => bail!("Stopped after {MINUTES} minutes.\n{text}"),
        }
    };
    for who in ["GIT_AUTHOR_IDENT", "GIT_COMMITTER_IDENT"] {
        if run(&["var", who]).is_err() {
            ensure!(!stop.load(Ordering::Acquire), "Stopped.");
            bail!(
                "Git does not know your name or email. Run these in a terminal, then commit again.\n\
                 git config --global user.name \"Your Name\"\n\
                 git config --global user.email you@example.com"
            );
        }
    }

    let temp = tempfile::tempdir()?;
    let message = temp.path().join("message");
    fs::write(&message, &order.message)?;
    let message = format!("--file={}", message.display());
    // Names go through a file, because a long list does not fit on a command line.
    let list = |names: &mut dyn Iterator<Item = &[u8]>| -> Result<String> {
        let file = temp.path().join("files");
        let mut bytes = vec![];
        for name in names {
            bytes.extend([b":(top,literal)", name, b"\0"].concat());
        }
        ensure!(!bytes.is_empty(), "No files");
        fs::write(&file, bytes)?;
        Ok(format!("--pathspec-from-file={}", file.display()))
    };
    let head = history::head(root)?;
    // Git commits only names it knows, so new files are announced first.
    let mut new = chosen.iter().filter(|c| c.state == "??").peekable();
    let mut announced = None;
    let mut result = Ok(String::new());
    if new.peek().is_some() {
        let before = fs::metadata(&index)
            .and_then(|meta| Ok((fs::read(&index)?, meta)))
            .ok();
        let files = list(&mut new.map(|c| &*c.raw))?;
        result = run(&["add", "--intent-to-add", &files, "--pathspec-file-nul"]);
        // Git can be stopped after it wrote the index.
        announced = Some((before, fs::read(&index).unwrap_or_default()));
    }
    if result.is_ok() {
        result = list(&mut chosen.iter().map(|c| &*c.raw)).and_then(|files| {
            run(&[
                "commit",
                "--quiet",
                "--only",
                &message,
                &files,
                "--pathspec-file-nul",
            ])
        });
    }
    if result.is_err() && history::head(root).is_ok_and(|now| now != head) {
        // Stopped when only the hooks after the commit were left.
        result = Ok(String::new());
    }
    let Err(error) = result else {
        // A hook may have formatted and staged files. Git commits that, but its index would
        // still hold the earlier version and the next commit would bring it back.
        let git = |args: &[&str]| {
            let mut git = super::git(root)?;
            git.env_remove("GIT_LITERAL_PATHSPECS").args(args);
            process::output(&mut git, 60, 64 * 1024 * 1024)
        };
        let args = [
            "diff-tree",
            "--root",
            "-r",
            "--no-commit-id",
            "--no-renames",
        ];
        let args = [&args[..], &["--name-only", "-z", "HEAD"]].concat();
        let _ = git(&args).and_then(|names| {
            let kept: HashSet<_> = rows
                .iter()
                .filter(|c| !c.state.starts_with([' ', '?']))
                .filter(|c| !chosen.iter().any(|chosen| chosen.raw == c.raw))
                .map(|c| &*c.raw)
                .collect();
            let names = names.split(|b| *b == 0);
            let files = list(&mut names.filter(|n| !n.is_empty() && !kept.contains(n)))?;
            git(&["reset", "--quiet", &files, "--pathspec-file-nul"])
        });
        return Ok(None);
    };
    if cfg!(windows) && stop.load(Ordering::Acquire) {
        // Git is ended there without a chance to remove its lock.
        let _ = fs::remove_file(&lock);
    }
    if let Some((before, after)) = announced
        && let Err(e) = restore(&index, &lock, before, &after)
    {
        bail!("{error}\n\nGit still lists the new files as added. {e:#}");
    }
    Err(error)
}

/// The rows for the chosen files, once it is clear that Git can commit exactly those.
fn choose<'a>(
    root: &Path,
    files: &[(String, Option<Stamp>)],
    rows: &'a [Change],
) -> Result<Vec<&'a Change>> {
    let names: HashSet<_> = files.iter().map(|(file, _)| Path::new(file)).collect();
    let (chosen, others): (Vec<_>, Vec<_>) = rows.iter().partition(|c| names.contains(&*c.path));
    let found: HashSet<_> = chosen.iter().map(|c| &*c.path).collect();
    if let Some(gone) = names.difference(&found).min() {
        bail!(
            "{} has no changes any more. Check the list and commit again.",
            gone.display()
        );
    }
    let others: HashSet<_> = others.iter().map(|c| &*c.path).collect();
    for (one, two) in [(&names, &others), (&others, &names)] {
        for file in one {
            if let Some(folder) = file.ancestors().skip(1).find(|p| two.contains(p)) {
                bail!(
                    "{} and {} replace each other. Choose both or neither.",
                    file.display(),
                    folder.display()
                );
            }
        }
    }
    for c in &chosen {
        // Git would add such a file again instead of removing it.
        ensure!(
            !c.state.contains('D') || root.join(&c.path).symlink_metadata().is_err(),
            "Git no longer tracks {}, but something with that name is still on disk. \
             Commit it in a terminal.",
            c.path.display()
        );
    }
    Ok(chosen)
}

/// Put the index back as it was, unless something else has written it since.
fn restore(
    index: &Path,
    lock: &Path,
    before: Option<(Vec<u8>, fs::Metadata)>,
    after: &[u8],
) -> Result<()> {
    if before.as_ref().map_or(&[][..], |(bytes, _)| bytes) == after {
        return Ok(());
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut file = loop {
        match fs::File::create_new(lock) {
            Ok(file) => break file,
            Err(e) if Instant::now() >= deadline => {
                return Err(anyhow!(e).context(lock.display().to_string()));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    let result = (|| {
        ensure!(fs::read(index)? == after, "Something else was staged.");
        if let Some((bytes, meta)) = before {
            file.write_all(&bytes)?;
            // Git compares file times with this one to spot late edits.
            file.set_modified(meta.modified()?)?;
            file.set_permissions(meta.permissions())?;
            fs::rename(lock, index)?;
        } else {
            fs::remove_file(index)?;
            fs::remove_file(lock)?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(lock);
    }
    result
}

/// The words that a terminal would show, without colours and other control codes.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let text = text.replace("\r\n", "\n");
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.next() {
                Some('[') => drop(chars.find(|c| ('@'..='~').contains(c))),
                // A link or a title, up to its end mark.
                Some(']') => drop(chars.find(|c| matches!(c, '\x07' | '\\'))),
                _ => {}
            },
            // Progress goes back to the start of its line.
            '\r' => out.push('\n'),
            c if !c.is_control() || matches!(c, '\n' | '\t') => out.push(c),
            _ => {}
        }
    }
    out.trim().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::normalise, workspace::fixture_git};

    fn repo() -> Result<(tempfile::TempDir, PathBuf)> {
        let temp = tempfile::tempdir()?;
        let root = normalise(temp.path())?.join("shop");
        fs::create_dir(&root)?;
        fixture_git(&root, &["init", "-q", "-b", "main"])?;
        for (key, value) in [
            ("user.name", "Mira Chen"),
            ("user.email", "mira@example.invalid"),
            ("commit.gpgSign", "false"),
            ("core.hooksPath", ".git/hooks"),
            ("core.autocrlf", "false"),
        ] {
            fixture_git(&root, &["config", key, value])?;
        }
        Ok((temp, root))
    }

    fn save(root: &Path, subject: &str) -> Result<()> {
        fixture_git(root, &["add", "-A"])?;
        fixture_git(root, &["commit", "-qm", subject]).map(|_| ())
    }

    fn order(root: &Path, files: &[&str]) -> Order {
        Order {
            root: root.into(),
            branch: "main".into(),
            files: files.iter().map(|f| ((*f).into(), None)).collect(),
            message: "#1 is fixed\n\nAll of it.".into(),
        }
    }

    fn go(order: &Order) -> Result<Option<String>> {
        commit(order, &AtomicBool::new(false))
    }

    #[test]
    fn exactly_the_chosen_files_are_committed_as_they_are_on_disk() -> Result<()> {
        let (_temp, root) = repo()?;
        let write = |name: &str, text: &str| fs::write(root.join(name), text);
        let odd: &[&str] = if cfg!(windows) {
            &["-n", "two words", "[ab]", "ä"]
        } else {
            &["-n", "two words", "[ab]", "ä", "*", ":!x", "say \"hi\"\n'"]
        };
        for name in ["a", "b", "gone", "from", "partly", "staged", "removed"] {
            write(name, "1\n")?;
        }
        write(odd[2], "1\n")?;
        save(&root, "base")?;
        for name in ["a", "b", "staged", "partly"] {
            write(name, "2\n")?;
        }
        write("fresh", "1\n")?;
        fixture_git(&root, &["add", "staged", "partly", "fresh"])?;
        fixture_git(&root, &["rm", "-q", "removed"])?;
        write("staged", "3\n")?;
        write("partly", "3\n")?;
        fs::remove_file(root.join("gone"))?;
        fixture_git(&root, &["mv", "from", "to"])?;
        for name in odd {
            write(name, "new\n")?;
        }
        let mut chosen = [&["partly", "gone", "from", "to"], odd].concat();
        chosen.sort_unstable();
        let rest = || -> Result<Vec<_>> {
            let rows = changes(&root)?.2.into_iter();
            let rows = rows.map(|c| (c.path.display().to_string(), c.state));
            let rows = rows.filter(|(path, _)| !chosen.contains(&&**path));
            Ok(rows.collect())
        };
        let index = || fixture_git(&root, &["ls-files", "-s", "a", "b", "staged", "fresh"]);
        let before = (rest()?, index()?);
        assert_eq!(before.0.len(), 5);

        assert_eq!(go(&order(&root, &chosen))?, None);
        let named = ["show", "-z", "--format=", "--name-only", "--no-renames"];
        let names = fixture_git(&root, &named)?;
        let mut names: Vec<_> = names.split_terminator('\0').collect();
        names.sort_unstable();
        assert_eq!(names, chosen);
        assert_eq!(fixture_git(&root, &["show", "HEAD:partly"])?, "3");
        let message = fixture_git(&root, &["log", "-1", "--format=%B"])?;
        assert_eq!(message, "#1 is fixed\n\nAll of it.");
        assert_eq!((rest()?, index()?), before);
        assert_eq!(changes(&root)?.2.len(), 5, "nothing else is left over");
        Ok(())
    }

    #[cfg(unix)]
    fn hook(root: &Path, script: &str) -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let file = root.join(".git/hooks/pre-commit");
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(&file, format!("#!/bin/sh\n{script}\n"))?;
        Ok(fs::set_permissions(
            file,
            fs::Permissions::from_mode(0o755),
        )?)
    }

    /// Stop a commit once its hook has left a file, and return the reason it gives.
    #[cfg(unix)]
    fn stopped(order: &Order) -> String {
        let (start, stop) = (Instant::now(), AtomicBool::new(false));
        std::thread::scope(|scope| {
            let job = scope.spawn(|| commit(order, &stop));
            while !order.root.join("started").exists() && start.elapsed() < Duration::from_secs(20)
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            stop.store(true, Ordering::Release);
            job.join().unwrap().unwrap_err().to_string()
        })
    }

    #[cfg(unix)]
    #[test]
    fn a_refused_or_stopped_commit_puts_the_index_back() -> Result<()> {
        let (_temp, root) = repo()?;
        let index = root.join(".git/index");
        fs::write(root.join("new"), "1\n")?;
        // Colours and links are left out, and nothing is cut from a long report.
        let link = "\\033]8;;file:/new\\033\\\\new:1\\033]8;;\\007";
        let report = format!("printf '7%%\\r42%%\\r\\n{link} \\033[31mbad\\033[0m\\r\\n'");
        hook(&root, &format!("{report}; seq 3000; echo last >&2; exit 1"))?;
        let error = go(&order(&root, &["new"])).unwrap_err().to_string();
        assert!(
            error.starts_with("7%\n42%\nnew:1 bad\n1\n2\n") && error.ends_with("\n3000\nlast"),
            "{error}"
        );
        assert!(
            !index.exists(),
            "no files were staged before the first commit"
        );

        hook(&root, "")?;
        go(&order(&root, &["new"]))?;
        // A file in place of a folder, which Git drops when it hears of the file.
        fs::create_dir(root.join("folder"))?;
        fs::write(root.join("folder/file"), "1\n")?;
        save(&root, "folder")?;
        fs::remove_dir_all(root.join("folder"))?;
        fs::write(root.join("folder"), "1\n")?;
        fs::write(root.join("new"), "2\n")?;
        fixture_git(&root, &["add", "new"])?;
        let before = (fs::read(&index)?, fs::metadata(&index)?.modified()?);
        let files = order(&root, &["folder", "folder/file"]);
        // Tools that set changes aside while they check have to put them back.
        let tidy =
            "trap 'kill $!; sleep 0.3; echo > tidied; exit 1' INT; sleep 30 & echo > started; wait";
        hook(&root, tidy)?;
        let start = Instant::now();
        assert_eq!(stopped(&files), "Stopped.");
        assert!(root.join("tidied").exists() && start.elapsed() < Duration::from_secs(25));
        assert_eq!(
            (fs::read(&index)?, fs::metadata(&index)?.modified()?),
            before
        );
        assert!(!root.join(".git/index.lock").exists());

        hook(&root, "")?;
        go(&files)?;
        assert_eq!(fixture_git(&root, &["show", "HEAD:folder"])?, "1");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn stopping_while_git_hears_of_new_files_puts_the_index_back() -> Result<()> {
        let (_temp, root) = repo()?;
        fs::write(root.join("old"), "1\n")?;
        save(&root, "base")?;
        fs::write(root.join("new"), "1\n")?;
        let index = || fs::read(root.join(".git/index"));
        let before = index()?;
        // It runs once the index is written, and Git waits for it.
        hook(&root, "echo > started; exec sleep 30")?;
        let hooks = root.join(".git/hooks");
        fs::rename(hooks.join("pre-commit"), hooks.join("post-index-change"))?;
        let error = stopped(&order(&root, &["new"]));
        assert_eq!(error, "Stopped.");
        assert!(index()? == before, "the new file is still listed");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn files_that_a_hook_formats_and_adds_are_not_left_half_staged() -> Result<()> {
        let (_temp, root) = repo()?;
        for name in ["code", "list", "mine"] {
            fs::write(root.join(name), "1\n")?;
        }
        save(&root, "base")?;
        fs::write(root.join("mine"), "2\n")?;
        fixture_git(&root, &["add", "mine"])?;
        fs::write(root.join("code"), "let a=1\n")?;
        let script = "echo 'let a = 1' > code; echo 3 | tee mine > list; git add code list mine";
        hook(&root, script)?;
        go(&order(&root, &["code"]))?;
        let git = |args: &[&str]| fixture_git(&root, args);
        assert_eq!(git(&["show", "HEAD:code"])?, "let a = 1");
        // Only what the person staged stays staged.
        assert_eq!(git(&["status", "--porcelain"])?, "MM mine");
        assert_eq!(git(&["show", ":mine"])?, "2");
        Ok(())
    }

    #[test]
    fn what_stands_in_the_way_is_said_plainly_and_nothing_changes() -> Result<()> {
        let (_temp, root) = repo()?;
        for name in ["a", "secret"] {
            fs::write(root.join(name), "1\n")?;
        }
        save(&root, "base")?;
        fs::write(root.join("a"), "2\n")?;
        let index = || fs::read(root.join(".git/index"));
        #[track_caller]
        fn refused(order: &Order, reason: &str) {
            let error = go(order).unwrap_err().to_string();
            assert!(error.contains(reason), "{error}");
        }
        let a = order(&root, &["a"]);
        let git = root.join(".git");
        let before = index()?;
        for (name, reason) in [
            ("MERGE_HEAD", "A merge is not finished here."),
            ("rebase-merge", "A rebase is not finished here."),
            (
                "index.lock",
                "Another Git command is using this repository.",
            ),
        ] {
            fs::write(git.join(name), "")?;
            refused(&a, reason);
            fs::remove_file(git.join(name))?;
        }
        fixture_git(&root, &["config", "user.email", ""])?;
        fixture_git(&root, &["config", "user.name", ""])?;
        refused(&a, "Git does not know your name or email.");
        fixture_git(&root, &["config", "user.name", "Mira"])?;
        fixture_git(&root, &["config", "user.email", "mira@example.invalid"])?;

        refused(
            &order(&root, &["a", "secret"]),
            "secret has no changes any more.",
        );
        assert_eq!(index()?, before);
        fixture_git(&root, &["switch", "-qc", "other"])?;
        refused(&a, "This folder is now on other, not main.");
        fixture_git(&root, &["switch", "-q", "main"])?;
        // Adding it again would keep it in the repository.
        fixture_git(&root, &["rm", "-q", "--cached", "secret"])?;
        refused(&order(&root, &["secret"]), "Git no longer tracks secret,");
        fixture_git(&root, &["reset", "-q", "secret"])?;
        fs::remove_file(root.join("a"))?;
        fs::create_dir(root.join("a"))?;
        fs::write(root.join("a/b"), "1\n")?;
        refused(&order(&root, &["a/b"]), "a/b and a replace each other.");
        assert_eq!(fixture_git(&root, &["log", "--format=%s"])?, "base");

        // A folder around it can be a repository too, but not the one that was shown.
        fs::rename(&git, root.join("moved"))?;
        fixture_git(root.parent().unwrap(), &["init", "-q", "-b", "main"])?;
        refused(&a, "This folder is no longer a Git repository.");
        fs::remove_dir_all(&root)?;
        refused(&a, "This folder is no longer there.");
        Ok(())
    }
}
