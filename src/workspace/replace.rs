//! Replace a regular file without silently breaking aliases or dropping metadata.
use anyhow::{Context, Error, Result, ensure};
use std::{
    fs::{self, File},
    io::Read,
    path::Path,
};
use tempfile::{PathPersistError, TempPath};

pub(super) fn require_single_link(source: &File) -> Result<()> {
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
    copy_metadata(tmp, path)?;
    tmp.sync_all()?;
    Ok(())
}

pub(super) fn copy_metadata(_tmp: &File, path: &Path) -> Result<()> {
    let source = File::open(path)?;
    require_single_link(&source)?;
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: both descriptors remain open and only metadata is copied.
        if unsafe {
            libc::fcopyfile(
                source.as_raw_fd(),
                _tmp.as_raw_fd(),
                std::ptr::null_mut(),
                libc::COPYFILE_ACL | libc::COPYFILE_XATTR,
            )
        } != 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Ok(())
}

fn place(new: TempPath, path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
        let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        // SAFETY: both UTF-16 buffers live through the call. Require the system to
        // merge streams and access controls, treating merge errors as failures.
        if unsafe {
            ReplaceFileW(
                wide(path).as_ptr(),
                wide(&new).as_ptr(),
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
    // If the disk cannot enforce this, leave the original in place. A check
    // followed by an overwriting rename could remove someone else's new file.
    new.persist_noclobber(path)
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
    if let Err(e) = check(&aside) {
        return Err(back(aside, path, e));
    }
    Ok(aside.close()?)
}

/// Returns a file to its place. When something else is there by now it stays beside it.
fn back(aside: TempPath, path: &Path, reason: Error) -> Error {
    let Err(failed) = create(aside, path) else {
        return reason;
    };
    let mut kept = failed.path;
    kept.disable_cleanup(true);
    reason.context(format!("What was there is now in {}", kept.display()))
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
