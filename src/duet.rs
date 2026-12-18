//! A Duet uses independent files, never worktrees, shared Git metadata or hardlinks.
//! Store a third, immutable baseline for review. A failed side cannot be selected.
use crate::model::{BOTH, Provider, normalise};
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
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stamp {
    digest: [u8; 32],
    bytes: u64,
    mode: u32,
}

#[derive(Debug)]
pub struct Copies {
    _temp: TempDir,
    originals: Vec<PathBuf>,
    base: Vec<PathBuf>,
    pub sides: [Vec<PathBuf>; 2],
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
    pub copies: Copies,
    pub changes: [Vec<Change>; 2],
    pub errors: [Option<String>; 2],
    pub files: Vec<Compared>,
}
/// Match by project index and relative path. The row positions alone are
/// unrelated when one side adds or deletes an extra file.
pub struct Compared {
    pub name: String,
    pub sides: [Option<usize>; 2],
    pub same: bool,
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

impl Copies {
    pub fn create(originals: &[PathBuf], cancelled: impl Fn() -> bool) -> Result<Self> {
        Self::scoped(originals, None, cancelled)
    }

    pub(crate) fn scoped(
        originals: &[PathBuf],
        paths: Option<&[PathBuf]>,
        cancelled: impl Fn() -> bool,
    ) -> Result<Self> {
        let originals = crate::model::folders(originals)?;
        let temp = tempfile::Builder::new().prefix("initd-duet-").tempdir()?;
        let root = normalise(temp.path())?;
        ensure!(
            !originals.iter().any(|d| root.starts_with(d)),
            "Choose a project folder outside the Duet scratch directory"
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
        let sides = BOTH.map(|p| trees(p.cli()));
        let mut manifest = Index::new();
        let mut total = 0;
        for (i, src) in originals.iter().enumerate() {
            let dirs = [&base[i], &sides[0][i], &sides[1][i]];
            for d in dirs {
                fs::create_dir_all(d)?;
            }
            let include = paths.map(<[PathBuf]>::to_vec);
            let scan = ignore::WalkBuilder::new(src)
                .hidden(false)
                .parents(false)
                .git_global(false)
                .git_exclude(true)
                .require_git(false)
                .filter_entry(move |e| {
                    e.depth() == 0
                        || (!excluded(&e.file_name().to_string_lossy())
                            && include.as_ref().is_none_or(|paths| {
                                paths.iter().any(|path| path.starts_with(e.path()))
                            }))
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
                ensure!(!link(&md), "Duet cannot safely copy link {}", rel.display());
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
                    "Duet limit is 1 GiB or 60,000 files. Choose smaller folders or exclude generated files."
                );
                let copy = base[i].join(rel);
                fs::copy(entry.path(), &copy)
                    .with_context(|| format!("Copying {}", rel.display()))?;
                for side in &sides {
                    fs::copy(&copy, side[i].join(rel))?;
                }
                manifest.insert((i, rel.into()), stamp(&copy)?);
            }
        }
        Ok(Self {
            _temp: temp,
            originals,
            base,
            sides,
            manifest,
        })
    }

    fn changes(&self, p: Provider) -> Result<Vec<Change>> {
        let dirs = &self.sides[p as usize];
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

    pub fn review(self, mut errors: [Option<String>; 2]) -> Review {
        let changes = BOTH.map(|p| {
            let i = p as usize;
            if errors[i].is_some() {
                return vec![];
            }
            self.changes(p).unwrap_or_else(|e| {
                errors[i] = Some(e.to_string());
                vec![]
            })
        });
        let mut paths = BTreeMap::<&Key, [Option<usize>; 2]>::new();
        for (i, side) in changes.iter().enumerate() {
            for (j, change) in side.iter().enumerate() {
                paths.entry(&change.key).or_default()[i] = Some(j);
            }
        }
        let files = paths
            .into_iter()
            .map(|((i, path), sides)| {
                let same = match sides {
                    [Some(l), Some(r)] => changes[0][l].after == changes[1][r].after,
                    _ => false,
                };
                let dir = self.sides[0][*i].file_name().unwrap().to_string_lossy();
                Compared {
                    name: format!("{dir}/{}", path.display()),
                    sides,
                    same,
                }
            })
            .collect();
        Review {
            copies: self,
            changes,
            errors,
            files,
        }
    }
}

// Check every ancestor, including absent files. A symlink added after comparison
// must never redirect an accepted change outside a selected folder.
fn verify(root: &Path, rel: &Path, want: Option<&Stamp>) -> Result<()> {
    ensure!(
        allowed(rel) && normalise(root)? == root && !link(&root.symlink_metadata()?),
        "Folder changed since Duet began"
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
        "File changed since Duet began"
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
            file.persist(dst)?;
        }
    } else {
        fs::remove_file(dst)?;
    }
    Ok(())
}

impl Review {
    /// Also includes deletions, which don't appear in the output file list.
    pub fn affects(&self, p: Provider, path: &Path) -> bool {
        self.copies.originals.iter().enumerate().any(|(i, root)| {
            let Ok(relative) = path.strip_prefix(root) else {
                return false;
            };
            // Changes are produced in (folder index, relative path) order.
            self.changes[p as usize]
                .binary_search_by(|change| {
                    (change.key.0, change.key.1.as_path()).cmp(&(i, relative))
                })
                .is_ok()
        })
    }

