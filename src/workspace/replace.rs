//! Replace a regular file without silently breaking aliases or dropping metadata.
use anyhow::{Context, Error, Result, ensure};
#[cfg(unix)]
use std::io;
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
};
use tempfile::{PathPersistError, TempPath};

fn require_single_link(source: &File) -> Result<()> {
    ensure!(
        links(source)? == 1,
        "This file has multiple hard links. Copy your edits to a new file to avoid separating the linked copies."
    );
    Ok(())
}

/// Check the exact contents of a regular file with one name. Bound the read
/// even if another writer is appending while we compare.
pub(crate) fn matches(path: &Path, expected: &[u8]) -> Result<bool> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() != expected.len() as u64 {
        return Ok(false);
    }
    let mut file = File::open(path)?;
    require_single_link(&file)?;
    let mut buf = [0; 8192];
    for chunk in expected.chunks(buf.len()) {
        let part = &mut buf[..chunk.len()];
        file.read_exact(part)?;
        if part != chunk {
            return Ok(false);
        }
    }
    Ok(file.read(&mut buf[..1])? == 0)
}

/// Gives a new file what else belongs to the one that it will replace.
pub(crate) fn dress(tmp: &File, path: &Path) -> Result<()> {
    copy_metadata(tmp, &File::open(path)?)?;
    tmp.sync_all()?;
    Ok(())
}

fn copy_metadata(_tmp: &File, source: &File) -> Result<()> {
    require_single_link(source)?;
    #[cfg(target_os = "macos")]
    copy_attributes(_tmp, source, libc::COPYFILE_ACL | libc::COPYFILE_XATTR)?;
    Ok(())
}

