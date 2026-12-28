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

mod staging;
#[cfg(windows)]
mod streams;
use staging::Staging;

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
    let mut staging = Staging::new(to)?;
    let copies = files
        .iter()
        .map(|name| Tree::stage(from, &mut staging, name))
        .collect::<Result<Vec<_>>>()?;
    publish(from, to, staging, copies)
}

fn publish(from: &Path, to: &Path, mut staging: Staging, copies: Vec<Tree>) -> Result<()> {
    // Account for new top-level names too. Once published, none of these
    // paths belong exclusively to us, even if a later rename fails.
    ensure!(
        names(from)?.len() == copies.len(),
        "The temporary folder changed during the copy. Nothing was moved."
    );
    for entry in copies.iter().flat_map(|tree| &tree.entries) {
        unchanged(&from.join(&entry.relative), &entry.source, Check::Batch)?;
    }
    let mut placed = Vec::new();
    for mut tree in copies {
        if let Err(error) = staging.publish(&mut tree, to) {
            // A rollback must not take a late edit or addition back into
            // staging with the disposable copies.
            clean(&placed, from, to, Side::Copies)?;
            return Err(error);
        }
        placed.push(tree);
    }
    drop(staging);
    #[cfg(target_os = "macos")]
    File::open(to)?
        .sync_all()
        .context("Could not flush the copies. The originals are still in the temporary folder.")?;
    clean(&placed, from, to, Side::Originals)
}

