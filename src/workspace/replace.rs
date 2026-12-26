//! Replace a regular file without silently breaking aliases or dropping metadata.
use anyhow::{Context, Error, Result, ensure};
use std::{
    fs::{self, File},
    io::ErrorKind,
    path::Path,
};
use tempfile::{NamedTempFile, PathPersistError, TempPath};

pub(crate) fn existing(tmp: NamedTempFile, path: &Path) -> Result<()> {
    dress(tmp.as_file(), path)?;
    place(tmp.into_temp_path(), path)
}

/// Gives a new file what else belongs to the one that it will replace.
pub(crate) fn dress(tmp: &File, path: &Path) -> Result<()> {
    let source = File::open(path)?;
    ensure!(
        links(&source)? == 1,
        "This file has multiple hard links. Copy your edits to a new file to avoid separating the linked copies."
    );
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: both descriptors remain open and only metadata is copied.
        if unsafe {
            libc::fcopyfile(
                source.as_raw_fd(),
                tmp.as_raw_fd(),
                std::ptr::null_mut(),
                libc::COPYFILE_ACL | libc::COPYFILE_XATTR,
            )
        } != 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    tmp.sync_all()?;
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

/// Replaces a file or link unless `check` fails. On a Mac it looks at what was there when
/// nobody can put anything else in its place any more.
pub(crate) fn checked(
    new: TempPath,
    path: &Path,
    check: impl Fn(&Path) -> Result<()>,
) -> Result<()> {
    // Some disks cannot do this.
    #[cfg(target_os = "macos")]
    if swap(&new, path) {
        return match check(&new) {
            Err(e) if !swap(&new, path) => Err(back(new, path, e)),
            result => result,
        };
    }
    check(path)?;
    place(new, path)
}

/// Puts a file or link where there is none.
pub(crate) fn create(new: TempPath, path: &Path) -> Result<(), PathPersistError> {
    let Err(failed) = new.persist_noclobber(path) else {
        return Ok(());
    };
    // ExFAT and some network disks cannot do that in one step.
    let kind = path.symlink_metadata().map_err(|e| e.kind());
    match failed.error.kind() {
        ErrorKind::AlreadyExists => Err(failed),
        _ if kind.is_err_and(|kind| kind == ErrorKind::NotFound) => failed.path.persist(path),
        _ => Err(failed),
    }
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
    match failed.path.keep() {
        Ok(kept) => reason.context(format!("What was there is now in {}", kept.display())),
        Err(e) => e.into(),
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
        std::io::Write::write_all(&mut new, b"Old")?;
        assert!(create(new.into_temp_path(), &path).is_err());
        assert_eq!(fs::read(&path)?, b"New");
        remove(&path, |_| Ok(()))?;
        assert_eq!(names(), 1);
        Ok(())
    }
}
