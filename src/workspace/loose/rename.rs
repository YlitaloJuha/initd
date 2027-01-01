//! Publish a file, folder or link without replacing an existing entry.
#[cfg(unix)]
use crate::workspace::replace;
use std::{io, path::Path};

/// Reserve the destination in the rename itself, for files and directories alike.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(in crate::workspace) fn exclusive(from: &Path, to: &Path) -> io::Result<()> {
    match only(from, to) {
        Err(e) if replace::unsupported(&e) => replace::take_name(from, to),
        result => result,
    }
}

/// Nothing but a rename, which some disks cannot do like this.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(in crate::workspace) fn only(from: &Path, to: &Path) -> io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let old = CString::new(from.as_os_str().as_bytes())?;
    let new = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: both paths are NUL-terminated and live through the call.
    let result = unsafe {
        #[cfg(target_os = "macos")]
        {
            libc::renamex_np(old.as_ptr(), new.as_ptr(), libc::RENAME_EXCL)
        }
        #[cfg(target_os = "linux")]
        {
            libc::renameat2(
                libc::AT_FDCWD,
                old.as_ptr(),
                libc::AT_FDCWD,
                new.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        }
    };
    if result == 0 {
        return Ok(());
    }
    Err(io::Error::last_os_error())
}

#[cfg(windows)]
pub(in crate::workspace) fn only(from: &Path, to: &Path) -> io::Result<()> {
    use crate::workspace::wide_path;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    // SAFETY: both buffers live through the call. Zero flags forbid replacement
    // and leave cross-volume copies to our staging code.
    if unsafe { MoveFileExW(wide_path(from).as_ptr(), wide_path(to).as_ptr(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(in crate::workspace) use only as exclusive;

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub(in crate::workspace) fn only(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}
