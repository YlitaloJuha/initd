//! Only remove entries created for this copy, in reverse order. Some Windows
//! shares reject recursive deletion even for an empty temporary directory.
use super::*;
use std::collections::VecDeque;

pub(super) struct Staging {
    pub(super) root: PathBuf,
    pending: VecDeque<(PathBuf, bool)>,
}

impl Staging {
    pub(super) fn new(to: &Path) -> Result<Self> {
        Ok(Self {
            root: tempfile::tempdir_in(to)?.keep(),
            pending: VecDeque::new(),
        })
    }

    pub(super) fn created(&mut self, path: &Path, directory: bool) {
        self.pending.push_back((path.to_owned(), directory));
    }

    /// The trees are published in the same order as they were staged. A
    /// name that reappears after publication belongs to somebody else.
    pub(super) fn publish(&mut self, name: &OsStr, to: &Path) -> Result<()> {
        let path = self.root.join(name);
        rename_new(&path, &to.join(name)).map_err(|e| refused(name, e))?;
        while self
            .pending
            .front()
            .is_some_and(|(next, _)| next.starts_with(&path))
        {
            self.pending.pop_front();
        }
        Ok(())
    }

    // Two different spellings can name one file on the target disk. Require a
    // vacant name in staging too, and preserve data outside the main byte stream.
    #[cfg(not(windows))]
    pub(super) fn copy_file(
        &mut self,
        path: &Path,
        target: &Path,
        source: &Metadata,
    ) -> Result<()> {
        // Read bytes and metadata through the same handle. A rename must not
        // mix one file's contents with another file's access controls.
        let mut input = File::open(path)?;
        let mut file = File::create_new(target)?;
        self.created(target, false);
        io::copy(&mut input, &mut file)?;
        file.set_modified(source.modified()?)?;
        file.set_permissions(source.permissions())?;
        replace::copy_metadata(&file, &input)?;
        // On a Mac, flush the file here and wait for the physical device once
        // for the whole batch, after every name is in its final location.
        #[cfg(target_os = "macos")]
        {
            use std::os::fd::AsRawFd;
            // SAFETY: the file stays open throughout the call.
            if unsafe { libc::fsync(file.as_raw_fd()) } != 0 {
                return Err(io::Error::last_os_error().into());
            }
        }
        #[cfg(not(target_os = "macos"))]
        file.sync_all()?;
        Ok(())
    }

    #[cfg(windows)]
    pub(super) fn copy_file(
        &mut self,
        path: &Path,
        target: &Path,
        source: &Metadata,
    ) -> Result<()> {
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
        self.created(target, false);
        File::options().write(true).open(target)?.sync_all()?;
        Ok(())
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        for (path, directory) in self.pending.iter().rev() {
            if *directory {
                let _ = fs::remove_dir(path);
            } else {
                let _ = fs::remove_file(path);
            }
        }
        let _ = fs::remove_dir(&self.root);
    }
}