    pub(crate) fn within(&self, p: Provider, paths: &[PathBuf]) -> bool {
        self.changes[p as usize]
            .iter()
            .all(|c| paths.contains(&self.copies.originals[c.key.0].join(&c.key.1)))
    }

    pub fn output_paths(&self, p: Provider) -> Vec<PathBuf> {
        self.changes[p as usize]
            .iter()
            .filter(|c| c.after.is_some())
            .map(|change| self.copies.originals[change.key.0].join(&change.key.1))
            .collect()
    }

    pub fn accept(&self, p: Provider) -> Result<()> {
        let side = p as usize;
        ensure!(self.errors[side].is_none(), "Cannot accept a failed result");
        let c = &self.copies;
        let items = &self.changes[side];
        let check = |item: &Change| -> Result<()> {
            let (i, r) = &item.key;
            let before = c.manifest.get(&item.key);
            verify(&c.originals[*i], r, before)?;
            verify(&c.base[*i], r, before)?;
            verify(&c.sides[side][*i], r, item.after.as_ref())?;
            Ok(())
        };
        for item in items {
            check(item).with_context(|| format!("Conflict · {}", item.label))?;
        }
        for (n, item) in items.iter().enumerate() {
            let (i, r) = &item.key;
            let src = c.sides[side][*i].join(r);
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
                        c._temp.path().display()
                    )
                }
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
    #[test]
    fn independent_inputs_accept_one_with_dirty_files_and_multiple_roots() -> Result<()> {
        let a = project();
        let b = project();
        let c = Copies::create(&[a.path().into(), b.path().into()], || false)?;
        for (i, side) in c.sides.iter().enumerate() {
            assert!(!side[0].join("ignored").exists() && !side[0].join(".git").exists());
            assert_eq!(
                fs::read_to_string(side[0].join("app"))?,
                "unsaved on branch"
            );
            fs::write(side[0].join("app"), i.to_string())?;
            fs::write(side[1].join("new"), [0, 255, i as u8])?;
            fs::remove_file(side[1].join("app"))?;
        }
        let review = c.review([None, None]);
        assert_eq!(review.changes[0].len(), 3);
        let b_root = normalise(b.path())?;
        assert!(review.affects(Provider::Claude, &b_root.join("app")));
        assert!(!review.affects(Provider::Claude, &b_root.join(".gitignore")));
        assert_eq!(
            fs::read_to_string(a.path().join("app"))?,
            "unsaved on branch"
        );
        assert!(!b.path().join("new").exists());
        review.accept(Provider::Codex)?;
        assert_eq!(fs::read_to_string(a.path().join("app"))?, "1");
        assert!(!b.path().join("app").exists());
        assert_eq!(fs::read(b.path().join("new"))?, [0, 255, 1]);
        Ok(())
    }
    #[test]
    fn compare_by_project_and_path_including_identical_deletions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let roots = ["alpha/src", "bravo/src", "charlie/0-src"].map(|p| dir.path().join(p));
        for root in &roots {
            fs::create_dir_all(root)?;
            fs::write(root.join("app"), "original")?;
        }
        let c = Copies::create(&roots, || false)?;
        for (n, dirs) in c.sides.iter().enumerate() {
            assert_ne!(dirs[0], dirs[2]);
            fs::write(dirs[0].join("app"), n.to_string())?;
            assert_eq!(fs::read_to_string(dirs[2].join("app"))?, "original");
            fs::remove_file(dirs[1].join("app"))?;
        }
        fs::write(c.sides[0][0].join("aaa"), "unique")?;
        fs::write(c.sides[1][0].join("bbb"), "other")?;
        let r = c.review([None, None]);
        assert_eq!(r.files.len(), 4);
        assert_eq!(r.files[0].sides, [Some(0), None]);
        assert_eq!(r.files[1].sides, [Some(1), Some(0)]);
        assert!(!r.files[1].same);
        assert_eq!(r.files[2].sides, [None, Some(1)]);
        assert!(r.files[3].same);
        assert_ne!(r.files[1].name, r.files[3].name);
        drop(r);
        for root in &roots {
            assert_eq!(fs::read_to_string(root.join("app"))?, "original");
        }
        Ok(())
    }
    #[test]
    fn conflict_blocks_whole_set_and_discard_is_inert() -> Result<()> {
        let d = project();
        let c = Copies::create(&[d.path().into()], || false)?;
        fs::write(c.sides[0][0].join("a"), "new")?;
        fs::write(c.sides[0][0].join("app"), "edit")?;
        let review = c.review([None, Some("failed".into())]);
        fs::write(d.path().join("app"), "mine")?;
        for p in BOTH {
            assert!(review.accept(p).is_err());
        }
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
        let c = Copies::create(&[d.path().into()], || false)?;
        fs::create_dir(c.sides[0][0].join("nested"))?;
        fs::write(c.sides[0][0].join("nested/new"), "edit")?;
        let review = c.review([None, None]);
        std::os::unix::fs::symlink(other.path(), d.path().join("nested"))?;
        assert!(review.accept(Provider::Claude).is_err());
        assert!(!other.path().join("new").exists());
        Ok(())
    }
}
