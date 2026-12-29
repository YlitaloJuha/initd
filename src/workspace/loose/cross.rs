//! A move between volumes. Only unpublished copies are disposable. Once a
//! name is visible, the user or another program can start editing it.
use super::{names, normalise, refused, rename_new};
use crate::workspace::replace::{self, same_bytes};
use anyhow::{Context, Result, ensure};
use std::{
    ffi::{OsStr, OsString},
    fs::{self, File, Metadata},
    io,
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
    /// Whether it has access rules beyond its mode that the copy does not have yet.
    #[cfg(target_os = "macos")]
    rules: bool,
}

/// One top-level name and everything below it, children before parents.
struct Tree {
    name: OsString,
    entries: Vec<Entry>,
}

/// Copies everything, then removes the originals. An original that is in use, cannot
/// be deleted or cannot be copied exactly stays, and is no reason to stay with the
/// chat: all copies are in place. A disk that fails is one.
pub(super) fn across(from: &Path, to: &Path, files: &[OsString]) -> Result<()> {
    let (from, to) = (normalise(from)?, normalise(to)?);
    let (from, to) = (from.as_path(), to.as_path());
    // Say so before a long copy, and not after half of it has its place.
    for name in files {
        if to.join(name).symlink_metadata().is_ok() {
            return Err(refused(name, io::ErrorKind::AlreadyExists.into()));
        }
    }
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
    // From here on only an edited original or a failing disk is a reason to stop.
    // The names are taken, so the person could not even try again.
    #[cfg(target_os = "macos")]
    {
        for entry in placed.iter_mut().flat_map(|tree| &mut tree.entries) {
            if entry.rules {
                // The original stays if this fails.
                let _ = staging::copy_rules(entry, from, to);
            }
        }
        File::open(to).and_then(|dir| replace::flush(&dir)).with_context(|| {
            format!(
                "The disk could not save the copies in {}. The originals are still in the temporary folder.",
                to.display()
            )
        })?;
    }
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
        #[cfg(target_os = "macos")]
        let rules;
        if source.is_symlink() {
            #[cfg(unix)]
            {
                std::os::unix::fs::symlink(fs::read_link(&path)?, &target)?;
                staging.created(&target, false);
                #[cfg(target_os = "macos")]
                {
                    rules = staging::copy_attributes(&path, &target, &source)?;
                }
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
            {
                rules = staging::copy_attributes(&path, &target, &source)?;
            }
            #[cfg(not(target_os = "macos"))]
            fs::set_permissions(&target, source.permissions())?;
        } else {
            ensure!(source.is_file(), "{} is not a file", path.display());
            #[cfg(target_os = "macos")]
            {
                rules = staging.copy_file(&path, &target, &source)?;
            }
            #[cfg(not(target_os = "macos"))]
            staging.copy_file(&path, &target, &source)?;
        }
        #[cfg(windows)]
        streams::check(&path, &target)?;
        self.entries.push(Entry {
            relative: relative.into(),
            source,
            copy: target.symlink_metadata()?,
            #[cfg(target_os = "macos")]
            rules,
        });
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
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

    /// Whether this side can go, as the other one has the same contents.
    fn is_spare(&self, from: &Path, to: &Path, side: Side) -> Result<bool> {
        let [(path, before), (peer, after)] = self.paths(from, to, side);
        unchanged(&path, before, Check::Batch)?;
        #[cfg(target_os = "macos")]
        if side == Side::Originals && self.rules {
            return Ok(false);
        }
        let same = in_place(&peer, after)
            .and_then(|()| same_contents(&path, &peer, before))
            .and_then(|()| in_place(&peer, after));
        let Err(error) = same else {
            return Ok(true);
        };
        // Git or a sync program may have been at the new copy already, or keep one of
        // both to itself. That is no reason to go back: the original of that file stays.
        let taken = match cause(&error) {
            Some(e) => is_busy(e),
            None => match unchanged(&peer, after, Check::Batch) {
                Ok(_) => false,
                Err(e) => cause(&e).is_none_or(is_busy),
            },
        };
        ensure!(side == Side::Originals && taken, error);
        Ok(false)
    }

    /// Everything was compared before, but both sides can change until the very
    /// moment that one of them goes.
    fn remove(&self, from: &Path, to: &Path, side: Side) -> Result<()> {
        let [(path, before), (peer, after)] = self.paths(from, to, side);
        unchanged(&path, before, Check::Cleanup)?;
        let stands = || match side {
            Side::Originals => in_place(&peer, after),
            Side::Copies => unchanged(&peer, after, Check::Cleanup).map(drop),
        };
        stands()?;
        if before.is_dir() {
            // Fails if another file arrived since we read the directory.
            #[cfg(windows)]
            {
                streams::check(&path, &peer)?;
                staging::remove_directory(&path)?;
            }
            #[cfg(not(windows))]
            fs::remove_dir(&path)?;
            return Ok(());
        }
        replace::remove(&path, |aside| {
            unchanged(aside, before, Check::Renamed)?;
            // The disk of the copies can have a coarse clock.
            same_contents(aside, &peer, before)?;
            stands()?;
            // A program that has it open can have written to it during the comparison.
            unchanged(aside, before, Check::Renamed)?;
            #[cfg(windows)]
            if side == Side::Copies {
                staging::writable(aside)?;
            }
            Ok(())
        })
    }
}

/// Compare the whole batch before removing anything, and return what can go in
/// the same order. Opening each pair can dominate a move on a busy disk. Only
/// this read-only pass runs concurrently.
fn verify<'a>(trees: &'a [Tree], from: &Path, to: &Path, side: Side) -> Result<Vec<&'a Entry>> {
    let compare = |part: &[&'a Entry]| -> Result<Vec<&'a Entry>> {
        let mut spare = vec![];
        for &entry in part {
            if entry.is_spare(from, to, side)? {
                spare.push(entry);
            }
        }
        Ok(spare)
    };
    let entries: Vec<_> = trees.iter().flat_map(|tree| &tree.entries).collect();
    if entries.len() < 64 {
        return compare(&entries);
    }
    std::thread::scope(|scope| {
        let mut readers = vec![];
        for part in entries.chunks(entries.len().div_ceil(4)) {
            let compare = &compare;
            readers.push(std::thread::Builder::new().spawn_scoped(scope, move || compare(part))?);
        }
        let mut spare = vec![];
        for reader in readers {
            spare.extend(reader.join().ok().context("File comparison stopped")??);
        }
        Ok(spare)
    })
}

