//! One delegated writer gets a private copy of its approved files. A separate
//! immutable baseline protects concurrent edits when applying the reviewed result.
pub(crate) mod checkpoint;
use crate::model::normalise;
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
    time::Duration,
};
use tempfile::{NamedTempFile, TempDir};

const MAX_FILES: usize = 60_000;
const MAX_BYTES: u64 = 1024 * 1024 * 1024;
type Key = (usize, PathBuf);
type Index = BTreeMap<Key, Stamp>;
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Stamp {
    digest: [u8; 32],
    bytes: u64,
    mode: u32,
}

#[derive(Debug)]
pub struct WorkspaceCopy {
    _temp: TempDir,
    originals: Vec<PathBuf>,
    base: Vec<PathBuf>,
    pub folders: Vec<PathBuf>,
    manifest: Index,
}
#[derive(Debug)]
pub struct Change {
    key: Key,
    after: Option<Stamp>,
    pub label: String,
    pub diff: String,
}
pub struct Review {
    pub copies: WorkspaceCopy,
    pub changes: Vec<Change>,
}

pub(crate) fn link(md: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if md.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    md.is_symlink()
}
fn mode(md: &fs::Metadata) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        md.permissions().mode() & 0o777
    }
    #[cfg(not(unix))]
    {
        u32::from(md.permissions().readonly())
    }
}
fn stamp(path: &Path) -> Result<Stamp> {
    let md = path.symlink_metadata()?;
    ensure!(
        !link(&md) && md.is_file(),
        "Expected a regular file at {}",
        path.display()
    );
    let mut hash = Sha256::new();
    let bytes = io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(Stamp {
        digest: hash.finalize().into(),
        bytes,
        mode: mode(&md),
    })
}
pub(crate) fn allowed(path: &Path) -> bool {
    path.components().all(|c| {
        let Component::Normal(n) = c else {
            return false;
        };
        let name = n.to_string_lossy().to_ascii_lowercase();
        !name.contains(':')
            && !matches!(
                name.trim_end_matches(['.', ' ']),
                ".git" | ".codex" | ".claude" | ".hg" | ".svn" | ".env" | ".ssh"
            )
    })
}
fn generated(name: &str) -> bool {
    matches!(
        name,
        "target" | "node_modules" | ".venv" | ".cache" | "DerivedData" | ".DS_Store"
    )
}
pub(crate) fn excluded(name: &str) -> bool {
    generated(name) || name.to_ascii_lowercase().starts_with(".env.") || !allowed(Path::new(name))
}

impl WorkspaceCopy {
    pub(crate) fn scoped(
        originals: &[PathBuf],
        paths: &[PathBuf],
        cancelled: impl Fn() -> bool,
    ) -> Result<Self> {
        let originals = crate::model::folders(originals)?;
        let temp = tempfile::Builder::new().prefix("initd-worker-").tempdir()?;
        let root = normalise(temp.path())?;
        ensure!(
            !originals.iter().any(|d| root.starts_with(d)),
            "Choose a project folder outside the workflow scratch directory"
        );
        // Prefix all names if any clash. Prefixing just the duplicates can
        // alias a real third project, for instance src, src and 0-src.
        let mut names = BTreeSet::new();
        let number = originals
            .iter()
            .any(|p| !names.insert(p.file_name().unwrap().to_string_lossy().to_lowercase()));
        let trees = |part: &str| {
            originals
                .iter()
                .enumerate()
                .map(|(i, d)| {
                    let name = d.file_name().unwrap();
                    if number {
                        root.join(part)
                            .join(format!("{i}-{}", name.to_string_lossy()))
                    } else {
                        root.join(part).join(name)
                    }
                })
                .collect::<Vec<_>>()
        };
        let base = trees("base");
        let folders = trees("worker");
        let mut manifest = Index::new();
        let mut total = 0;
        for (i, src) in originals.iter().enumerate() {
            let dirs = [&base[i], &folders[i]];
            for d in dirs {
                fs::create_dir_all(d)?;
            }
            let include = paths.to_vec();
            let scan = ignore::WalkBuilder::new(src)
                .hidden(false)
                .parents(false)
                .git_global(false)
                .git_exclude(true)
                .require_git(false)
                .filter_entry(move |e| {
                    e.depth() == 0
                        || (!excluded(&e.file_name().to_string_lossy())
                            && include.iter().any(|path| path.starts_with(e.path())))
                })
                .build();
            for entry in scan {
                ensure!(!cancelled(), "Stopped");
                let entry = entry?;
                let rel = entry.path().strip_prefix(src)?;
                if rel.as_os_str().is_empty() {
                    continue;
                }
                let md = entry.path().symlink_metadata()?;
                ensure!(!link(&md), "Cannot copy link {}", rel.display());
                if md.is_dir() {
                    for d in dirs {
                        fs::create_dir_all(d.join(rel))?;
                    }
                    continue;
                }
                ensure!(
                    md.is_file() && allowed(rel),
                    "Unsupported file {}",
                    rel.display()
                );
                total += md.len();
                ensure!(
                    total <= MAX_BYTES && manifest.len() < MAX_FILES,
                    "Workflow copy limit is 1 GiB or 60,000 files. Choose smaller folders or exclude generated files."
                );
                let copy = base[i].join(rel);
                fs::copy(entry.path(), &copy)
                    .with_context(|| format!("Copying {}", rel.display()))?;
                fs::copy(&copy, folders[i].join(rel))?;
                manifest.insert((i, rel.into()), stamp(&copy)?);
            }
        }
        Ok(Self {
            _temp: temp,
            originals,
            base,
            folders,
            manifest,
        })
    }

