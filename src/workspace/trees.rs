//! Session paths remain ordinary folders. A separate creation journal lets us
//! find linked checkouts even if the process exits before saving the tab.
use super::{history, normalise, process};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Tree {
    pub source: PathBuf,
    pub path: PathBuf,
    pub branch: String,
    pub target: String,
    id: String,
}
#[derive(Clone)]
pub(crate) struct Review {
    pub base: String,
    pub tip: String,
    pub summary: Arc<str>,
    pub pages: Option<Box<FileReview>>,
    pub merged: bool,
    pub blocked: Option<&'static str>,
    pub forward: bool,
}

/// A large review stays bound to the same commits. Keep only the current
/// patch in memory and require explicit progress through the full file list.
#[derive(Clone)]
pub(crate) struct FileReview {
    ancestor: String,
    pub files: Arc<[String]>,
    pub index: usize,
    pub patch: Option<Arc<str>>,
    pub line_offsets: Arc<[usize]>,
    pub incomplete: bool,
}

impl Review {
    pub fn all_visible(&self) -> bool {
        self.pages
            .as_ref()
            .is_none_or(|pages| !pages.incomplete && pages.index == pages.files.len())
    }
}

fn file_review(root: &Path, ancestor: &str, tip: &str) -> Result<FileReview> {
    let mut cmd = command(root)?;
    cmd.args([
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
        "--name-only",
        "-z",
        ancestor,
        tip,
    ]);
    // Never round-trip a lossy path or treat a newline in a name as a separator.
    let names = String::from_utf8(process::output(&mut cmd, 120, 2 * 1024 * 1024)?)
        .context("Review non-Unicode filenames in Git")?;
    let files: Vec<_> = names.split_terminator('\0').map(str::to_owned).collect();
    ensure!(
        !files.is_empty(),
        "No files in the patch. Refresh the review."
    );
    Ok(FileReview {
        ancestor: ancestor.to_owned(),
        files: files.into(),
        index: 0,
        patch: None,
        line_offsets: Arc::default(),
        incomplete: false,
    })
}

