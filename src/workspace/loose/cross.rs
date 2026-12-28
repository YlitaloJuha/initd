//! A move between volumes. Only unpublished copies are disposable. Once a
//! name is visible, the user or another program can start editing it.
use super::{names, normalise, refused, rename_new};
use crate::workspace::replace;
use anyhow::{Context, Result, ensure};
use std::{
    ffi::{OsStr, OsString},
    fs::{self, File, Metadata},
    io::{self, Read},
    path::{Path, PathBuf},
};

struct Entry {
    relative: PathBuf,
    source: Metadata,
    copy: Metadata,
}

/// One top-level name and everything below it, children before parents.
struct Tree {
    name: OsString,
    entries: Vec<Entry>,
}

pub(super) fn across(from: &Path, to: &Path, files: &[OsString]) -> Result<()> {
    let (from, to) = (normalise(from)?, normalise(to)?);
    let (from, to) = (from.as_path(), to.as_path());
    let staging = tempfile::tempdir_in(to)?;
    let copies = files
        .iter()
        .map(|name| Tree::stage(from, staging.path(), name))
        .collect::<Result<Vec<_>>>()?;
    let mut placed = Vec::new();
    for tree in copies {
        if let Err(error) = tree.publish(staging.path(), to) {
            // A rollback must not take a late edit or addition back into
            // staging where TempDir would delete it unconditionally.
            clean(&placed, from, to, Side::Copies)?;
            return Err(error);
        }
        placed.push(tree);
    }
    clean(&placed, from, to, Side::Originals)
}

impl Tree {
    fn stage(from: &Path, staging: &Path, name: &OsStr) -> Result<Self> {
        let mut tree = Self {
            name: name.into(),
            entries: Vec::new(),
        };
        tree.copy(from, staging, Path::new(name)).with_context(|| {
            format!(
                "{} could not be copied. Nothing was moved",
                name.to_string_lossy()
            )
        })?;
        Ok(tree)
    }

    fn copy(&mut self, from: &Path, staging: &Path, relative: &Path) -> Result<()> {
        let path = from.join(relative);
        let target = staging.join(relative);
        let source = path.symlink_metadata()?;
        if source.is_symlink() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(fs::read_link(&path)?, &target)?;
            #[cfg(not(unix))]
            anyhow::bail!("{} is a link to another place", path.display());
        } else if source.is_dir() {
            fs::create_dir(&target)?;
            for name in names(&path)? {
                self.copy(from, staging, &relative.join(name))?;
            }
            fs::set_permissions(&target, source.permissions())?;
        } else {
            ensure!(source.is_file(), "{} is not a file", path.display());
            // Two different spellings can name one file on the target disk.
            let mut file = File::create_new(&target)?;
            io::copy(&mut File::open(&path)?, &mut file)?;
            file.set_modified(source.modified()?)?;
            file.set_permissions(source.permissions())?;
            file.sync_all()?;
        }
        self.entries.push(Entry {
            relative: relative.into(),
            source,
            copy: target.symlink_metadata()?,
        });
        Ok(())
    }

    fn publish(&self, staging: &Path, to: &Path) -> Result<()> {
        rename_new(&staging.join(&self.name), &to.join(&self.name))
            .map_err(|e| refused(&self.name, e))
    }
}

#[derive(Clone, Copy)]
enum Side {
    Originals,
    Copies,
}

fn clean(trees: &[Tree], from: &Path, to: &Path, side: Side) -> Result<()> {
    let entries = || trees.iter().flat_map(|tree| &tree.entries);
    let check = || -> Result<()> {
        // Check the entire batch before removing the first file. Use only
        // recorded names, never a recursive deletion of a published folder.
        for entry in entries() {
            unchanged(&from.join(&entry.relative), &entry.source, true)?;
            unchanged(&to.join(&entry.relative), &entry.copy, true)?;
        }
        for entry in entries() {
            let (base, before, other, after) = match side {
                Side::Originals => (from, &entry.source, to, &entry.copy),
                Side::Copies => (to, &entry.copy, from, &entry.source),
            };
            let path = base.join(&entry.relative);
            let peer = other.join(&entry.relative);
            unchanged(&path, before, false)?;
            unchanged(&peer, after, false)?;
            if before.is_dir() {
                // Fails if another file arrived since we read the directory.
                fs::remove_dir(&path)?;
            } else {
                replace::remove(&path, |aside| {
                    unchanged(aside, before, false)?;
                    let same = if before.is_symlink() {
                        fs::read_link(aside)? == fs::read_link(&peer)?
                    } else {
                        same_bytes(aside, &peer)?
                    };
                    ensure!(same, "{} changed during the move", path.display());
                    Ok(())
                })?;
            }
        }
        Ok(())
    };
    check().with_context(|| {
        format!(
            "Not all files could be moved. Check both {} and {}",
            from.display(),
            to.display()
        )
    })
}

