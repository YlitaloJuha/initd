//! Windows may report success when the destination cannot hold named data
//! streams. Check the bytes on the side we will keep before giving up a name.
use super::same_bytes;
use crate::workspace::wide_path;
use anyhow::{Context, Result, ensure};
use std::{
    ffi::OsString,
    io,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::{ERROR_HANDLE_EOF, ERROR_INVALID_PARAMETER, HANDLE, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{
        FindClose, FindFirstStreamW, FindNextStreamW, FindStreamInfoStandard,
        WIN32_FIND_STREAM_DATA,
    },
};

struct Streams(HANDLE);

impl Drop for Streams {
    fn drop(&mut self) {
        // SAFETY: this owns the successful search and closes it exactly once.
        unsafe { FindClose(self.0) };
    }
}

/// Accepts the ways in which the system says that there is nothing more.
fn end(codes: &[u32]) -> io::Result<()> {
    let error = io::Error::last_os_error();
    let code = error.raw_os_error().map(|code| code as u32);
    if code.is_some_and(|code| codes.contains(&code)) {
        Ok(())
    } else {
        Err(error)
    }
}

pub(super) fn check(source: &Path, target: &Path) -> Result<()> {
    compare(source, target).with_context(|| {
        format!(
            "Could not preserve the data streams of {}",
            source.display()
        )
    })
}

fn compare(source: &Path, target: &Path) -> Result<()> {
    let path = wide_path(source);
    let mut data = WIN32_FIND_STREAM_DATA::default();
    // SAFETY: path is terminated and data is writable for the requested level.
    let handle = unsafe {
        FindFirstStreamW(
            path.as_ptr(),
            FindStreamInfoStandard,
            std::ptr::from_mut(&mut data).cast(),
            0,
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        // A directory without any streams reaches EOF immediately. ExFAT and
        // FAT have no streams at all, and there this is an invalid request.
        return Ok(end(&[ERROR_HANDLE_EOF, ERROR_INVALID_PARAMETER])?);
    }
    let streams = Streams(handle);
    loop {
        let n = data
            .cStreamName
            .iter()
            .position(|&c| c == 0)
            .context("Incomplete stream name")?;
        let name = OsString::from_wide(&data.cStreamName[..n]);
        // The normal file contents are compared separately.
        if name != "::$DATA" {
            let at = |file: &Path| {
                let mut path = file.as_os_str().to_owned();
                path.push(&name);
                PathBuf::from(path)
            };
            ensure!(same_bytes(&at(source), &at(target))?, "Changed data stream");
        }
        // SAFETY: the search is still open and uses the same output layout.
        if unsafe { FindNextStreamW(streams.0, std::ptr::from_mut(&mut data).cast()) } == 0 {
            return Ok(end(&[ERROR_HANDLE_EOF])?);
        }
    }
}