fn path_str(p: &Path) -> Result<&str> {
    p.to_str().context("Git needs a Unicode path")
}
/// Git without anything that the person's environment or hooks could add.
pub(super) fn command(root: &Path) -> Result<Command> {
    let mut cmd = history::git(root)?;
    for (key, _) in std::env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
            && !matches!(
                key.to_str(),
                Some("GIT_ALLOW_PROTOCOL" | "GIT_NO_LAZY_FETCH")
            )
        {
            cmd.env_remove(key);
        }
    }
    cmd.args([
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "submodule.recurse=false",
        "-c",
        "core.untrackedCache=false",
        "-c",
        "core.ignoreStat=false",
        // verify and automation_ready read absolute links.
        "-c",
        "worktree.useRelativePaths=false",
    ]);
    Ok(cmd)
}
fn git(root: &Path, args: &[&str]) -> Result<String> {
    let mut cmd = command(root)?;
    cmd.args(args);
    // The path list grows with the project, a patch is for reading.
    let megabytes = if args[0] == "ls-files" { 64 } else { 2 };
    let bytes = process::output(&mut cmd, 120, megabytes * 1024 * 1024)?;
    // A patch holds file contents in whatever encoding the project uses.
    Ok(String::from_utf8_lossy(&bytes)
        .trim_end_matches(['\r', '\n'])
        .to_owned())
}
pub(super) fn root(p: &Path) -> Result<()> {
    ensure!(
        normalise(p)? == p
            && normalise(Path::new(&git(p, &["rev-parse", "--show-toplevel"])?))? == p,
        "Choose an unchanged Git repository root"
    );
    Ok(())
}
pub(super) fn branch(p: &Path) -> Result<String> {
    // --short turns "v1" into "heads/v1" once a tag has the same name.
    let name = git(p, &["symbolic-ref", "HEAD"]).context("Check out a local branch first")?;
    let name = name
        .strip_prefix("refs/heads/")
        .context("Check out a local branch first")?;
    Ok(name.to_owned())
}
pub(super) fn head(p: &Path) -> Result<String> {
    git(p, &["rev-parse", "--verify", "HEAD^{commit}"]).context("Commit the initial project first")
}
pub(super) fn admin(p: &Path) -> Result<PathBuf> {
    normalise(Path::new(&git(p, &["rev-parse", "--absolute-git-dir"])?))
}
/// What was begun in a checkout and still waits for the person, given its Git folder.
pub(super) fn unfinished(dir: &Path) -> Result<Option<&'static str>> {
    for (name, what) in [
        ("MERGE_HEAD", "merge"),
        ("CHERRY_PICK_HEAD", "cherry-pick"),
        ("REVERT_HEAD", "revert"),
        ("rebase-merge", "rebase"),
        ("rebase-apply", "rebase"),
        ("sequencer", "cherry-pick or revert"),
        ("BISECT_LOG", "bisect"),
    ] {
        if dir.join(name).try_exists()? {
            return Ok(Some(what));
        }
    }
    Ok(None)
}
fn clean(p: &Path, remove: bool) -> Result<()> {
    let dir = admin(p)?;
    ensure!(
        unfinished(&dir)?.is_none() && !dir.join("index.lock").try_exists()?,
        "Finish the current Git operation in {}",
        p.display()
    );
    ensure!(
        git(
            p,
            &[
                "status",
                "--porcelain=v1",
                "-z",
                if remove { "--ignored" } else { "--ignored=no" },
                "--untracked-files=all",
                "--ignore-submodules=none"
            ]
        )?
        .is_empty(),
        "Save or move pending files{} before continuing in {}",
        if remove {
            " (including ignored files)"
        } else {
            ""
        },
        p.display()
    );
    ensure!(
        git(p, &["ls-files", "-v", "-z"])?
            .split_terminator('\0')
            .all(|line| line.starts_with("H ")),
        "Check for hidden index changes first"
    );
    Ok(())
}
fn slug(s: &str) -> String {
    let words = s
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase();
    if words.is_empty() {
        "session".into()
    } else {
        words.chars().take(36).collect()
    }
}
fn checkout_name(source: &Path, suffix: &str) -> String {
    format!(
        "{}-initd-{suffix}",
        slug(&source.file_name().unwrap_or_default().to_string_lossy()),
    )
}

fn branch_name(source: &Path, label: &str, suffix: &str) -> String {
    let name = source.file_name().unwrap_or_default().to_string_lossy();
    format!("initd/{}-{}-{suffix}", slug(&name), slug(label))
}

// No ID is allocated until the user actually starts the new session.
pub(crate) fn preview_destination(source: &Path, label: &str) -> (String, String) {
    (checkout_name(source, "…"), branch_name(source, label, "…"))
}

fn read_record(profile: &Path, file: &Path) -> Result<Tree> {
    let t: Tree = serde_json::from_slice(&fs::read(file)?)?;
    ensure!(
        uuid::Uuid::parse_str(&t.id)?.simple().to_string() == t.id
            && file == t.record(profile)
            && t.path
                == t.source
                    .with_file_name(checkout_name(&t.source, &t.id[..12]))
            && t.branch.starts_with("initd/")
            && t.branch.ends_with(&t.id[..12]),
        "Invalid worktree journal"
    );
    Ok(t)
}

/// Keep valid ownership records usable even if an unrelated file is damaged.
/// Never guess the owner of an invalid checkout or change its files.
pub(crate) fn load_records(profile: &Path, warnings: &mut Vec<String>) -> Result<Vec<Tree>> {
    let dir = profile.join("linked");
    if !dir.try_exists()? {
        return Ok(vec![]);
    }
    let mut trees = vec![];
    for entry in fs::read_dir(&dir)? {
        let file = match entry {
            Ok(entry) => entry.path(),
            Err(e) => {
                warnings.push(format!("Could not read a linked directory entry · {e}"));
                continue;
            }
        };
        if file.extension().is_some_and(|e| e == "json") {
            match read_record(profile, &file) {
                Ok(tree) => trees.push(tree),
                Err(e) => warnings.push(format!("Check worktree record {} · {e}", file.display())),
            }
        }
    }
    Ok(trees)
}

