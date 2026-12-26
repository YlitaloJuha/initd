//! Read local commit objects only. Never fetch missing objects from a partial clone.
use crate::process;
use anyhow::{Context, Result, ensure};
use std::{path::Path, process::Command};

#[derive(Clone, Debug, Default)]
pub struct Commit {
    pub id: String,
    pub parents: Vec<String>,
    pub subject: String,
    pub author: String,
    pub timestamp: i64,
    pub refs: Vec<String>,
    pub head: bool,
}

#[derive(Default, Debug)]
pub struct Log {
    pub commits: Vec<Commit>,
    pub more: bool,
}

#[derive(Debug, Default)]
pub struct Details {
    pub message: String,
    pub files: Vec<(String, String)>,
}

pub(super) fn git(root: &Path) -> Result<Command> {
    let mut cmd = super::git(root)?;
    cmd.env("GIT_ALLOW_PROTOCOL", "")
        .args(["--no-pager", "--no-replace-objects"]);
    Ok(cmd)
}

fn history(root: &Path) -> Result<Command> {
    let mut cmd = git(root)?;
    cmd.args([
        "log",
        "-z",
        "--encoding=UTF-8",
        "--no-color",
        "--no-notes",
        "--no-show-signature",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
    ]);
    Ok(cmd)
}

pub(super) fn object_id(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|c| c.is_ascii_hexdigit())
}

/// Empty on a branch without commits, where --revs-only prints no ID.
pub(super) fn head(root: &Path) -> Result<String> {
    let bytes = process::output(
        git(root)?.args(["rev-parse", "--revs-only", "HEAD"]),
        5,
        128,
    )?;
    let head = std::str::from_utf8(&bytes)?.trim();
    ensure!(head.is_empty() || object_id(head), "Invalid Git HEAD");
    Ok(head.to_owned())
}

const FIELDS: &str = "--format=%H%x00%P%x00%s%x00%an%x00%at%x00%D";

/// One commit by its full ID.
pub fn commit(root: &Path, id: &str) -> Result<Commit> {
    ensure!(object_id(id), "Expected a full commit ID");
    let mut cmd = history(root)?;
    cmd.args(["--no-walk", "--max-count=1", "--no-patch"]);
    let bytes = process::output(cmd.args([FIELDS, id, "--"]), 10, 1024 * 1024)?;
    let log = parse_log(&String::from_utf8_lossy(&bytes), "", 1)?;
    log.commits.into_iter().next().context("Expected a commit")
}

pub fn log(root: &Path, all: bool, limit: usize) -> Result<Log> {
    // Other branches may still have commits when this one has none, and a
    // detached HEAD may belong to none of them.
    let head = head(root)?;
    if head.is_empty() && !all {
        return Ok(Log::default());
    }
    let count = i32::try_from(limit)?
        .checked_add(1)
        .context("Log limit too large")?;
    let mut cmd = history(root)?;
    cmd.args([
        "--topo-order",
        "--no-patch",
        "--decorate=full",
        "--decorate-refs=HEAD",
        "--decorate-refs=refs/heads",
        "--decorate-refs=refs/remotes",
        "--decorate-refs=refs/tags",
        FIELDS,
    ])
    .arg(format!("--max-count={count}"));
    if !head.is_empty() {
        cmd.arg(&head);
    }
    if all {
        cmd.args(["--branches", "--remotes", "--tags"]);
    }
    let bytes = process::output(cmd.arg("--"), 12, 8 * 1024 * 1024)?;
    parse_log(&String::from_utf8_lossy(&bytes), &head, limit)
}

fn label(s: &str) -> Option<String> {
    let s = s.strip_prefix("HEAD -> ").unwrap_or(s);
    if let Some(branch) = s.strip_prefix("refs/heads/") {
        Some(branch.to_owned())
    } else if let Some(remote) = s.strip_prefix("refs/remotes/") {
        (!remote.ends_with("/HEAD")).then(|| remote.to_owned())
    } else {
        s.strip_prefix("tag: refs/tags/")
            .map(|tag| format!("tag: {tag}"))
    }
}

fn parse_log(text: &str, head: &str, limit: usize) -> Result<Log> {
    let mut fields = text.split_terminator('\0');
    let mut log = Log::default();
    while let Some(id) = fields.next() {
        if log.commits.len() == limit {
            log.more = true;
            break;
        }
        let mut next = || fields.next().context("Incomplete Git log");
        let parents = next()?
            .split_ascii_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        ensure!(
            object_id(id) && parents.iter().all(|p| p.len() == id.len() && object_id(p)),
            "Invalid commit or parent ID"
        );
        log.commits.push(Commit {
            id: id.into(),
            parents,
            subject: next()?.to_owned(),
            author: next()?.to_owned(),
            // Git prints nothing for a missing or negative date. MIN has no
            // local time, so the view leaves it blank.
            timestamp: next()?.parse().unwrap_or(i64::MIN),
            refs: next()?.split(", ").filter_map(label).collect(),
            head: id == head,
        });
    }
    Ok(log)
}

