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
            copy_file(&path, &target, &source)?;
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

// Two different spellings can name one file on the target disk. Require a
// vacant name in staging too, and preserve data outside the main byte stream.
#[cfg(not(windows))]
fn copy_file(path: &Path, target: &Path, source: &Metadata) -> Result<()> {
    let mut file = File::create_new(target)?;
    io::copy(&mut File::open(path)?, &mut file)?;
    file.set_modified(source.modified()?)?;
    file.set_permissions(source.permissions())?;
    // Checks hard links, copies macOS ACLs and extended attributes, then syncs.
    replace::dress(&file, path)
}

#[cfg(windows)]
fn copy_file(path: &Path, target: &Path, source: &Metadata) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::CopyFileW;
    // A read-only original would fail deletion after publication.
    ensure!(
        !source.permissions().readonly(),
        "{} is read-only",
        path.display()
    );
    replace::require_single_link(&File::open(path)?)?;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    // SAFETY: both UTF-16 paths live through the call. Copy alternate data
    // streams as well, and fail if the destination already exists.
    if unsafe { CopyFileW(wide(path).as_ptr(), wide(target).as_ptr(), 1) } == 0 {
        return Err(io::Error::last_os_error().into());
    }
    File::options().write(true).open(target)?.sync_all()?;
    Ok(())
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
            let original = from.join(&entry.relative);
            let copy = to.join(&entry.relative);
            unchanged(&original, &entry.source, true)?;
            unchanged(&copy, &entry.copy, true)?;
            if !entry.source.is_dir() {
                same_contents(&original, &copy, &entry.source)?;
            }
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
                    same_contents(&peer, aside, before)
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
    let same = now.file_type() == old.file_type()
        && now.permissions() == old.permissions()
        && normalise(parent)? == parent;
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
fn same_contents(path: &Path, other: &Path, before: &Metadata) -> Result<()> {
    let same = if before.is_symlink() {
        fs::read_link(path)? == fs::read_link(other)?
    } else {
        same_bytes(path, other)?
    };
    ensure!(same, "{} changed during the move", path.display());
    Ok(())
}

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
    fn a_change_in_the_last_entry_stops_cleanup_before_the_first_removal() -> Result<()> {
        let home = tempfile::tempdir()?;
        let dir = normalise(home.path())?;
        let from = dir.join("chat");
        let to = dir.join("project");
        fs::create_dir(&from)?;
        fs::create_dir(&to)?;
        let stage = tempfile::tempdir_in(&to)?;
        let mut trees = Vec::new();
        for name in ["first", "last"] {
            fs::write(from.join(name), "original")?;
            let tree = Tree::stage(&from, stage.path(), OsStr::new(name))?;
            tree.publish(stage.path(), &to)?;
            trees.push(tree);
        }
        let last = from.join("last");
        let when = fs::metadata(&last)?.modified()?;
        fs::write(&last, "modified")?;
        File::options()
            .write(true)
            .open(&last)?
            .set_modified(when)?;
        assert!(clean(&trees, &from, &to, Side::Originals).is_err());
        assert_eq!(fs::read_to_string(&last)?, "modified");
        assert_eq!(fs::read_to_string(from.join("first"))?, "original");
        assert_eq!(fs::read_to_string(to.join("last"))?, "original");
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