#[cfg(test)]
pub(crate) fn list(profile: &Path) -> Result<Vec<Tree>> {
    let mut warnings = vec![];
    let trees = load_records(profile, &mut warnings)?;
    ensure!(warnings.is_empty(), "{}", warnings.join("\n"));
    Ok(trees)
}

impl Tree {
    fn record(&self, profile: &Path) -> PathBuf {
        profile.join("linked").join(format!("{}.json", self.id))
    }
    pub fn create(profile: &Path, source: &Path, label: &str) -> Result<Self> {
        ensure!(
            !super::loose::is(source),
            "Keep these files in a folder of your own before making a worktree."
        );
        root(source)?;
        let target = branch(source)?;
        let base = head(source)?;
        let dir = profile.join("linked");
        fs::create_dir_all(&dir)?;
        let dir = normalise(&dir)?;
        ensure!(
            !dir.starts_with(source),
            "Keep the profile outside the repository"
        );
        let id = uuid::Uuid::new_v4().simple().to_string();
        let t = Self {
            source: source.into(),
            path: source.with_file_name(checkout_name(source, &id[..12])),
            branch: branch_name(source, label, &id[..12]),
            target,
            id,
        };
        ensure!(
            t.path
                .symlink_metadata()
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
            "Worktree path already exists or is inaccessible"
        );
        let mut file = tempfile::NamedTempFile::new_in(&dir)?;
        file.write_all(&serde_json::to_vec(&t)?)?;
        file.as_file().sync_all()?;
        file.persist_noclobber(t.record(profile))?;
        git(
            source,
            &[
                "worktree",
                "add",
                "-b",
                &t.branch,
                path_str(&t.path)?,
                &base,
            ],
        )
        .context("Creation interrupted. Check the worktree list before retrying")?;
        let mut marker = fs::File::create_new(admin(&t.path)?.join("initd-owner"))?;
        marker.write_all(t.id.as_bytes())?;
        marker.sync_all()?;
        t.verify()?;
        Ok(t)
    }
    // Timer checks must not spawn blocking Git commands on the UI thread.
    pub(crate) fn automation_ready(&self) -> Result<()> {
        ensure!(normalise(&self.path)? == self.path, "Worktree moved");
        let link = self.path.join(".git");
        let text = fs::read_to_string(&link)?;
        let admin = Path::new(
            text.trim_end()
                .strip_prefix("gitdir: ")
                .context("Missing Git directory")?,
        );
        ensure!(
            admin.is_absolute()
                && normalise(admin)? == admin
                && admin.file_name() == self.path.file_name()
                && fs::read_to_string(admin.join("initd-owner"))? == self.id
                && normalise(Path::new(
                    fs::read_to_string(admin.join("gitdir"))?.trim_end()
                ))? == link
                && fs::read_to_string(admin.join("HEAD"))?.trim_end()
                    == format!("ref: refs/heads/{}", self.branch),
            "Worktree identity or branch changed"
        );
        Ok(())
    }