    fn changes(&self) -> Result<Vec<Change>> {
        let dirs = &self.folders;
        let mut now = Index::new();
        let mut total = 0;
        for (i, d) in dirs.iter().enumerate() {
            for e in walkdir::WalkDir::new(d)
                .follow_root_links(false)
                .into_iter()
                .filter_entry(|e| e.depth() == 0 || !generated(&e.file_name().to_string_lossy()))
            {
                let e = e?;
                let md = e.path().symlink_metadata()?;
                let rel = e.path().strip_prefix(d)?;
                ensure!(
                    !link(&md)
                        && allowed(rel)
                        && !rel
                            .components()
                            .any(|c| excluded(&c.as_os_str().to_string_lossy())),
                    "Unsupported link or protected path {}",
                    rel.display()
                );
                if md.is_dir() {
                    continue;
                }
                total += md.len();
                ensure!(
                    total <= MAX_BYTES && now.len() < MAX_FILES,
                    "Result too large to review"
                );
                now.insert((i, rel.into()), stamp(e.path())?);
            }
        }
        let keys: BTreeSet<_> = self.manifest.keys().chain(now.keys()).collect();
        let mut result = vec![];
        let mut budget: usize = 4 * 1024 * 1024;
        for k in keys {
            let from = self.manifest.get(k);
            let to = now.get(k);
            if from == to {
                continue;
            }
            let (idx, rel) = k;
            let name = dirs[*idx].file_name().unwrap().to_string_lossy();
            let kind = if from.is_none() {
                "Add"
            } else if to.is_none() {
                "Delete"
            } else {
                "Edit"
            };
            let label = format!("{kind}  {name}/{}", rel.display());
            let mut diff = String::new();
            if let (Some(a), Some(b)) = (from, to)
                && a.mode != b.mode
            {
                diff.push_str(&format!("Mode {:o} → {:o}\n", a.mode, b.mode));
            }
            let a = from.map_or(0, |s| s.bytes);
            let b = to.map_or(0, |s| s.bytes);
            let text = |dir: &Path, exists: bool| {
                if exists {
                    fs::read_to_string(dir.join(rel))
                        .ok()
                        .filter(|s| !s.contains('\0'))
                } else {
                    Some(String::new())
                }
            };
            if a + b < 256 * 1024
                && budget > 0
                && let (Some(old), Some(new)) = (
                    text(&self.base[*idx], from.is_some()),
                    text(&dirs[*idx], to.is_some()),
                )
            {
                let patch = similar::TextDiff::configure()
                    .timeout(Duration::from_millis(100))
                    .diff_lines(&old, &new)
                    .unified_diff()
                    .context_radius(3)
                    .to_string();
                budget = budget.saturating_sub(patch.len());
                diff.push_str(&patch);
            } else {
                diff.push_str(&format!("Binary or large file · {a} → {b} bytes"))
            }
            result.push(Change {
                key: k.clone(),
                after: to.cloned(),
                label,
                diff,
            });
        }
        Ok(result)
    }