pub fn details(root: &Path, id: &str) -> Result<Details> {
    ensure!(object_id(id), "Expected a full commit ID");
    let bytes = process::output(
        history(root)?.args([
            "--no-walk",
            "--max-count=1",
            "--format=%H%x00%B",
            "--name-status",
            "--root",
            "--diff-merges=first-parent",
            id,
            "--",
        ]),
        10,
        4 * 1024 * 1024,
    )?;
    let text = String::from_utf8_lossy(&bytes);
    let mut fields = text.split_terminator('\0');
    ensure!(
        fields.next().is_some_and(|s| s.eq_ignore_ascii_case(id)),
        "Expected a commit"
    );
    let message = fields
        .next()
        .context("Missing commit message")?
        .trim_end()
        .to_owned();
    let mut files = Vec::new();
    // A single newline separates the pretty format from --name-status.
    // File names, unlike status fields, must never be split on whitespace.
    while let Some(status) = fields.next() {
        let status = status.trim_start_matches('\n');
        let path = fields.next().context("Incomplete Git change")?;
        ensure!(
            matches!(status, "A" | "M" | "D" | "T") && !path.is_empty(),
            "Invalid Git change"
        );
        files.push((status.to_owned(), path.to_owned()));
    }
    Ok(Details { message, files })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::fixture_git;

    #[test]
    fn full_ids_and_nul_fields() -> Result<()> {
        let id = "a".repeat(64);
        let p = "b".repeat(64);
        let data = format!(
            "{id}\0{p}\0one | two\0author\0-1\0HEAD -> refs/heads/main, refs/remotes/origin/HEAD, tag: refs/tags/test\0{p}\0\0\0author\0-2\0\0"
        );
        let log = parse_log(&data, &id, 2)?;
        assert_eq!(log.commits.len(), 2);
        assert_eq!(log.commits[0].refs, ["main", "tag: test"]);
        assert_eq!(log.commits[0].timestamp, -1);
        assert!(log.commits[1].parents.is_empty());
        assert!(!log.more);
        assert!(parse_log(&data, &id, 1)?.more);
        let option = format!("{:a<40}", "--output=");
        for bad in ["HEAD", "--all", "aabbcc", &"z".repeat(40), &option] {
            assert!(!object_id(bad));
        }
        let short = "b".repeat(40);
        for (id, parent) in [
            (&option, ""),
            (&id, &option),
            (&id, &"z".repeat(64)),
            (&id, &short),
        ] {
            let row = format!("{id}\0{parent}\0subject\0author\01\0\0");
            assert!(parse_log(&row, id, 2).is_err(), "{id} {parent}");
        }
        Ok(())
    }

    #[test]
    fn local_dag_and_first_parent_changes() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let run = |args: &[&str]| -> Result<()> {
            process::output(
                git(root)?
                    .args([
                        "-c",
                        "user.name=Test Writer",
                        "-c",
                        "user.email=test@example.invalid",
                        "-c",
                        "commit.gpgSign=false",
                        "-c",
                        "tag.gpgSign=false",
                        "-c",
                        "core.hooksPath=.git/disabled-hooks",
                    ])
                    .args(args),
                10,
                8192,
            )?;
            Ok(())
        };
        run(&["init", "-q", "-b", "main"])?;
        for all in [true, false] {
            assert!(log(root, all, 10)?.commits.is_empty());
        }
        std::fs::write(root.join("base"), "start")?;
        run(&["add", "base"])?;
        run(&["commit", "-qm", "root", "-m", "details"])?;
        run(&["checkout", "-qb", "topic"])?;
        std::fs::write(root.join("new file"), "topic")?;
        run(&["add", "new file"])?;
        run(&["commit", "-qm", "topic"])?;
        run(&["tag", "v1"])?;
        run(&["update-ref", "refs/remotes/origin/topic", "HEAD"])?;
        run(&["checkout", "-q", "main"])?;
        assert_eq!(log(root, false, 10)?.commits.len(), 1);
        let all = log(root, true, 10)?;
        assert_eq!(all.commits.len(), 2);
        let topic = &all.commits[0];
        assert_eq!(topic.subject, "topic");
        for label in ["topic", "origin/topic", "tag: v1"] {
            assert!(topic.refs.iter().any(|r| r == label));
        }
        let first = &all.commits[1];
        assert!(first.head && first.parents.is_empty());
        assert!(!first.author.is_empty());
        let info = details(root, &first.id)?;
        assert_eq!(info.message, "root\n\ndetails");
        assert_eq!(info.files, [("A".into(), "base".into())]);
        run(&["merge", "--no-ff", "-qm", "merge", "topic"])?;
        let page = log(root, false, 1)?;
        assert!(page.more && page.commits[0].head);
        assert_eq!(
            page.commits[0].parents,
            [first.id.as_str(), topic.id.as_str()]
        );
        let merged = details(root, &page.commits[0].id)?;
        assert_eq!(merged.files, [("A".into(), "new file".into())]);
        run(&["checkout", "-q", "--detach"])?;
        run(&["commit", "-qm", "detached", "--allow-empty"])?;
        let page = log(root, true, 10)?;
        assert_eq!(page.commits.len(), 4);
        assert!(page.commits[0].head && !page.more);
        assert!(details(root, &page.commits[0].id)?.files.is_empty());
        // Imported history can hold dates that Git itself cannot print.
        let tree = fixture_git(root, &["rev-parse", "HEAD^{tree}"])?;
        let object = root.join("commit");
        std::fs::write(
            &object,
            format!(
                "tree {tree}\nauthor Old <old@example.invalid> -86400 +0000\n\
                 committer Old <old@example.invalid> 1700000000 +0000\n\nimported\n"
            ),
        )?;
        let old = fixture_git(
            root,
            &["hash-object", "-t", "commit", "-w", "--literally", "commit"],
        )?;
        run(&["update-ref", "refs/heads/imported", &old])?;
        let page = log(root, true, 10)?;
        assert_eq!(page.commits.len(), 5);
        assert!(
            page.commits
                .iter()
                .any(|c| c.id == old && c.subject == "imported")
        );
        Ok(())
    }
}