    pub fn verify(&self) -> Result<()> {
        root(&self.source)?;
        root(&self.path)?;
        let common = normalise(Path::new(&git(
            &self.source,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?))?;
        let dir = admin(&self.path)?;
        ensure!(
            dir == common
                .join("worktrees")
                .join(checkout_name(&self.source, &self.id[..12]))
                && fs::read_to_string(dir.join("initd-owner"))? == self.id
                && normalise(Path::new(
                    fs::read_to_string(dir.join("gitdir"))?.trim_end()
                ))? == self.path.join(".git")
                && branch(&self.path)? == self.branch
                && branch(&self.source)? == self.target,
            "Worktree identity or branch changed. Inspect Git and restore the original branches first"
        );
        Ok(())
    }
    pub fn review(&self) -> Result<Review> {
        self.verify()?;
        let base = head(&self.source)?;
        let tip = head(&self.path)?;
        let ancestor = git(&self.source, &["merge-base", &base, &tip])?;
        let commits = git(
            &self.source,
            &[
                "log",
                "--no-color",
                "--no-notes",
                "--format=%h %s",
                &format!("{base}..{tip}"),
            ],
        )?;
        let patch = git(
            &self.source,
            &[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--stat",
                "--patch",
                "--no-color",
                &ancestor,
                &tip,
            ],
        );
        let (summary, pages) = match patch {
            Ok(text) => (text, None),
            Err(e) if e.to_string() == process::TOO_LARGE => {
                let pages = file_review(&self.source, &ancestor, &tip)?;
                let names = pages
                    .files
                    .iter()
                    .map(|name| name.escape_debug().to_string())
                    .collect::<Vec<_>>()
                    .join("\n");
                (names, Some(Box::new(pages)))
            }
            Err(e) => return Err(e),
        };
        let merged = ancestor == tip;
        let status = git(
            &self.path,
            &[
                "status",
                "--porcelain=v1",
                "--untracked-files=normal",
                "--ignore-submodules=none",
                if merged {
                    "--ignored=matching"
                } else {
                    "--ignored=no"
                },
            ],
        )?;
        let blocked = if admin(&self.path)?.join("MERGE_HEAD").try_exists()? {
            Some(
                "Merge in progress. Resolve conflicts, stage and commit in the isolated checkout, or run git merge --abort there. Then review again.",
            )
        } else if merged && !status.is_empty() {
            Some(
                "Commits integrated. Save or move pending files, including ignored files marked !!, before removal. Then review again.",
            )
        } else if !status.is_empty() {
            Some("Commit or move pending changes in the isolated checkout, then review again.")
        } else {
            None
        };
        Ok(Review {
            merged,
            blocked,
            forward: ancestor == base && tip != base,
            summary: format!(
                "{} → {}\n{commits}\n{}\n\nPending in worktree\n{}",
                &tip[..12],
                &base[..12],
                summary,
                if status.is_empty() { "Clean" } else { &status }
            )
            .into(),
            pages,
            base,
            tip,
        })
    }
    pub fn next_file(&self, mut review: Review) -> Result<Review> {
        self.verify()?;
        ensure!(
            head(&self.source)? == review.base && head(&self.path)? == review.tip,
            "Commits changed. Review again"
        );
        let pages = review.pages.as_mut().context("No file review")?;
        if pages.patch.take().is_some() {
            pages.index += 1;
        }
        let Some(name) = pages.files.get(pages.index) else {
            return Ok(review);
        };
        let patch = git(
            &self.source,
            &[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--no-renames",
                &pages.ancestor,
                &review.tip,
                "--",
                // A literal name still matches descendants when a file becomes
                // a directory or vice versa. Give those paths their own pages.
                &format!(":(literal){name}"),
                &format!(":(exclude,literal){name}/"),
            ],
        );
        pages.patch = Some(match patch {
            Ok(text) if !text.is_empty() => text.into(),
            Err(e) if e.to_string() == process::TOO_LARGE => {
                pages.incomplete = true;
                "This file’s patch exceeds 2 MiB. Check it in Git. Fast-forward is unavailable."
                    .into()
            }
            Err(e) => return Err(e),
            _ => anyhow::bail!("No patch for this file. Refresh the review."),
        });
        // Layout is virtualized. Compute byte offsets once on the worker, never per frame.
        let text = pages.patch.as_deref().unwrap();
        let mut offsets = vec![0];
        offsets.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        if offsets.last() != Some(&text.len()) {
            offsets.push(text.len());
        }
        pages.line_offsets = offsets.into();
        Ok(review)
    }

    pub fn finish(&self, profile: &Path, r: &Review, remove: bool) -> Result<()> {
        ensure!(
            r.all_visible(),
            "Review every changed file before continuing"
        );
        self.verify()?;
        clean(&self.path, remove)?;
        if !remove {
            clean(&self.source, false)?;
        }
        self.verify()?;
        ensure!(
            head(&self.source)? == r.base && head(&self.path)? == r.tip,
            "Commits changed. Review again"
        );
        if remove {
            ensure!(r.merged, "Unmerged commits. Keep this worktree");
            git(&self.source, &["worktree", "remove", path_str(&self.path)?])?;
            fs::remove_file(self.record(profile))?;
        } else {
            ensure!(
                r.forward,
                "Histories diverged. Resolve in the isolated checkout and review again"
            );
            git(
                &self.source,
                &[
                    "merge",
                    "--ff-only",
                    "--no-overwrite-ignore",
                    "--no-autostash",
                    &r.tip,
                ],
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::workspace::fixture_git as run;

    pub(crate) fn fixture() -> Result<(tempfile::TempDir, PathBuf, PathBuf)> {
        let d = tempfile::tempdir()?;
        let root = normalise(d.path())?;
        let src = root.join("demo project");
        fs::create_dir(&src)?;
        run(&src, &["init", "-b", "trunk"])?;
        fs::write(src.join(".gitattributes"), "* text eol=lf\n")?;
        fs::write(src.join("file"), "base\n")?;
        fs::write(src.join(".gitignore"), "cache\n")?;
        run(&src, &["add", "."])?;
        run(&src, &["commit", "-m", "base"])?;
        Ok((d, root.join("profile"), src))
    }
    #[test]
    fn large_review_requires_every_file_and_preserves_a_literal_path() -> Result<()> {
        let (_d, p, source) = fixture()?;
        let tree = Tree::create(&p, &source, "split review")?;
        for name in ["file[1]", "file1"] {
            fs::write(tree.path.join(name), format!("{}\n", name.repeat(225_000)))?;
        }
        run(&tree.path, &["add", "."])?;
        run(&tree.path, &["commit", "-m", "two files"])?;
        let mut r = tree.review()?;
        assert!(r.summary.contains("file[1]") && r.summary.contains("file1"));
        assert!(r.summary.contains("two files") && r.summary.ends_with("Clean"));
        assert!(!r.all_visible());
        assert!(tree.finish(&p, &r, false).is_err());
        for i in 0..2 {
            r = tree.next_file(r)?;
            let page = r.pages.as_ref().unwrap();
            assert_eq!(page.index, i);
            let patch = page.patch.as_deref().unwrap();
            assert!(patch.contains(&format!("+++ b/{}", page.files[i])));
            assert_eq!(patch.matches("diff --git").count(), 1);
            assert!(!r.all_visible());
        }
        r = tree.next_file(r)?;
        assert!(r.all_visible());
        tree.finish(&p, &r, false)?;
        assert_eq!(head(&source)?, head(&tree.path)?);
        Ok(())
    }

    #[test]
    fn large_review_separates_replaced_files_from_their_descendants() -> Result<()> {
        let (_d, p, source) = fixture()?;
        let tree = Tree::create(&p, &source, "change kind")?;
        let path = tree.path.join("file");
        for to_directory in [true, false] {
            if to_directory {
                fs::remove_file(&path)?;
                fs::create_dir(&path)?;
                for name in ["one", "two"] {
                    fs::write(path.join(name), "one line of text\n".repeat(68_000))?;
                }
            } else {
                fs::remove_file(path.join("one"))?;
                fs::remove_file(path.join("two"))?;
                fs::remove_dir(&path)?;
                fs::write(&path, "back")?;
            }
            run(&tree.path, &["add", "."])?;
            run(&tree.path, &["commit", "-m", "replace"])?;
            let mut r = tree.review()?;
            for _ in 0..3 {
                r = tree.next_file(r)?;
                let page = r.pages.as_ref().unwrap();
                assert_eq!(
                    page.patch.as_deref().unwrap().matches("diff --git").count(),
                    1
                );
            }
            r = tree.next_file(r)?;
            assert!(r.all_visible());
            tree.finish(&p, &r, false)?;
        }
        Ok(())
    }

    #[test]
    fn oversized_single_patch_never_allows_an_unseen_merge() -> Result<()> {
        let (_d, p, source) = fixture()?;
        let tree = Tree::create(&p, &source, "huge file")?;
        fs::write(tree.path.join("file"), "text line\n".repeat(220_000))?;
        run(&tree.path, &["commit", "-am", "big"])?;
        let r = tree.next_file(tree.review()?)?;
        assert!(r.pages.as_ref().unwrap().incomplete);
        let done = tree.next_file(r)?;
        assert!(!done.all_visible());
        assert!(tree.finish(&p, &done, false).is_err());
        assert_ne!(head(&source)?, head(&tree.path)?);
        run(&tree.path, &["commit", "--allow-empty", "-m", "later"])?;
        assert!(tree.next_file(done).is_err());
        Ok(())
    }

    #[test]
    fn reviewed_tip_only_and_guarded_removal() -> Result<()> {
        let (_d, p, s) = fixture()?;
        fs::write(s.join("file"), "private")?;
        let t = Tree::create(&p, &s, "fix #34")?;
        assert!(t.branch.starts_with("initd/demo-project-fix-34-"));
        let (folder, branch) = preview_destination(&s, "fix #34");
        assert_eq!(s.with_file_name(folder.replace('…', &t.id[..12])), t.path);
        assert_eq!(branch.replace('…', &t.id[..12]), t.branch);
        assert_eq!(list(&p)?[0].path, t.path);
        assert_eq!(fs::read(t.path.join("file"))?, b"base\n");
        fs::write(t.path.join("file"), "update\n")?;
        run(&t.path, &["commit", "-am", "update"])?;
        let r = t.review()?;
        assert!(r.forward && r.summary.contains("+update"));
        let error = t.finish(&p, &r, false).unwrap_err().to_string();
        assert!(error.starts_with("Save or move pending files before"));
        assert_eq!(fs::read(s.join("file"))?, b"private");
        fs::write(s.join("file"), "base\n")?;
        assert!(t.finish(&p, &r, true).is_err());
        run(&t.path, &["commit", "--allow-empty", "-m", "late"])?;
        assert!(t.finish(&p, &r, false).is_err());
        t.finish(&p, &t.review()?, false)?;
        assert_eq!(head(&s)?, head(&t.path)?);
        let r = t.review()?;
        for file in ["cache", "untracked", "file"] {
            fs::write(t.path.join(file), "keep")?;
            let pending = t.review()?;
            assert!(pending.blocked.is_some());
            assert!(pending.summary.contains(file));
            assert!(t.finish(&p, &r, true).is_err());
            assert_eq!(fs::read(t.path.join(file))?, b"keep");
            fs::remove_file(t.path.join(file))?;
        }
        run(&t.path, &["restore", "file"])?;
        // Git refuses to remove a locked worktree. Keep managing it.
        run(&s, &["worktree", "lock", path_str(&t.path)?])?;
        assert!(t.finish(&p, &r, true).is_err());
        assert_eq!(list(&p)?.len(), 1);
        run(&s, &["worktree", "unlock", path_str(&t.path)?])?;
        t.finish(&p, &r, true)?;
        assert!(!t.path.exists() && list(&p)?.is_empty());
        assert_eq!(git(&s, &["rev-parse", &t.branch])?, head(&s)?);
        Ok(())
    }
    #[test]
    fn clean_checkout_is_not_blocked_by_status_display_settings() -> Result<()> {
        let (_d, p, s) = fixture()?;
        run(&s, &["config", "status.branch", "true"])?;
        let t = Tree::create(&p, &s, "task")?;
        run(&t.path, &["commit", "--allow-empty", "-m", "update"])?;
        let r = t.review()?;
        assert!(r.forward);
        assert_eq!(r.blocked, None, "{}", r.summary);
        assert!(r.summary.ends_with("Clean"));
        Ok(())
    }
    #[test]
    fn legacy_text_encodings_can_be_reviewed_and_integrated() -> Result<()> {
        let (_d, p, s) = fixture()?;
        let t = Tree::create(&p, &s, "task")?;
        fs::write(t.path.join("file"), b"caf\xe9\n")?;
        run(&t.path, &["commit", "-am", "Latin-1"])?;
        let r = t.review()?;
        assert!(r.summary.contains("\n+caf\u{fffd}\n"));
        t.finish(&p, &r, false)?;
        assert_eq!(fs::read(s.join("file"))?, b"caf\xe9\n");
        Ok(())
    }
    // Git 2.48 and later can link worktrees by relative paths.
    #[test]
    fn relative_worktree_links_setting_does_not_break_new_checkouts() -> Result<()> {
        let (_d, p, s) = fixture()?;
        run(&s, &["config", "worktree.useRelativePaths", "true"])?;
        let t = Tree::create(&p, &s, "task")?;
        t.automation_ready()?;
        assert!(t.review()?.merged);
        Ok(())
    }
    #[cfg(unix)]
    #[test]
    fn repositories_with_many_files_can_be_integrated() -> Result<()> {
        let (_d, p, s) = fixture()?;
        // Long names stand in for the tens of thousands of files in a monorepo.
        let dir = (0..4).fold(s.clone(), |dir, _| dir.join("d".repeat(200)));
        fs::create_dir_all(&dir)?;
        for i in 0..2700 {
            fs::write(dir.join(i.to_string()), "")?;
        }
        run(&s, &["add", "."])?;
        run(&s, &["commit", "-qm", "many"])?;
        let t = Tree::create(&p, &s, "task")?;
        run(&t.path, &["commit", "--allow-empty", "-m", "update"])?;
        t.finish(&p, &t.review()?, false)?;
        assert_eq!(head(&s)?, head(&t.path)?);
        Ok(())
    }
    #[test]
    fn tagging_a_release_branch_with_its_own_name_keeps_the_worktree() -> Result<()> {
        let (_d, p, s) = fixture()?;
        let t = Tree::create(&p, &s, "task")?;
        run(&s, &["tag", "trunk"])?;
        assert!(t.review()?.merged);
        assert_eq!(Tree::create(&p, &s, "next")?.target, "trunk");
        Ok(())
    }
    #[test]
    fn crash_after_git_add_before_session_save_recovers_checkout() -> Result<()> {
        const CHILD: &str = "INITD_TEST_WORKTREE_CRASH_CHILD";
        if let Some(dir) = std::env::var_os(CHILD) {
            let root = PathBuf::from(dir);
            let tree = Tree::create(
                &root.join("profile"),
                &root.join("demo project"),
                "recovery",
            )?;
            fs::write(tree.path.join("pending"), "keep me")?;
            std::process::exit(73);
        }
        let (temp, profile, source) = fixture()?;
        let status = crate::test_support::this_test()?
            .env(CHILD, normalise(temp.path())?)
            .status()?;
        assert_eq!(status.code(), Some(73));
        let tree = list(&profile)?.pop().context("missing journal")?;
        tree.verify()?;
        assert_eq!(tree.path.parent(), source.parent());
        assert_eq!(fs::read(tree.path.join("pending"))?, b"keep me");
        assert!(!source.join("pending").exists());
        Ok(())
    }

    #[test]
    fn divergent_trees_and_lost_ownership_are_preserved() -> Result<()> {
        let (_d, p, s) = fixture()?;
        let a = Tree::create(&p, &s, "task")?;
        let b = Tree::create(&p, &s, "task")?;
        assert_ne!(a.branch, b.branch);
        for path in [&s, &a.path] {
            fs::write(path.join("file"), path.to_string_lossy().as_bytes())?;
            run(path, &["commit", "-am", "change"])?;
        }
        let r = a.review()?;
        assert!(!r.forward && !r.merged);
        assert!(a.finish(&p, &r, false).is_err());
        assert!(run(&a.path, &["merge", "trunk"]).is_err());
        assert!(
            a.review()?
                .blocked
                .is_some_and(|s| s.contains("merge --abort"))
        );
        assert!(a.finish(&p, &r, true).is_err());
        run(&a.path, &["merge", "--abort"])?;
        assert!(run(&a.path, &["merge", "trunk"]).is_err());
        fs::write(a.path.join("file"), "resolved")?;
        run(&a.path, &["add", "file"])?;
        run(&a.path, &["commit", "-m", "resolve"])?;
        a.finish(&p, &a.review()?, false)?;
        assert_eq!(fs::read(s.join("file"))?, b"resolved");
        let done = b.review()?;
        fs::remove_file(admin(&b.path)?.join("initd-owner"))?;
        assert!(b.finish(&p, &done, true).is_err());
        assert!(b.path.exists());
        Ok(())
    }
}