    pub fn review(self) -> Result<Review> {
        Ok(Review {
            changes: self.changes()?,
            copies: self,
        })
    }
}

// Check every ancestor, including absent files. A symlink added after comparison
// must never redirect an accepted change outside a selected folder.
fn verify(root: &Path, rel: &Path, want: Option<&Stamp>) -> Result<()> {
    ensure!(
        allowed(rel) && normalise(root)? == root && !link(&root.symlink_metadata()?),
        "Folder changed since the workflow copy was made"
    );
    let mut path = root.to_path_buf();
    for component in rel.components() {
        path.push(component);
        match path.symlink_metadata() {
            Ok(md) => ensure!(!link(&md), "Link at {}", path.display()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                ensure!(want.is_none(), "File disappeared");
                return Ok(());
            }
            Err(e) => return Err(e.into()),
        }
    }
    ensure!(
        Some(&stamp(&path)?) == want,
        "File changed since the workflow copy was made"
    );
    Ok(())
}

fn install(src: Option<&Path>, dst: &Path, want: Option<&Stamp>, new: bool) -> Result<()> {
    if let Some(src) = src {
        let parent = dst.parent().unwrap();
        fs::create_dir_all(parent)?;
        let mut file = NamedTempFile::new_in(parent)?;
        io::copy(&mut fs::File::open(src)?, file.as_file_mut())?;
        file.flush()?;
        file.as_file()
            .set_permissions(src.metadata()?.permissions())?;
        ensure!(Some(&stamp(file.path())?) == want, "Reviewed file changed");
        if new {
            file.persist_noclobber(dst)?;
        } else {
            crate::workspace::replace::existing(file, dst)?;
        }
    } else {
        fs::remove_file(dst)?;
    }
    Ok(())
}

impl Review {
    pub(crate) fn within(&self, paths: &[PathBuf]) -> bool {
        self.changes
            .iter()
            .all(|c| paths.contains(&self.copies.originals[c.key.0].join(&c.key.1)))
    }

    #[cfg(test)]
    pub fn accept(&self) -> Result<()> {
        let tmp = tempfile::tempdir()?;
        self.apply(&tmp.path().join("pending"))
    }

