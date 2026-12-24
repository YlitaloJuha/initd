//! Historical file changes are read from objects, independent of the working tree.
//! Uncommitted changes compare the saved files with HEAD.
use super::history;
use crate::process;
use anyhow::{Result, bail, ensure};
use std::{
    ffi::OsString,
    fs,
    io::Read,
    path::{Component, Path},
};

const LIMIT: usize = 2 * 1024 * 1024;
const FORMAT: [&str; 9] = [
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--no-renames",
    "--submodule=short",
    "--src-prefix=a/",
    "--dst-prefix=b/",
    "--unified=3",
    "-p",
];

fn git(root: &Path, args: &[&str], files: &[OsString]) -> Result<Vec<u8>> {
    process::output(
        history::git(root)?
            .env_remove("GIT_LITERAL_PATHSPECS")
            .env_remove("GIT_ICASE_PATHSPECS")
            .args(args)
            .arg("--")
            .args(files),
        8,
        LIMIT,
    )
}

pub fn patch(root: &Path, id: &str, path: &str) -> Result<String> {
    ensure!(history::object_id(id), "Invalid commit ID");
    ensure!(
        !path.contains(['\0', '\\'])
            && !matches!(path.as_bytes(), [b'a'..=b'z' | b'A'..=b'Z', b':', ..])
            && path.split('/').all(|s| !matches!(s, "" | "." | "..")),
        "Expected a repository-relative file path"
    );
    let commit = format!("{id}^{{commit}}");
    let args = [
        &["diff-tree", "--root", "--diff-merges=first-parent"][..],
        &["--no-commit-id", "-r"],
        &FORMAT,
        &[&commit],
    ]
    .concat();
    let bytes = git(root, &args, &super::file_pathspecs(Path::new(path)))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

// Laying out one minified file on a single line would stall the window.
const LINE_LIMIT: usize = 2000;

/// The lines to show for one file with uncommitted changes, staged or not.
pub fn working(root: &Path, path: &str) -> Result<Vec<String>> {
    let path = Path::new(path);
    ensure!(
        path.file_name().is_some() && path.components().all(|c| matches!(c, Component::Normal(_))),
        "Expected a repository-relative file path"
    );
    shown(compare(root, path), "No changes since the last commit.")
}

/// The lines to show for one file in a repository of initd's own, which has no files on disk.
pub(super) fn between(dir: &Path, trees: &[String; 2], path: &str) -> Result<Vec<String>> {
    let args = [
        &["--git-dir=.", "-c", "core.quotePath=false"][..],
        &["diff-tree", "-r"],
        &FORMAT,
        &[&trees[0], &trees[1]],
    ]
    .concat();
    let diff = git(dir, &args, &super::file_pathspecs(Path::new(path)));
    let diff = diff.map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    shown(diff, "No patch available for this file.")
}

fn shown(diff: Result<String>, none: &str) -> Result<Vec<String>> {
    match diff {
        Ok(text) if text.is_empty() => Ok(vec![none.into()]),
        Ok(text) => Ok(readable(&text)),
        Err(e) if e.to_string() == process::TOO_LARGE => {
            Ok(vec!["This change is too large to show here.".into()])
        }
        Err(e) => {
            let text = e.to_string();
            let reason = text.split_once(" · ").map_or(&*text, |(_, reason)| reason);
            let reason = reason.lines().next().unwrap_or_default();
            bail!("Could not compare this file · {reason}")
        }
    }
}

fn compare(root: &Path, path: &Path) -> Result<String> {
    let files = super::file_pathspecs(path);
    let mut base = history::head(root)?;
    if base.is_empty() {
        // Before the first commit every file is new. Git knows the empty tree.
        let id = git(root, &["hash-object", "-t", "tree", "--stdin"], &[])?;
        base = String::from_utf8(id)?.trim().to_owned();
    }
    let args = [
        &["-c", "core.quotePath=false", "diff"][..],
        &["--ignore-submodules=none"],
        &FORMAT,
        &[&base],
    ]
    .concat();
    let mut text = String::from_utf8_lossy(&git(root, &args, &files)?).into_owned();
    // Git diff leaves out untracked files.
    let untracked = |skip: &[&str], files| -> Result<bool> {
        let args = [&["ls-files", "--others"][..], skip].concat();
        Ok(!git(root, &args, files)?.is_empty())
    };
    if !text.is_empty() {
        if text.contains("\ndeleted file mode") && untracked(&[], &files)? {
            text.insert_str(0, "Git no longer tracks this file. It is still on disk.\n");
        }
        return Ok(text);
    }
    if !untracked(&["--exclude-standard"], &files[..1])? {
        let args = ["diff", "--cached", "--name-status", &base];
        let staged = match git(root, &args, &files)?.first() {
            None => "",
            Some(b'U') => "This file has a merge conflict. The saved file matches the last commit.",
            Some(_) => "Only the staged version has changes.",
        };
        return Ok(staged.into());
    }
    let file = root.join(path);
    match file.symlink_metadata() {
        Ok(m) if m.is_symlink() => {
            let target = fs::read_link(&file)?;
            Ok(added(path, "new symbolic link", &target.to_string_lossy()))
        }
        Ok(m) if m.is_file() => {
            let mut bytes = Vec::new();
            fs::File::open(&file)?
                .take(LIMIT as u64 + 1)
                .read_to_end(&mut bytes)?;
            // Git looks for a NUL in the same place to tell binary files.
            if bytes[..bytes.len().min(8000)].contains(&0) {
                return Ok("New binary file".into());
            }
            ensure!(bytes.len() <= LIMIT, process::TOO_LARGE);
            Ok(added(path, "new file", &String::from_utf8_lossy(&bytes)))
        }
        Ok(m) if m.is_dir() && file.join(".git").exists() => {
            Ok("This folder is a separate Git repository.".into())
        }
        _ => Ok(String::new()),
    }
}

/// What Git would print for a file once it is added.
fn added(path: &Path, kind: &str, body: &str) -> String {
    let name = path.display();
    let mut text = format!("diff --git a/{name} b/{name}\n{kind}\n");
    let count = body.split_inclusive('\n').count();
    if count > 0 {
        text += &format!("--- /dev/null\n+++ b/{name}\n@@ -0,0 +1,{count} @@\n");
    }
    for line in body.split_inclusive('\n') {
        text.push('+');
        text += line;
    }
    if count > 0 && !body.ends_with('\n') {
        text += "\n\\ No newline at end of file\n";
    }
    text
}

/// Say first what the lines themselves cannot show.
fn readable(text: &str) -> Vec<String> {
    let mut notes = vec![];
    let crlf = |sign: char, header: &str| {
        text.split('\n')
            .zip(text.split('\n').skip(1))
            .filter(|(line, next)| {
                line.starts_with(sign) && !line.starts_with(header) && !next.starts_with('\\')
            })
            .map(|(line, _)| line.ends_with('\r'))
            .reduce(|a, b| a || b)
    };
    match (crlf('-', "--- "), crlf('+', "+++ ")) {
        (Some(false), Some(true)) => notes.push("Line endings changed from LF to CRLF."),
        (Some(true), Some(false)) => notes.push("Line endings changed from CRLF to LF."),
        _ => {}
    }
    let mut lines = vec![];
    let mut cut = false;
    for line in text.lines() {
        let end = line.char_indices().nth(LINE_LIMIT);
        cut |= end.is_some();
        lines.push(end.map_or(line.into(), |(i, _)| format!("{}…", &line[..i])));
    }
    if cut {
        notes.push("Long lines are cut off here.");
    }
    lines.splice(0..0, notes.into_iter().map(str::to_owned));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::fixture_git;

    #[test]
    fn rejects_revisions_and_non_file_paths() {
        let root = Path::new(".");
        for id in ["HEAD", "--all", &"1".repeat(39), &"z".repeat(64)] {
            assert_eq!(
                patch(root, id, "file").unwrap_err().to_string(),
                "Invalid commit ID",
                "{id:?}"
            );
        }
        for path in [
            "", ".", "/abs", "C:/abs", "../a", "a/../b", "a\\..\\b", "a\0b", "a/",
        ] {
            assert_eq!(
                patch(root, &"1".repeat(40), path).unwrap_err().to_string(),
                "Expected a repository-relative file path",
                "{path:?}"
            );
        }
    }

    #[test]
    fn root_binary_and_first_parent_file_diffs() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let run = |args: &[&str]| fixture_git(root, args);
        run(&["init", "-q", "-b", "main"])?;
        fs::write(root.join("[x].txt"), "one\n")?;
        fs::write(root.join("x.txt"), "unrelated\n")?;
        fs::write(root.join("blob"), [0, 1, 2])?;
        run(&["add", "."])?;
        run(&["commit", "-qm", "root"])?;
        let first = run(&["rev-parse", "HEAD"])?;
        let added = patch(root, &first, "[x].txt")?;
        assert!(added.starts_with("diff --git a/[x].txt b/[x].txt"));
        assert!(added.contains("--- /dev/null") && added.contains("+one"));
        assert!(!added.contains("unrelated"));
        assert!(patch(root, &first, "blob")?.contains("Binary files"));

        run(&["switch", "-qc", "feature"])?;
        fs::write(root.join("[x].txt"), "two\n")?;
        run(&["mv", "x.txt", "renamed"])?;
        run(&["commit", "-qam", "edit"])?;
        run(&["switch", "-q", "main"])?;
        run(&["merge", "-q", "--no-ff", "-m", "merge", "feature"])?;
        let merge = run(&["rev-parse", "HEAD"])?;
        fs::write(root.join("[x].txt"), "dirty\n")?;
        let changed = patch(root, &merge, "[x].txt")?;
        assert!(changed.contains("@@") && changed.contains("-one\n+two"));
        assert!(!changed.contains("dirty"));
        assert!(patch(root, &merge, "x.txt")?.contains("+++ /dev/null"));
        assert!(patch(root, &merge, "renamed")?.contains("new file mode"));
        assert!(patch(root, &merge, "blob")?.is_empty());
        Ok(())
    }

    #[test]
    fn submodule_updates_show_both_commits() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let run = |args: &[&str]| fixture_git(root, args);
        run(&["init", "-q"])?;
        for c in ["1", "2"] {
            let link = format!("160000,{},lib", c.repeat(40));
            run(&["update-index", "--add", "--cacheinfo", &link])?;
            run(&["commit", "-qm", "bump"])?;
        }
        let changed = patch(root, &run(&["rev-parse", "HEAD"])?, "lib")?;
        for line in ["-Subproject commit 1111", "+Subproject commit 2222"] {
            assert!(changed.contains(line), "{changed:?}");
        }
        Ok(())
    }

    #[test]
    fn uncommitted_files_show_what_a_commit_would_change() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let run = |args: &[&str]| fixture_git(root, args);
        let shown = |path: &str| working(root, path).map(|lines| lines.join("\n"));
        run(&["init", "-q", "-b", "main"])?;
        // Personal Git settings must not reach the view.
        run(&["config", "diff.noprefix", "true"])?;
        run(&["config", "diff.external", "false"])?;
        run(&["config", "core.autocrlf", "false"])?;
        fs::write(root.join("first"), "one\ntwo")?;
        let first = "+one\n+two\n\\ No newline at end of file";
        assert!(shown("first")?.ends_with(first), "no commits yet");
        run(&["add", "first"])?;
        assert!(shown("first")?.ends_with(first), "staged, no commits yet");
        fs::remove_file(root.join("first"))?;
        assert_eq!(shown("first")?, "Only the staged version has changes.");

        fs::create_dir(root.join("src"))?;
        for (name, text) in [
            ("src/hinta lista ä.txt", "tee 4\nkahvi 3\n"),
            ("gone", "old\n"),
            ("endings", "a\nb\n"),
            ("windows", "a\r\nb"),
            ("local", "x\n"),
            ("staged", "x\n"),
            ("same", "x\n"),
        ] {
            fs::write(root.join(name), text)?;
        }
        run(&["add", "."])?;
        run(&["commit", "-qm", "base"])?;

        // One view for staged and unstaged edits.
        let path = "src/hinta lista ä.txt";
        fs::write(root.join(path), "tee 5\nkahvi 3\n")?;
        run(&["add", "."])?;
        fs::write(root.join(path), "tee 5\nkahvi 3\nvesi 0")?;
        let text = shown(path)?;
        assert!(
            text.starts_with("diff --git a/src/hinta lista ä.txt b/src/hinta lista ä.txt"),
            "{text}"
        );
        assert!(
            text.ends_with("-tee 4\n+tee 5\n kahvi 3\n+vesi 0\n\\ No newline at end of file"),
            "{text}"
        );

        fs::remove_file(root.join("gone"))?;
        let text = shown("gone")?;
        assert!(text.starts_with("diff --git") && text.ends_with("@@ -1 +0,0 @@\n-old"));

        fs::write(root.join("endings"), "a\r\nb\r\n")?;
        let text = shown("endings")?;
        assert!(text.starts_with("Line endings changed from LF to CRLF.\n"));
        assert!(text.ends_with("-a\n-b\n+a\n+b"));
        // A last line without an ending says nothing about the others.
        fs::write(root.join("windows"), "a\r\nb\r\nc\r\n")?;
        assert!(shown("windows")?.starts_with("diff --git"));

        // Committing now would still take these from the index.
        run(&["rm", "-q", "--cached", "local"])?;
        for ignore in ["", "local"] {
            fs::write(root.join(".gitignore"), ignore)?;
            let text = shown("local")?;
            assert!(text.starts_with("Git no longer tracks this file. It is still on disk.\n"));
            assert!(text.ends_with("\n-x"));
        }
        // Ignored since it was chosen in the list.
        fs::write(root.join("local.log"), "x\n")?;
        assert!(shown("local.log")?.ends_with("+x"));
        fs::write(root.join(".gitignore"), "local*")?;
        assert_eq!(shown("local.log")?, "No changes since the last commit.");
        fs::write(root.join("staged"), "y\n")?;
        run(&["add", "staged"])?;
        fs::write(root.join("staged"), "x\n")?;
        assert_eq!(shown("staged")?, "Only the staged version has changes.");
        // A conflict where the other branch only deleted the file.
        run(&["checkout", "-qfb", "side"])?;
        run(&["rm", "-q", "same"])?;
        run(&["commit", "-qm", "side"])?;
        run(&["checkout", "-q", "main"])?;
        fs::write(root.join("same"), "y\n")?;
        run(&["commit", "-qam", "main"])?;
        assert!(run(&["merge", "-q", "side"]).is_err());
        assert_eq!(
            shown("same")?,
            "This file has a merge conflict. The saved file matches the last commit."
        );
        run(&["reset", "-q", "--hard"])?;
        assert_eq!(shown("same")?, "No changes since the last commit.");
        assert_eq!(shown("missing")?, "No changes since the last commit.");
        Ok(())
    }

    #[test]
    fn unusual_files_get_a_plain_answer() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let run = |args: &[&str]| fixture_git(root, args);
        let shown = |path: &str| working(root, path).map(|lines| lines.join("\n"));
        run(&["init", "-q"])?;
        fs::write(root.join("big"), "a\n")?;
        run(&["add", "."])?;
        run(&["commit", "-qm", "base"])?;

        fs::write(root.join("photo.png"), [137, b'P', 0, 1])?;
        assert_eq!(shown("photo.png")?, "New binary file");
        run(&["add", "photo.png"])?;
        assert!(shown("photo.png")?.ends_with("b/photo.png differ"));

        // Tracked and untracked files share one size limit.
        for name in ["big", "log"] {
            fs::write(root.join(name), "text\n".repeat(LIMIT / 5 + 1))?;
            assert_eq!(shown(name)?, "This change is too large to show here.");
        }
        fs::write(root.join("app.min.js"), "é".repeat(900_000))?;
        let lines = working(root, "app.min.js")?;
        assert_eq!(lines[0], "Long lines are cut off here.");
        assert!(lines.iter().all(|l| l.chars().count() <= LINE_LIMIT + 1));

        fs::create_dir(root.join("lib"))?;
        fixture_git(&root.join("lib"), &["init", "-q"])?;
        assert_eq!(shown("lib/")?, "This folder is a separate Git repository.");
        // Git status lists a submodule for new files in it alone.
        fixture_git(
            &root.join("lib"),
            &["commit", "-qm", "lib", "--allow-empty"],
        )?;
        run(&["add", "lib"])?;
        run(&["commit", "-qm", "lib"])?;
        fs::write(root.join("lib/new"), "")?;
        assert!(shown("lib")?.ends_with("-dirty"));
        fs::create_dir(root.join("vendor"))?;
        let submodule = |commit: &str| {
            let link = format!("160000,{},vendor", commit.repeat(40));
            run(&["update-index", "--add", "--cacheinfo", &link])
        };
        submodule("1")?;
        run(&["commit", "-qm", "submodule"])?;
        submodule("2")?;
        let text = shown("vendor")?;
        assert!(
            text.contains("-Subproject commit 1111") && text.contains("+Subproject commit 2222")
        );

        for path in ["", "..", "../secret", "/etc/hosts", "a/../../b"] {
            assert!(working(root, path).is_err(), "{path}");
        }
        // A failure gives the reason, not the command and its whole output.
        fs::write(root.join(".git/index"), "damaged")?;
        let error = format!("{:#}", working(root, "big").unwrap_err());
        assert!(!error.contains("exit") && !error.contains('\n'), "{error}");
        assert!(error.starts_with("Could not compare this file · "));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_link_shows_its_target_and_never_the_file_behind_it() -> Result<()> {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("repo");
        fs::create_dir(&root)?;
        fs::write(temp.path().join("secret"), "token\n")?;
        let run = |args: &[&str]| fixture_git(&root, args);
        run(&["init", "-q"])?;
        // Even a staged file in a folder that is now a link elsewhere.
        fs::create_dir(root.join("folder"))?;
        fs::write(root.join("folder/secret"), "mine\n")?;
        run(&["add", "."])?;
        fs::remove_dir_all(root.join("folder"))?;
        symlink("..", root.join("folder"))?;
        for path in ["folder", "folder/secret"] {
            assert!(!working(&root, path)?.join("\n").contains("token"));
        }
        assert!(working(&root, "folder")?.contains(&"+..".into()));
        run(&["rm", "-rqf", "--cached", "folder"])?;
        fs::write(root.join("notes"), "mine\n")?;
        run(&["add", "notes"])?;
        run(&["commit", "-qm", "base"])?;
        fs::remove_file(root.join("notes"))?;
        for name in ["notes", "new"] {
            symlink("../secret", root.join(name))?;
            let text = working(&root, name)?.join("\n");
            assert!(text.contains("\n+../secret\n"), "{text}");
            assert!(!text.contains("token"));
        }
        Ok(())
    }
}
