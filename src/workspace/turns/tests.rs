//! Undoing in real repositories in which something is unusual, or happens at a bad moment.
use super::*;
use crate::{model::normalise, workspace::fixture_git};

struct Project {
    _dir: tempfile::TempDir,
    root: PathBuf,
    store: PathBuf,
}
impl Project {
    /// A repository with a commit of what this makes.
    fn new(script: &str) -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let top = normalise(dir.path())?;
        let new = Self {
            root: top.join("shop"),
            store: top.join("changes"),
            _dir: dir,
        };
        fs::create_dir(&new.root)?;
        fixture_git(&new.root, &["init", "-q", "-b", "main"])?;
        new.sh(script)?;
        fixture_git(&new.root, &["add", "."])?;
        fixture_git(&new.root, &["commit", "-qm", "Base", "--allow-empty"])?;
        Ok(new)
    }
    fn sh(&self, script: &str) -> Result<()> {
        let mut sh = Command::new("/bin/sh");
        let done = sh.current_dir(&self.root).args(["-ec", script]).output()?;
        ensure!(done.status.success(), "{script}: {done:?}");
        Ok(())
    }
    /// Returns the ID of the changes that a turn with this script made.
    fn reply(&self, script: &str) -> Result<String> {
        let before = begin(std::slice::from_ref(&self.root), &self.store).context("No reading")?;
        self.sh(script)?;
        let (changes, _) = finish(before, &self.store).context("No changes")?;
        Ok(changes.id)
    }
    fn listed(&self, id: &str) -> Result<Vec<String>> {
        let rows = rows(&open(&self.store, id)?);
        Ok(rows.iter().map(|(s, name)| format!("{s} {name}")).collect())
    }
    /// Does what the list offers. Returns what was left alone.
    fn undo(&self, id: &str, redo: bool) -> Result<Vec<String>> {
        let plan = restore(&self.store, id, redo, &[], None)?;
        let chosen = plan.done.into_iter().collect();
        let outcome = restore(&self.store, id, redo, &[], Some(&chosen))?;
        let rows = rows(&open(&self.store, id)?);
        let left = plan.left.iter().chain(&outcome.left);
        Ok(left
            .map(|(n, why)| format!("{} {why}", rows[*n].1))
            .collect())
    }
    /// What the person has: every name as it is on disk, with the content.
    fn files(&self) -> BTreeMap<String, String> {
        let entries = walkdir::WalkDir::new(&self.root).into_iter();
        let entries = entries.filter_entry(|e| e.file_name() != ".git").flatten();
        let files = entries.filter(|e| e.file_type().is_file());
        let row = |e: walkdir::DirEntry| {
            let name = e.path().strip_prefix(&self.root).unwrap();
            let text = fs::read_to_string(e.path()).unwrap();
            (name.to_string_lossy().into(), text)
        };
        files.map(row).collect()
    }
}

/// Git can be set to tell names apart that the disk does not.
#[test]
fn a_file_with_two_spellings_is_one_file() -> Result<()> {
    for (key, old, new) in [
        ("core.ignorecase", "Notes.md", "notes.md"),
        ("core.precomposeunicode", "\u{e4}.md", "a\u{308}.md"),
    ] {
        let p = Project::new(&format!("echo Base > {old}"))?;
        fixture_git(&p.root, &["config", key, "false"])?;
        p.sh(&format!("echo Mine > {old}"))?;
        let before = p.files();
        let id = p.reply(&format!("mv {old} x; mv x {new}"))?;
        assert_eq!(p.listed(&id)?.len(), 2);
        assert!(p.undo(&id, false)?.is_empty());
        assert_eq!(p.files(), before);
    }
    Ok(())
}