    pub(super) fn apply(&self, pending: &Path) -> Result<()> {
        let c = &self.copies;
        let items = &self.changes;
        let check = |item: &Change| -> Result<()> {
            let (i, r) = &item.key;
            let before = c.manifest.get(&item.key);
            verify(&c.originals[*i], r, before)?;
            verify(&c.base[*i], r, before)?;
            verify(&c.folders[*i], r, item.after.as_ref())?;
            Ok(())
        };
        for item in items {
            check(item).with_context(|| format!("Conflict · {}", item.label))?;
        }
        checkpoint::prepare(self, pending)?;
        for (n, item) in items.iter().enumerate() {
            let (i, r) = &item.key;
            let src = c.folders[*i].join(r);
            let dst = c.originals[*i].join(r);
            if let Err(e) = check(item).and_then(|_| {
                install(
                    item.after.as_ref().map(|_| src.as_path()),
                    &dst,
                    item.after.as_ref(),
                    !c.manifest.contains_key(&item.key),
                )
            }) {
                let mut failed = vec![];
                for prior in items[..n].iter().rev() {
                    let (i, r) = &prior.key;
                    let before = c.manifest.get(&prior.key);
                    let base = c.base[*i].join(r);
                    let dst = c.originals[*i].join(r);
                    if verify(&c.originals[*i], r, prior.after.as_ref())
                        .and_then(|_| {
                            install(
                                before.map(|_| base.as_path()),
                                &dst,
                                before,
                                prior.after.is_none(),
                            )
                        })
                        .is_err()
                    {
                        failed.push(dst);
                    }
                }
                if !failed.is_empty() {
                    bail!(
                        "Could not restore {failed:?}. Baselines are in {}",
                        pending.display()
                    )
                }
                fs::remove_dir_all(pending)?;
                bail!(
                    "Could not apply {} · {e}. Rolled back earlier files.",
                    item.label
                )
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn project() -> TempDir {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("app"), "unsaved on branch").unwrap();
        fs::write(d.path().join(".gitignore"), "ignored\n").unwrap();
        fs::write(d.path().join("ignored"), "secret").unwrap();
        fs::create_dir(d.path().join(".git")).unwrap();
        d
    }
    fn worker(roots: &[PathBuf]) -> Result<WorkspaceCopy> {
        let paths = roots
            .iter()
            .map(|root| Ok(normalise(root)?.join("app")))
            .collect::<Result<Vec<_>>>()?;
        WorkspaceCopy::scoped(roots, &paths, || false)
    }

    #[test]
    fn inspect_add_edit_and_delete_with_multiple_roots() -> Result<()> {
        let a = project();
        let b = project();
        let c = worker(&[a.path().into(), b.path().into()])?;
        assert!(!c.folders[0].join("ignored").exists() && !c.folders[0].join(".git").exists());
        assert_eq!(
            fs::read_to_string(c.folders[0].join("app"))?,
            "unsaved on branch"
        );
        fs::write(c.folders[0].join("app"), "edited")?;
        fs::write(c.folders[1].join("new"), [0, 255, 1])?;
        fs::remove_file(c.folders[1].join("app"))?;
        let review = c.review()?;
        assert_eq!(review.changes.len(), 3);
        assert_eq!(
            fs::read_to_string(a.path().join("app"))?,
            "unsaved on branch"
        );
        assert!(!b.path().join("new").exists());
        let mut allowed = vec![
            normalise(a.path())?.join("app"),
            normalise(b.path())?.join("app"),
        ];
        assert!(!review.within(&allowed));
        allowed.push(normalise(b.path())?.join("new"));
        assert!(review.within(&allowed));
        review.accept()?;
        assert_eq!(fs::read_to_string(a.path().join("app"))?, "edited");
        assert!(!b.path().join("app").exists());
        assert_eq!(fs::read(b.path().join("new"))?, [0, 255, 1]);
        Ok(())
    }
    #[test]
    fn repeated_root_names_are_disambiguated() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let roots = ["alpha/src", "bravo/src", "charlie/0-src"].map(|p| dir.path().join(p));
        for root in &roots {
            fs::create_dir_all(root)?;
            fs::write(root.join("app"), "original")?;
        }
        let c = worker(&roots)?;
        fs::write(c.folders[0].join("app"), "changed")?;
        assert_eq!(fs::read_to_string(c.folders[2].join("app"))?, "original");
        fs::remove_file(c.folders[1].join("app"))?;
        let r = c.review()?;
        assert_eq!(r.changes.len(), 2);
        drop(r);
        for root in &roots {
            assert_eq!(fs::read_to_string(root.join("app"))?, "original");
        }
        Ok(())
    }
    #[test]
    fn conflict_blocks_whole_set_and_discard_is_inert() -> Result<()> {
        let d = project();
        let c = worker(&[d.path().into()])?;
        fs::write(c.folders[0].join("a"), "new")?;
        fs::write(c.folders[0].join("app"), "edit")?;
        let review = c.review()?;
        fs::write(d.path().join("app"), "mine")?;
        assert!(review.accept().is_err());
        drop(review);
        assert!(!d.path().join("a").exists());
        assert_eq!(fs::read_to_string(d.path().join("app"))?, "mine");
        Ok(())
    }
    #[cfg(unix)]
    #[test]
    fn changed_parents_cannot_escape() -> Result<()> {
        let d = project();
        let other = project();
        let c = worker(&[d.path().into()])?;
        fs::create_dir(c.folders[0].join("nested"))?;
        fs::write(c.folders[0].join("nested/new"), "edit")?;
        let review = c.review()?;
        std::os::unix::fs::symlink(other.path(), d.path().join("nested"))?;
        assert!(review.accept().is_err());
        assert!(!other.path().join("new").exists());
        Ok(())
    }
}