/// Has the second of two names taken after both were copied, which the check
/// before a copy cannot see.
#[cfg(test)]
pub(super) fn collide(from: &Path, to: &Path) -> Result<()> {
    let mut staging = Staging::new(to)?;
    let mut copies = vec![];
    for name in ["src", "notes.md"] {
        copies.push(Tree::stage(from, &mut staging, name.as_ref())?);
    }
    fs::write(to.join("notes.md"), "Mine")?;
    publish(from, to, staging, copies)
}

fn clean(trees: &[Tree], from: &Path, to: &Path, side: Side) -> Result<()> {
    let check = || -> Result<()> {
        let spare = verify(trees, from, to, side)?;
        is_reachable(trees, to)?;
        // Recheck each recorded name in order. Never recursively delete a published folder.
        for entry in spare {
            let Err(error) = entry.remove(from, to, side) else {
                continue;
            };
            // One original may be locked, in use or edited just now. The rest
            // still go, as the chat goes on with the copies.
            let own = cause(&error).is_none_or(is_busy);
            ensure!(side == Side::Originals && own, error);
        }
        is_reachable(trees, to)
    };
    check().with_context(|| {
        format!(
            "Not all files could be moved. Check both {} and {}",
            from.display(),
            to.display()
        )
    })
}

/// The answer of the system, unless we found the difference ourselves.
fn cause(error: &anyhow::Error) -> Option<&io::Error> {
    error.chain().find_map(|e| e.downcast_ref())
}

