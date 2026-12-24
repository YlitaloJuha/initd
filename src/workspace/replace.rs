//! Replace a regular file without silently breaking aliases or dropping metadata.
use anyhow::{Result, ensure};
use std::{fs::File, path::Path};
use tempfile::NamedTempFile;

pub(crate) fn existing(tmp: NamedTempFile, path: &Path) -> Result<()> {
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
                tmp.as_file().as_raw_fd(),
                std::ptr::null_mut(),
                libc::COPYFILE_ACL | libc::COPYFILE_XATTR,
            )
        } != 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    tmp.as_file().sync_all()?;
    drop(source);
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
        let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        let replacement = tmp.into_temp_path();
        // SAFETY: both UTF-16 buffers live through the call. Require the system to
        // merge streams and access controls, treating merge errors as failures.
        if unsafe {
            ReplaceFileW(
                wide(path).as_ptr(),
                wide(&replacement).as_ptr(),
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
    tmp.persist(path)?;
    Ok(())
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
