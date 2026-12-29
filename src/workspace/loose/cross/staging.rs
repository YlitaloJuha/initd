//! Only remove entries created for this copy, in reverse order. Some Windows
//! shares reject recursive deletion even for an empty temporary directory.
use super::*;
#[cfg(windows)]
use crate::workspace::wide_path;
use std::collections::VecDeque;

#[cfg(windows)]
pub(super) fn create_directory(path: &Path, target: &Path) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::CreateDirectoryExW;
    // SAFETY: both UTF-16 paths live through the call. Use the original as
    // a template to keep alternate data streams on the directory itself.
    if unsafe {
        CreateDirectoryExW(
            wide_path(path).as_ptr(),
            wide_path(target).as_ptr(),
            std::ptr::null(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Opens the same entry on both sides. A folder can have more than one link even
/// when it has just one name. A symbolic link is opened itself, even if its
/// target is absent.
#[cfg(target_os = "macos")]
fn open_both(path: &Path, target: &Path, source: &Metadata) -> Result<(File, File)> {
    use std::os::unix::fs::OpenOptionsExt;
    let flags = if source.is_symlink() {
        libc::O_SYMLINK
    } else if source.is_dir() {
        libc::O_DIRECTORY | libc::O_NOFOLLOW
    } else {
        libc::O_NOFOLLOW
    };
    let open = |p: &Path| -> Result<File> {
        let file = File::options().read(true).custom_flags(flags).open(p)?;
        ensure!(
            file.metadata()?.file_type() == source.file_type(),
            "{} changed during the move",
            p.display()
        );
        Ok(file)
    };
    Ok((open(path)?, open(target)?))
}

/// For a folder this comes after all of its children. Returns whether the
/// original has access rules too.
#[cfg(target_os = "macos")]
pub(super) fn copy_attributes(path: &Path, target: &Path, source: &Metadata) -> Result<bool> {
    let (original, copy) = open_both(path, target, source)?;
    if source.is_dir() {
        copy.set_permissions(source.permissions())?;
        copy.set_modified(source.modified()?)?;
    }
    replace::copy_attributes(&copy, &original, libc::COPYFILE_XATTR)?;
    Ok(replace::has_rules(&original))
}

/// "Everyone may not delete this", as on the folders of a home folder, would hold
/// for our own copy too. So such rules follow once it has its place.
#[cfg(target_os = "macos")]
pub(super) fn copy_rules(entry: &mut Entry, from: &Path, to: &Path) {
    let (path, target) = (from.join(&entry.relative), to.join(&entry.relative));
    if entry.rules
        && let Ok((original, copy)) = open_both(&path, &target, &entry.source)
        && replace::copy_attributes(&copy, &original, libc::COPYFILE_ACL).is_ok()
        && let Ok(now) = unchanged(&target, &entry.copy, Check::Renamed)
    {
        entry.copy = now;
    }
}

/// Waits for the disk itself, once for all copies.
#[cfg(target_os = "macos")]
pub(super) fn flush(dir: &Path) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    let dir = File::open(dir)?;
    settle(dir.sync_all(), || {
        // SAFETY: the folder stays open throughout the call.
        match unsafe { libc::fsync(dir.as_raw_fd()) } {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    })
}

/// Network disks cannot do this for a folder. Each file has been handed over to them
/// before. A disk that tried and failed is another matter.
#[cfg(target_os = "macos")]
pub(super) fn settle(
    full: io::Result<()>,
    plain: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let cannot = |e: &io::Error| replace::unsupported(e) || e.raw_os_error() == Some(libc::ENOTTY);
    match full {
        Err(e) if cannot(&e) => match plain() {
            Err(e) if cannot(&e) => Ok(()),
            result => result,
        },
        result => result,
    }
}

/// For folders and our own copies. The attribute belongs to all names of a file,
/// and an original can have another one elsewhere.
#[cfg(windows)]
pub(super) fn writable(path: &Path) -> io::Result<()> {
    let mut access = path.symlink_metadata()?.permissions();
    if !access.readonly() {
        return Ok(());
    }
    #[expect(clippy::permissions_set_readonly_false, reason = "Windows only")]
    access.set_readonly(false);
    fs::set_permissions(path, access)
}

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
    pub(super) fn publish(&mut self, tree: &mut Tree, to: &Path) -> Result<()> {
        let name = &tree.name;
        let path = self.root.join(name);
        rename_new(&path, &to.join(name)).map_err(|e| refused(name, e))?;
        while self
            .pending
            .front()
            .is_some_and(|(next, _)| next.starts_with(&path))
        {
            self.pending.pop_front();
        }
        #[cfg(target_os = "macos")]
        {
            // Only the top-level name was renamed. Retain the identity,
            // length and modification checks when refreshing its ctime.
            let root = tree.entries.last_mut().expect("a staged tree has a root");
            let placed = to.join(name);
            root.copy = unchanged(&placed, &root.copy, Check::Renamed).with_context(|| {
                format!(
                    "Check the new copy at {}. The originals are still in place.",
                    placed.display()
                )
            })?;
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
    ) -> Result<bool> {
        // Read bytes and metadata through the same handle. A rename must not
        // mix one file's contents with another file's access controls.
        let mut input = File::open(path)?;
        let mut file = File::create_new(target)?;
        self.created(target, false);
        io::copy(&mut input, &mut file)?;
        file.set_modified(source.modified()?)?;
        file.set_permissions(source.permissions())?;
        // Another name of the same file, as Cargo and Git make them, becomes a
        // file of its own. Two disks cannot share one.
        #[cfg(target_os = "macos")]
        replace::copy_attributes(&file, &input, libc::COPYFILE_XATTR)?;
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
        #[cfg(target_os = "macos")]
        return Ok(replace::has_rules(&input));
        #[cfg(not(target_os = "macos"))]
        Ok(false)
    }

    #[cfg(windows)]
    pub(super) fn copy_file(&mut self, path: &Path, target: &Path, _: &Metadata) -> Result<bool> {
        use windows_sys::Win32::Storage::FileSystem::CopyFileW;
        // SAFETY: both UTF-16 paths live through the call. Copy alternate data
        // streams as well, and fail if the destination already exists.
        if unsafe { CopyFileW(wide_path(path).as_ptr(), wide_path(target).as_ptr(), 1) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        self.created(target, false);
        // Git keeps its objects read-only. Such a copy cannot be flushed.
        let access = target.symlink_metadata()?.permissions();
        writable(target)?;
        File::options().write(true).open(target)?.sync_all()?;
        if access.readonly() {
            fs::set_permissions(target, access)?;
        }
        Ok(false)
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        // A copy of a read-only folder has to let go of what is in it, and
        // FAT on Windows does not delete a read-only file.
        #[cfg(unix)]
        for (path, _) in self.pending.iter().filter(|(_, directory)| *directory) {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
        }
        #[cfg(windows)]
        for (path, _) in &self.pending {
            let _ = writable(path);
        }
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