/// Whether this is about one file, which is in use, protected or gone. Anything else,
/// such as a read error, is about the disk, and then no more originals may go.
fn is_busy(error: &io::Error) -> bool {
    use io::ErrorKind::*;
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{
            ERROR_DELETE_PENDING, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION,
            ERROR_USER_MAPPED_FILE, ERROR_VIRUS_INFECTED,
        };
        let codes = [
            ERROR_DELETE_PENDING,
            ERROR_LOCK_VIOLATION,
            ERROR_SHARING_VIOLATION,
            ERROR_USER_MAPPED_FILE,
            ERROR_VIRUS_INFECTED,
        ];
        let code = error.raw_os_error().map(|code| code as u32);
        if code.is_some_and(|code| codes.contains(&code)) {
            return true;
        }
    }
    matches!(
        error.kind(),
        NotFound
            | PermissionDenied
            | ResourceBusy
            | ExecutableFileBusy
            | WouldBlock
            | Deadlock
            | NotADirectory
            | IsADirectory
            | DirectoryNotEmpty
            // Setting an original aside can need room on its own disk.
            | StorageFull
    )
}

/// A disk that was unplugged looks as if all copies were gone.
fn is_reachable(_trees: &[Tree], to: &Path) -> Result<()> {
    let _now = to.symlink_metadata()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let copies = _trees.iter().flat_map(|tree| &tree.entries);
        ensure!(
            copies.map(|e| e.copy.dev()).all(|dev| dev == _now.dev()),
            "The disk of {} is gone",
            to.display()
        );
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Check {
    Batch,
    Cleanup,
    Renamed,
    /// Some disks take a new name only with a new file.
    Placed,
}

/// Whether the way to this path leads through a link. Both roots were normalised.
fn is_direct(path: &Path) -> Result<bool> {
    let parent = path.parent().context("Missing parent")?;
    if normalise(parent)? == parent {
        return Ok(true);
    }
    // Mac OS Extended has its own spelling for letters such as "ö".
    let link = |part: &Path| part.symlink_metadata().is_ok_and(|m| m.is_symlink());
    Ok(cfg!(target_os = "macos") && !parent.ancestors().any(link))
}

/// Whether this is the same file, folder or link, and not another one with its name.
#[cfg(unix)]
fn is_same(now: &Metadata, old: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    // On exFAT and FAT an empty file has a new number after each rename.
    let empty = old.is_file() && old.len() == 0;
    now.file_type() == old.file_type()
        && now.dev() == old.dev()
        && (now.ino() == old.ino() || empty)
}

/// Windows tells the number of a file only for an open one. Its contents and streams
/// are compared anyway.
#[cfg(not(unix))]
fn is_same(now: &Metadata, old: &Metadata) -> bool {
    now.file_type() == old.file_type()
}

/// Whether our copy is still here, and not a way back to the other side. Others may
/// have touched it.
fn in_place(path: &Path, old: &Metadata) -> Result<()> {
    ensure!(
        is_same(&path.symlink_metadata()?, old) && is_direct(path)?,
        "{} changed during the move",
        path.display()
    );
    Ok(())
}

/// Windows sets the archive bit when a file is renamed, and sync programs have
/// bits of their own. Network disks hide what begins with a dot, as the names do that
/// files have while we look at them.
#[cfg(windows)]
fn access(meta: &Metadata) -> u32 {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_SYSTEM};
    meta.file_attributes() & (FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_SYSTEM)
}

#[cfg(not(windows))]
fn access(meta: &Metadata) -> fs::Permissions {
    meta.permissions()
}

fn unchanged(path: &Path, old: &Metadata, check: Check) -> Result<Metadata> {
    let now = path.symlink_metadata()?;
    let new = check == Check::Placed && !old.is_dir() && now.file_type() == old.file_type();
    let same = (new || is_same(&now, old)) && access(&now) == access(old) && is_direct(path)?;
    // Removing our own children changes the directory's timestamp.
    let children_removed = old.is_dir() && check == Check::Cleanup;
    let time = children_removed || now.modified()? == old.modified()?;
    // Editing an extended attribute leaves mtime alone. Our own renames
    // change ctime, so check it up to that point and refresh it afterwards.
    #[cfg(target_os = "macos")]
    let time = {
        use std::os::unix::fs::MetadataExt;
        // It is also that of all other names of the file, which go one by one.
        time && (children_removed
            || matches!(check, Check::Renamed | Check::Placed)
            || check == Check::Cleanup && old.nlink() > 1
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

#[cfg(test)]
mod tests;