impl Tree {
    fn stage(from: &Path, staging: &mut Staging, name: &OsStr) -> Result<Self> {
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

    fn copy(&mut self, from: &Path, staging: &mut Staging, relative: &Path) -> Result<()> {
        let path = from.join(relative);
        let target = staging.root.join(relative);
        let source = path.symlink_metadata()?;
        if source.is_symlink() {
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(fs::read_link(&path)?, &target)?;
                staging.created(&target, false);
                #[cfg(target_os = "macos")]
                staging::copy_attributes(&path, &target, &source)?;
            }
            #[cfg(not(unix))]
            anyhow::bail!("{} is a link to another place", path.display());
        } else if source.is_dir() {
            #[cfg(windows)]
            staging::create_directory(&path, &target)?;
            #[cfg(not(windows))]
            fs::create_dir(&target)?;
            staging.created(&target, true);
            for name in names(&path)? {
                self.copy(from, staging, &relative.join(name))?;
            }
            #[cfg(target_os = "macos")]
            staging::copy_attributes(&path, &target, &source)?;
            #[cfg(not(target_os = "macos"))]
            fs::set_permissions(&target, source.permissions())?;
        } else {
            ensure!(source.is_file(), "{} is not a file", path.display());
            staging.copy_file(&path, &target, &source)?;
        }
        #[cfg(windows)]
        streams::check(&path, &target)?;
        self.entries.push(Entry {
            relative: relative.into(),
            source,
            copy: target.symlink_metadata()?,
        });
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Side {
    Originals,
    Copies,
}

impl Entry {
    /// The entry we intend to remove comes first, including during rollback.
    fn paths(&self, from: &Path, to: &Path, side: Side) -> [(PathBuf, &Metadata); 2] {
        let original = (from.join(&self.relative), &self.source);
        let copy = (to.join(&self.relative), &self.copy);
        match side {
            Side::Originals => [original, copy],
            Side::Copies => [copy, original],
        }
    }
}

/// Compare the whole batch before removing anything. Opening each pair can
/// dominate a move on a busy disk. Only this read-only pass runs concurrently.
fn verify(trees: &[Tree], from: &Path, to: &Path, side: Side) -> Result<()> {
    let check = |entry: &Entry| {
        let [(path, before), (peer, after)] = entry.paths(from, to, side);
        unchanged(&path, before, Check::Batch)?;
        unchanged(&peer, after, Check::Batch)?;
        same_contents(&path, &peer, before)
    };
    let entries: Vec<_> = trees.iter().flat_map(|tree| &tree.entries).collect();
    if entries.len() < 64 {
        return entries.into_iter().try_for_each(check);
    }
    std::thread::scope(|scope| {
        let mut readers = vec![];
        for part in entries.chunks(entries.len().div_ceil(4)) {
            let compare = move || part.iter().copied().try_for_each(check);
            readers.push(std::thread::Builder::new().spawn_scoped(scope, compare)?);
        }
        for reader in readers {
            reader.join().ok().context("File comparison stopped")??;
        }
        Ok(())
    })
}

fn clean(trees: &[Tree], from: &Path, to: &Path, side: Side) -> Result<()> {
    let check = || -> Result<()> {
        verify(trees, from, to, side)?;
        // Recheck each recorded name in order. Never recursively delete a published folder.
        for entry in trees.iter().flat_map(|tree| &tree.entries) {
            let [(path, before), (peer, after)] = entry.paths(from, to, side);
            unchanged(&path, before, Check::Cleanup)?;
            unchanged(&peer, after, Check::Cleanup)?;
            if before.is_dir() {
                same_contents(&path, &peer, before)?;
                // Fails if another file arrived since we read the directory.
                fs::remove_dir(&path)?;
            } else {
                replace::remove(&path, |aside| {
                    unchanged(aside, before, Check::Renamed)?;
                    same_contents(aside, &peer, before)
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Check {
    Batch,
    Cleanup,
    Renamed,
}

fn unchanged(path: &Path, old: &Metadata, check: Check) -> Result<Metadata> {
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
    let children_removed = old.is_dir() && check == Check::Cleanup;
    let time = children_removed || now.modified()? == old.modified()?;
    // Editing an extended attribute leaves mtime alone. Our own renames
    // change ctime, so check it up to that point and refresh it afterwards.
    #[cfg(target_os = "macos")]
    let time = {
        use std::os::unix::fs::MetadataExt;
        time && (children_removed
            || check == Check::Renamed
            || (now.ctime(), now.ctime_nsec()) == (old.ctime(), old.ctime_nsec()))
    };
    ensure!(
        same && time && (old.is_dir() || now.len() == old.len()),
        "{} changed during the move",
        path.display()
    );
    Ok(now)
}

// A timestamp can have coarse resolution. Check the actual bytes before
// giving up either version, including during a rollback.
fn same_contents(path: &Path, other: &Path, before: &Metadata) -> Result<()> {
    #[cfg(windows)]
    streams::check(path, other)?;
    if before.is_dir() {
        return Ok(());
    }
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
    fn a_failed_second_look_leaves_no_copies() -> Result<()> {
        let home = tempfile::tempdir()?;
        let base = normalise(home.path())?;
        let from = base.join("chat");
        let to = base.join("project");
        fs::create_dir_all(from.join("src"))?;
        fs::create_dir(&to)?;
        fs::write(from.join("notes.md"), "Notes")?;
        fs::write(from.join("src/app.py"), "print()")?;
        let mut stage = Staging::new(&to)?;
        let copies =
            ["notes.md", "src"].map(|name| Tree::stage(&from, &mut stage, OsStr::new(name)));
        let copies = copies.into_iter().collect::<Result<_>>()?;
        // The number of top-level names is unchanged, but the second look
        // at src/app.py must fail before even notes.md becomes visible.
        fs::rename(from.join("src"), from.join("renamed"))?;
        let error = publish(&from, &to, stage, copies).unwrap_err();
        assert_eq!(
            error.downcast_ref::<io::Error>().unwrap().kind(),
            io::ErrorKind::NotFound
        );
        assert!(names(&to)?.is_empty());
        assert_eq!(fs::read_to_string(from.join("renamed/app.py"))?, "print()");
        assert_eq!(fs::read_to_string(from.join("notes.md"))?, "Notes");
        Ok(())
    }

    #[test]
    fn what_is_written_during_a_copy_is_not_lost() -> Result<()> {
        let home = tempfile::tempdir()?;
        let base = normalise(home.path())?;
        let from = base.join("chat");
        let to = base.join("project");
        fs::create_dir(&from)?;
        fs::create_dir(&to)?;
        fs::write(from.join("notes.md"), "Notes")?;
        let mut stage = Staging::new(&to)?;
        let tree = Tree::stage(&from, &mut stage, OsStr::new("notes.md"))?;
        // Write at the exact boundary, without waiting for a worker to
        // notice a temporary name that might already have disappeared.
        fs::write(from.join("late.txt"), "late")?;
        assert!(publish(&from, &to, stage, vec![tree]).is_err());
        assert!(names(&to)?.is_empty());
        assert_eq!(fs::read_to_string(from.join("notes.md"))?, "Notes");
        assert_eq!(fs::read_to_string(from.join("late.txt"))?, "late");
        Ok(())
    }

    #[test]
    fn staging_removes_only_the_unpublished_copies() -> Result<()> {
        let home = tempfile::tempdir()?;
        let base = normalise(home.path())?;
        let from = base.join("chat");
        let to = base.join("project");
        fs::create_dir_all(from.join("src"))?;
        fs::create_dir(&to)?;
        fs::write(from.join("src/app"), "code")?;
        fs::write(from.join("notes"), "mine")?;
        let mut stage = Staging::new(&to)?;
        let root = stage.root.clone();
        let mut notes = Tree::stage(&from, &mut stage, OsStr::new("notes"))?;
        Tree::stage(&from, &mut stage, OsStr::new("src"))?;
        stage.publish(&mut notes, &to)?;
        fs::write(root.join("notes"), "late")?;
        drop(stage);
        assert_eq!(names(&root)?, ["notes"]);
        assert_eq!(fs::read_to_string(root.join("notes"))?, "late");
        assert_eq!(fs::read_to_string(to.join("notes"))?, "mine");
        assert_eq!(fs::read_to_string(from.join("src/app"))?, "code");
        Ok(())
    }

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
                let mut stage = Staging::new(&to)?;
                let mut tree = Tree::stage(&from, &mut stage, OsStr::new("src"))?;
                stage.publish(&mut tree, &to)?;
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
        let mut stage = Staging::new(&to)?;
        let mut trees = Vec::new();
        // The last file belongs to a different reader than the first.
        for n in 0..100 {
            let name = format!("file-{n}");
            fs::write(from.join(&name), "original")?;
            let mut tree = Tree::stage(&from, &mut stage, OsStr::new(&name))?;
            stage.publish(&mut tree, &to)?;
            trees.push(tree);
        }
        let last = from.join("file-99");
        let when = fs::metadata(&last)?.modified()?;
        fs::write(&last, "modified")?;
        File::options()
            .write(true)
            .open(&last)?
            .set_modified(when)?;
        assert!(clean(&trees, &from, &to, Side::Originals).is_err());
        assert_eq!(names(&from)?.len(), trees.len());
        assert_eq!(fs::read_to_string(&last)?, "modified");
        assert_eq!(fs::read_to_string(from.join("file-0"))?, "original");
        assert_eq!(fs::read_to_string(to.join("file-99"))?, "original");
        Ok(())
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn a_late_metadata_edit_prevents_cleanup() -> Result<()> {
        for side in [Side::Originals, Side::Copies] {
            for item in ["src", "src/app"] {
                let home = tempfile::tempdir()?;
                let root = normalise(home.path())?;
                let from = root.join("chat");
                let to = root.join("project");
                fs::create_dir_all(from.join("src"))?;
                fs::create_dir(&to)?;
                fs::write(from.join("src/app"), "data")?;
                #[cfg(windows)]
                fs::write(from.join(format!("{item}:extra")), "first")?;
                let mut stage = Staging::new(&to)?;
                let mut tree = Tree::stage(&from, &mut stage, OsStr::new("src"))?;
                stage.publish(&mut tree, &to)?;
                let changed = match side {
                    Side::Originals => &from,
                    Side::Copies => &to,
                };
                let path = changed.join(item);
                let when = fs::metadata(&path)?.modified()?;
                #[cfg(target_os = "macos")]
                {
                    assert!(
                        std::process::Command::new("/usr/bin/xattr")
                            .args(["-w", "dev.initd.test", "later"])
                            .arg(&path)
                            .status()?
                            .success()
                    );
                }
                #[cfg(windows)]
                {
                    use std::os::windows::fs::OpenOptionsExt;
                    use windows_sys::Win32::Storage::FileSystem::{
                        FILE_FLAG_BACKUP_SEMANTICS, FILE_WRITE_ATTRIBUTES,
                    };
                    fs::write(changed.join(format!("{item}:extra")), "later")?;
                    File::options()
                        .access_mode(FILE_WRITE_ATTRIBUTES)
                        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                        .open(&path)?
                        .set_modified(when)?;
                }
                assert_eq!(fs::metadata(&path)?.modified()?, when);
                assert!(clean(&[tree], &from, &to, side).is_err());
                #[cfg(target_os = "macos")]
                {
                    let value = std::process::Command::new("/usr/bin/xattr")
                        .args(["-p", "dev.initd.test"])
                        .arg(path)
                        .output()?;
                    assert!(value.status.success());
                    assert_eq!(value.stdout, b"later\n");
                }
                #[cfg(windows)]
                assert_eq!(
                    fs::read_to_string(changed.join(format!("{item}:extra")))?,
                    "later"
                );
                assert_eq!(fs::read_to_string(changed.join("src/app"))?, "data");
            }
        }
        Ok(())
    }

    #[test]
    fn content_comparison_reaches_the_last_byte_past_a_buffer_boundary() -> Result<()> {
        let home = tempfile::tempdir()?;
        let a = home.path().join("a");
        let b = home.path().join("b");
        let mut bytes = vec![0; 32 * 1024 + 1];
        fs::write(&a, &bytes)?;
        fs::write(&b, &bytes)?;
        assert!(same_bytes(&a, &b)?);
        *bytes.last_mut().unwrap() = 1;
        fs::write(&b, &bytes)?;
        assert!(!same_bytes(&a, &b)?);
        fs::write(&a, &bytes[..bytes.len() - 1])?;
        assert!(!same_bytes(&a, &b)?);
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