#[cfg(target_os = "macos")]
pub(super) fn copy_attributes(tmp: &File, source: &File, what: u32) -> Result<()> {
    use std::os::fd::AsRawFd;
    // SAFETY: both descriptors remain open and only metadata is copied.
    if unsafe {
        libc::fcopyfile(
            source.as_raw_fd(),
            tmp.as_raw_fd(),
            std::ptr::null_mut(),
            what,
        )
    } != 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

/// Whether there are access rules to copy. Few files have any.
#[cfg(target_os = "macos")]
pub(super) fn has_rules(source: &File) -> bool {
    use std::{ffi::c_void, os::fd::AsRawFd};
    // From sys/acl.h, which the libc crate leaves out.
    const ACL_TYPE_EXTENDED: libc::c_int = 0x100;
    unsafe extern "C" {
        fn acl_get_fd_np(fd: libc::c_int, kind: libc::c_int) -> *mut c_void;
        fn acl_free(rules: *mut c_void) -> libc::c_int;
    }
    // SAFETY: the descriptor stays open, and what we get is only freed.
    unsafe {
        let rules = acl_get_fd_np(source.as_raw_fd(), ACL_TYPE_EXTENDED);
        !rules.is_null() && acl_free(rules) == 0
    }
}

fn place(new: TempPath, path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use super::wide_path;
        use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
        // SAFETY: both UTF-16 buffers live through the call. Require the system to
        // merge streams and access controls, treating merge errors as failures.
        if unsafe {
            ReplaceFileW(
                wide_path(path).as_ptr(),
                wide_path(&new).as_ptr(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                std::ptr::null(),
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    #[cfg(not(windows))]
    new.persist(path)?;
    Ok(())
}

/// On a Mac check the file that the exchange actually displaced. If it was
/// unexpected, only undo the exchange while our version is still in place.
pub(crate) fn checked(
    new: TempPath,
    path: &Path,
    check: impl Fn(&Path) -> Result<()>,
    _ours: impl Fn(&Path) -> bool,
) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::MetadataExt;
        let staged = new.symlink_metadata()?;
        if swap(&new, path) {
            let Err(error) = check(&new) else {
                return Ok(());
            };
            // A writer can replace our file, or change the very same inode.
            // Check both sides of the rollback before dropping the temp path.
            let unchanged = |at: &Path| {
                at.symlink_metadata().is_ok_and(|m| {
                    m.dev() == staged.dev()
                        && m.ino() == staged.ino()
                        && m.mode() == staged.mode()
                        && _ours(at)
                })
            };
            if unchanged(path) && swap(&new, path) && unchanged(&new) {
                return Err(error);
            }
            return Err(back(new, path, error));
        }
    }
    // On systems without exchange, check immediately before replacement.
    check(path)?;
    place(new, path)
}

/// Puts a file or link where there is none.
pub(crate) fn create(new: TempPath, path: &Path) -> Result<(), PathPersistError> {
    match new.persist_noclobber(path) {
        #[cfg(unix)]
        Err(mut failed) if unsupported(&failed.error) => match take_name(&failed.path, path) {
            Ok(()) => Ok(()),
            Err(error) => {
                failed.error = error;
                Err(failed)
            }
        },
        result => result,
    }
}

/// Whether the disk cannot rename and refuse a name that is taken in one step.
/// ExFAT and FAT on a Mac cannot, and neither can some network disks.
#[cfg(unix)]
pub(super) fn unsupported(error: &io::Error) -> bool {
    // Linux has one number for the first two.
    let codes = [libc::ENOTSUP, libc::EOPNOTSUPP, libc::EINVAL, libc::ENOSYS];
    (error.raw_os_error()).is_some_and(|code| codes.contains(&code))
}

/// Takes a vacant name with an empty file or folder, which every disk grants only
/// once, and puts ours over that. A check alone could miss someone else's new file.
#[cfg(unix)]
pub(super) fn take_name(from: &Path, to: &Path) -> io::Result<()> {
    let folder = from.symlink_metadata()?.is_dir();
    if folder {
        fs::create_dir(to)?;
    } else {
        File::create_new(to)?;
    }
    fs::rename(from, to).inspect_err(|_| {
        // Give the name back, unless someone else has used it by now.
        let empty = |m: fs::Metadata| m.is_file() && m.len() == 0;
        if folder {
            let _ = fs::remove_dir(to);
        } else if to.symlink_metadata().is_ok_and(empty) {
            let _ = fs::remove_file(to);
        }
    })
}

#[cfg(target_os = "macos")]
fn swap(one: &Path, two: &Path) -> bool {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let name = |p: &Path| CString::new(p.as_os_str().as_bytes());
    let (Ok(one), Ok(two)) = (name(one), name(two)) else {
        return false;
    };
    // SAFETY: both names live through the call.
    unsafe { libc::renamex_np(one.as_ptr(), two.as_ptr(), libc::RENAME_SWAP) == 0 }
}

/// Removes a file or link unless `check` fails for what has just been taken away.
pub(crate) fn remove(path: &Path, check: impl Fn(&Path) -> Result<()>) -> Result<()> {
    let folder = path.parent().context("No folder")?;
    let temp = tempfile::Builder::new().make_in(folder, |at| fs::rename(path, at))?;
    let aside = temp.into_temp_path();
    // It may be locked or in use. Then it has to keep its own name.
    let gone = check(&aside).and_then(|()| Ok(fs::remove_file(&aside)?));
    gone.map_err(|e| back(aside, path, e))
}

/// Returns a file to its place. When something else is there by now it stays beside it.
fn back(mut aside: TempPath, path: &Path, reason: Error) -> Error {
    aside.disable_cleanup(true);
    // On Windows `persist` would make a read-only file writable, under all of its names.
    match super::loose::rename_new(&aside, path) {
        Ok(()) => reason,
        Err(_) => reason.context(format!("What was there is now in {}", aside.display())),
    }
}

#[cfg(unix)]
pub(crate) fn links(file: &File) -> Result<u64> {
    use std::os::unix::fs::MetadataExt;
    Ok(file.metadata()?.nlink())
}

#[cfg(windows)]
pub(crate) fn links(file: &File) -> Result<u64> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is borrowed from a live file and info is writable.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(info.nNumberOfLinks.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::bail;
    use std::io::Write;
    use tempfile::NamedTempFile;

    /// Other programs can write at any moment, also between a look and what follows it.
    #[test]
    fn what_came_in_between_is_neither_removed_nor_replaced() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("a");
        let names = || fs::read_dir(dir.path()).unwrap().count();
        fs::write(&path, "Mine")?;
        let error = remove(&path, |aside| {
            assert!(!path.exists() && fs::read(aside)? == b"Mine");
            bail!("It was changed since.")
        });
        assert_eq!(error.unwrap_err().to_string(), "It was changed since.");
        assert_eq!((fs::read(&path)?, names()), (b"Mine".to_vec(), 1));

        // Its place can be taken by then. Both stay.
        let error = remove(&path, |_| {
            fs::write(&path, "New")?;
            bail!("It was changed since.")
        });
        let error = error.unwrap_err().to_string();
        assert!(error.starts_with("What was there is now in "), "{error}");
        let kept = error.split_once(" now in ").unwrap().1;
        assert_eq!(fs::read(kept)?, b"Mine");
        assert_eq!((fs::read(&path)?, names()), (b"New".to_vec(), 2));

        let mut new = NamedTempFile::new_in(dir.path())?;
        new.write_all(b"Old")?;
        assert!(create(new.into_temp_path(), &path).is_err());
        assert_eq!(fs::read(&path)?, b"New");
        remove(&path, |_| Ok(()))?;
        assert_eq!(names(), 1);
        Ok(())
    }

    /// A second name of the same file can be in a repository of the person.
    #[test]
    fn a_file_that_goes_back_is_still_read_only_under_all_of_its_names() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (path, other) = (dir.path().join("a"), dir.path().join("b"));
        fs::write(&path, "blob")?;
        let open = path.metadata()?.permissions();
        let mut access = open.clone();
        access.set_readonly(true);
        fs::set_permissions(&path, access)?;
        fs::hard_link(&path, &other)?;
        assert!(remove(&path, |_| bail!("It is in use.")).is_err());
        for path in [&path, &other] {
            assert!(path.metadata()?.permissions().readonly());
            assert_eq!(fs::read(path)?, b"blob");
        }
        Ok(fs::set_permissions(&path, open)?)
    }

    /// The way of the disks that cannot refuse a taken name in the rename itself.
    #[cfg(unix)]
    #[test]
    fn a_name_is_taken_before_anything_is_put_there() -> Result<()> {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir()?;
        let at = |name: &str| dir.path().join(name);
        let names = || fs::read_dir(dir.path()).unwrap().count();
        fs::write(at("file"), "Mine")?;
        fs::create_dir(at("folder"))?;
        fs::write(at("folder/a"), "a")?;
        symlink("nowhere", at("link"))?;
        fs::write(at("taken"), "")?;
        fs::create_dir(at("empty"))?;
        symlink("nowhere", at("dangling"))?;
        for from in ["file", "folder", "link"] {
            for to in ["taken", "empty", "dangling"] {
                let error = take_name(&at(from), &at(to)).unwrap_err();
                assert_eq!(error.kind(), io::ErrorKind::AlreadyExists, "{from} {to}");
            }
            take_name(&at(from), &at("new"))?;
            assert!(at(from).symlink_metadata().is_err());
            fs::rename(at("new"), at(from))?;
        }
        assert_eq!(fs::read(at("file"))?, b"Mine");
        assert_eq!(fs::read(at("folder/a"))?, b"a");
        assert_eq!(fs::read_link(at("link"))?, Path::new("nowhere"));
        // What cannot be renamed leaves no name behind.
        let inside = at("folder/inside");
        assert!(take_name(&at("folder"), &inside).is_err() && !inside.exists());
        assert_eq!(names(), 6);
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_rejected_exchange_restores_the_original_and_removes_only_our_file() -> Result<()> {
        let home = tempfile::tempdir()?;
        let path = home.path().join("notes");
        fs::write(&path, "original")?;
        let mut new = NamedTempFile::new_in(home.path())?;
        new.write_all(b"ours")?;
        let error = checked(
            new.into_temp_path(),
            &path,
            |old| {
                assert_eq!(fs::read_to_string(old)?, "original");
                bail!("file changed")
            },
            |at| fs::read(at).is_ok_and(|v| v == b"ours"),
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "file changed");
        assert_eq!(fs::read_to_string(&path)?, "original");
        assert_eq!(fs::read_dir(home.path())?.count(), 1);
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_failed_exchange_keeps_an_edit_made_during_verification() -> Result<()> {
        let home = tempfile::tempdir()?;
        let path = home.path().join("notes");
        fs::write(&path, "other program")?;
        let mut new = NamedTempFile::new_in(home.path())?;
        new.write_all(b"ours")?;
        let error = checked(
            new.into_temp_path(),
            &path,
            |old| {
                assert_eq!(fs::read_to_string(old)?, "other program");
                assert_eq!(fs::read_to_string(&path)?, "ours");
                fs::write(&path, "newer edit")?;
                bail!("file changed")
            },
            |at| fs::read(at).is_ok_and(|v| v == b"ours"),
        )
        .unwrap_err();
        assert_eq!(fs::read_to_string(&path)?, "newer edit");
        let kept = error.to_string();
        let other = kept
            .strip_prefix("What was there is now in ")
            .context("No recovery path")?;
        assert_eq!(fs::read_to_string(other)?, "other program");
        Ok(())
    }
}