fn unchanged(path: &Path, old: &Metadata, check_directory_time: bool) -> Result<()> {
    let now = path.symlink_metadata()?;
    let parent = path.parent().context("Missing parent")?;
    let same = now.file_type() == old.file_type() && normalise(parent)? == parent;
    #[cfg(unix)]
    let same = {
        use std::os::unix::fs::MetadataExt;
        same && (now.dev(), now.ino()) == (old.dev(), old.ino())
    };
    // Removing our own children changes the directory's timestamp.
    let time = old.is_dir() && !check_directory_time || now.modified()? == old.modified()?;
    ensure!(
        same && time && (old.is_dir() || now.len() == old.len()),
        "{} changed during the move",
        path.display()
    );
    Ok(())
}

// A timestamp can have coarse resolution. Check the actual bytes before
// giving up either version, including during a rollback.
fn same_bytes(one: &Path, two: &Path) -> io::Result<bool> {
    let (mut one, mut two) = (File::open(one)?, File::open(two)?);
    let (mut a, mut b) = ([0; 32 * 1024], [0; 32 * 1024]);
    loop {
        let n = one.read(&mut a)?;
        if n == 0 {
            return Ok(two.read(&mut b)? == 0);
        }
        two.read_exact(&mut b[..n])?;
        if a[..n] != b[..n] {
            return Ok(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neither_completion_nor_rollback_can_delete_late_work() -> Result<()> {
        for side in [Side::Originals, Side::Copies] {
            for new in [true, false] {
                let home = tempfile::tempdir()?;
                let dir = normalise(home.path())?;
                let from = dir.join("chat");
                let to = dir.join("project");
                fs::create_dir_all(from.join("src"))?;
                fs::create_dir(&to)?;
                fs::write(from.join("src/app"), "first")?;
                let stage = tempfile::tempdir_in(&to)?;
                let tree = Tree::stage(&from, stage.path(), OsStr::new("src"))?;
                tree.publish(stage.path(), &to)?;
                let changed = match side {
                    Side::Originals => &from,
                    Side::Copies => &to,
                };
                let file = changed.join(if new { "src/late" } else { "src/app" });
                if new {
                    fs::write(&file, "later")?;
                } else {
                    // Same size and timestamp, as on a disk with a coarse clock.
                    let when = fs::metadata(&file)?.modified()?;
                    fs::write(&file, "later")?;
                    File::options()
                        .write(true)
                        .open(&file)?
                        .set_modified(when)?;
                }
                assert!(clean(&[tree], &from, &to, side).is_err());
                assert_eq!(fs::read_to_string(&file)?, "later");
                assert!(from.join("src/app").is_file() || to.join("src/app").is_file());
            }
        }
        Ok(())
    }

    #[test]
    fn a_late_collision_rolls_back_only_the_published_copies() -> Result<()> {
        let home = tempfile::tempdir()?;
        let from = home.path().join("chat");
        let to = home.path().join("project");
        fs::create_dir_all(from.join("src"))?;
        fs::create_dir(&to)?;
        fs::write(from.join("src/app"), "code")?;
        fs::write(from.join("notes"), "mine")?;
        fs::write(to.join("notes"), "theirs")?;
        let order = ["src", "notes"].map(OsString::from);
        assert!(across(&from, &to, &order).is_err());
        assert_eq!(names(&to)?, ["notes"]);
        assert_eq!(fs::read_to_string(to.join("notes"))?, "theirs");
        assert_eq!(fs::read_to_string(from.join("notes"))?, "mine");
        assert_eq!(fs::read_to_string(from.join("src/app"))?, "code");
        Ok(())
    }
}
