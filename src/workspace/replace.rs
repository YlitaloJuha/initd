//! Replace a regular file without silently breaking aliases or dropping metadata.
use anyhow::{Context, Error, Result, ensure};
use std::{
    fs::{self, File},
    io::{self, Read},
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

/// Whether two files have the same bytes. One can end sooner than its size said.
pub(super) fn same_bytes(one: &Path, two: &Path) -> io::Result<bool> {
    let (mut one, mut two) = (File::open(one)?, File::open(two)?);
    Ok(begins(&mut two, &mut one)? && two.read(&mut [0])? == 0)
}

/// Whether the first file begins with everything that the second one has.
fn begins(file: &mut File, with: &mut File) -> io::Result<bool> {
    let (mut a, mut b) = ([0; 32 * 1024], [0; 32 * 1024]);
    loop {
        let n = with.read(&mut a)?;
        if n == 0 {
            return Ok(true);
        }
        match file.read_exact(&mut b[..n]) {
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(false),
            result => result?,
        }
        if a[..n] != b[..n] {
            return Ok(false);
        }
    }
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

/// Access rules beyond the mode, which few files have. From sys/acl.h, which the
/// libc crate leaves out.
#[cfg(target_os = "macos")]
struct Rules(*mut std::ffi::c_void);

#[cfg(target_os = "macos")]
mod acl {
    use std::ffi::{c_char, c_int, c_void};
    pub(super) const EXTENDED: c_int = 0x100;
    unsafe extern "C" {
        pub(super) fn acl_get_fd_np(fd: c_int, kind: c_int) -> *mut c_void;
        pub(super) fn acl_set_fd_np(fd: c_int, rules: *mut c_void, kind: c_int) -> c_int;
        pub(super) fn acl_to_text(rules: *mut c_void, len: *mut isize) -> *mut c_char;
        pub(super) fn acl_free(rules: *mut c_void) -> c_int;
    }
}

#[cfg(target_os = "macos")]
impl Drop for Rules {
    fn drop(&mut self) {
        // SAFETY: this owns what the system returned and frees it once.
        unsafe { acl::acl_free(self.0) };
    }
}

#[cfg(target_os = "macos")]
impl Rules {
    fn of(file: &File) -> io::Result<Option<Self>> {
        use std::os::fd::AsRawFd;
        // SAFETY: the descriptor stays open throughout the call.
        let rules = unsafe { acl::acl_get_fd_np(file.as_raw_fd(), acl::EXTENDED) };
        if !rules.is_null() {
            return Ok(Some(Self(rules)));
        }
        match io::Error::last_os_error() {
            e if e.kind() == io::ErrorKind::NotFound || unsupported(&e) => Ok(None),
            e => Err(e),
        }
    }

    fn text(&self) -> io::Result<Vec<u8>> {
        // SAFETY: the rules are ours, and the text is copied before it is freed.
        unsafe {
            let text = acl::acl_to_text(self.0, std::ptr::null_mut());
            if text.is_null() {
                return Err(io::Error::last_os_error());
            }
            let copy = std::ffi::CStr::from_ptr(text).to_bytes().to_vec();
            acl::acl_free(text.cast());
            Ok(copy)
        }
    }
}

/// Whether there are access rules to copy. What cannot be read may be some.
#[cfg(target_os = "macos")]
pub(super) fn has_rules(source: &File) -> bool {
    !matches!(Rules::of(source), Ok(None))
}

/// Gives a file exactly these rules. `fcopyfile` would not tell if the disk has none.
#[cfg(target_os = "macos")]
pub(super) fn copy_rules(copy: &File, source: &File) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    let Some(rules) = Rules::of(source)? else {
        return Ok(());
    };
    // SAFETY: the descriptor stays open, and the rules are ours.
    if unsafe { acl::acl_set_fd_np(copy.as_raw_fd(), rules.0, acl::EXTENDED) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let now = Rules::of(copy)?.map(|now| now.text()).transpose()?;
    if now != Some(rules.text()?) {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok(())
}

/// Waits for the disk itself.
#[cfg(unix)]
pub(super) fn flush(file: &File) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    settle(file.sync_all(), || {
        // SAFETY: the file stays open throughout the call.
        match unsafe { libc::fsync(file.as_raw_fd()) } {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    })
}

/// Network disks cannot do this for a folder. Each file has been handed over to them
/// before. A disk that tried and failed is another matter.
#[cfg(unix)]
pub(super) fn settle(
    full: io::Result<()>,
    plain: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let cannot = |e: &io::Error| unsupported(e) || e.raw_os_error() == Some(libc::ENOTTY);
    match full {
        Err(e) if cannot(&e) => match plain() {
            Err(e) if cannot(&e) => Ok(()),
            result => result,
        },
        result => result,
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

/// For disks without such a rename. Another program can be at the new name as soon as
/// it exists, so a file never takes the place of another one here: it gets a second name,
/// or its contents go into a file that only we can have created.
#[cfg(unix)]
pub(super) fn take_name(from: &Path, to: &Path) -> io::Result<()> {
    if from.symlink_metadata()?.is_dir() {
        // The system never puts a folder over a file, a link or a folder with something in
        // it. An empty one of our own first would be a place for others to put files in.
        return rename_vacant(from, to);
    }
    match fs::hard_link(from, to) {
        Ok(()) => leave_name(from, to),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(e),
        // FAT has no second names, and each system has its own error for that.
        Err(_) => copy_name(from, to),
    }
}

/// Only for what cannot replace the work of others: a folder, or a file of our own.
#[cfg(unix)]
fn rename_vacant(from: &Path, to: &Path) -> io::Result<()> {
    match to.symlink_metadata() {
        Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::rename(from, to),
        Err(e) => Err(e),
    }
}

/// Removes the old one of two names, or else the new one again.
#[cfg(unix)]
fn leave_name(from: &Path, to: &Path) -> io::Result<()> {
    fs::remove_file(from).inspect_err(|_| {
        if same_file(from, to).unwrap_or(false) {
            let _ = fs::remove_file(to);
        }
    })
}

#[cfg(unix)]
fn copy_name(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, symlink};
    let source = from.symlink_metadata()?;
    let moved = if source.is_symlink() {
        let target = fs::read_link(from)?;
        symlink(&target, to)?;
        dress_link(from, to, &source).and_then(|()| {
            remove_own(from, |aside| {
                let same = fs::read_link(aside)? == target && fs::read_link(to)? == target;
                ensure!(same, io::Error::from(io::ErrorKind::AlreadyExists));
                Ok(())
            })
        })
    } else {
        // What we write goes to the end, so it cannot be over what somebody else wrote.
        let mut options = File::options();
        let options = options.read(true).append(true).mode(0o600);
        fill(&options.create_new(true).open(to)?, from, to, &source)
    };
    moved.map_err(|error| {
        // Take back only what is a part of ours and nothing else.
        let part = |at: &Path| -> Result<()> {
            let ours = if source.is_symlink() {
                fs::read_link(from)? == fs::read_link(at)?
            } else {
                at.symlink_metadata()?.is_file()
                    && begins(&mut File::open(from)?, &mut File::open(at)?)?
            };
            ensure!(ours, "Someone else has used this name.");
            Ok(())
        };
        if part(to).is_ok() {
            let _ = remove_own(to, part);
        }
        let kind = error.downcast_ref().map(io::Error::kind);
        io::Error::new(kind.unwrap_or(io::ErrorKind::Other), format!("{error:#}"))
    })
}

#[cfg(unix)]
fn same_file(one: &Path, two: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let (one, two) = (one.symlink_metadata()?, two.symlink_metadata()?);
    Ok((one.dev(), one.ino()) == (two.dev(), two.ino()))
}

/// Whether the file that we created is still the one at this name.
#[cfg(unix)]
fn stands(file: &File, to: &Path) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    let (made, there) = (file.metadata()?, to.symlink_metadata()?);
    ensure!(
        (made.dev(), made.ino()) == (there.dev(), there.ino()),
        io::Error::from(io::ErrorKind::AlreadyExists)
    );
    Ok(())
}

/// Moves a file into the one that was just created at the new name.
#[cfg(unix)]
fn fill(mut file: &File, from: &Path, to: &Path, source: &fs::Metadata) -> Result<()> {
    stands(file, to)?;
    ensure!(
        file.metadata()?.len() == 0,
        io::Error::from(io::ErrorKind::AlreadyExists)
    );
    let mut input = File::open(from)?;
    io::copy(&mut input, &mut file)?;
    file.set_modified(source.modified()?)?;
    file.set_permissions(source.permissions())?;
    #[cfg(target_os = "macos")]
    {
        copy_attributes(file, &input, libc::COPYFILE_XATTR)?;
        copy_rules(file, &input)?;
    }
    flush(file)?;
    leave(file, from, to)
}

/// The old one goes only when the new one still has the same contents and nothing else.
#[cfg(unix)]
fn leave(file: &File, from: &Path, to: &Path) -> Result<()> {
    remove_own(from, |aside| {
        ensure!(
            same_bytes(aside, to)?,
            io::Error::from(io::ErrorKind::AlreadyExists)
        );
        stands(file, to)
    })
}

/// Opens a link itself and not what it leads to.
#[cfg(target_os = "macos")]
pub(super) fn open_link(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    (File::options().read(true))
        .custom_flags(libc::O_SYMLINK)
        .open(path)
}

#[cfg(unix)]
fn dress_link(_from: &Path, _to: &Path, _source: &fs::Metadata) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        let (original, copy) = (open_link(_from)?, open_link(_to)?);
        copy.set_modified(_source.modified()?)?;
        copy_attributes(&copy, &original, libc::COPYFILE_XATTR)?;
    }
    Ok(())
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
    take(path, check, back)
}

/// The same for a name that we made ourselves or are about to leave. It goes back even if
/// the disk cannot refuse a taken name.
#[cfg(unix)]
fn remove_own(path: &Path, check: impl Fn(&Path) -> Result<()>) -> Result<()> {
    take(path, check, |aside, path, reason| {
        returned(rename_vacant(&aside, path), aside, reason)
    })
}

fn take(
    path: &Path,
    check: impl Fn(&Path) -> Result<()>,
    back: impl Fn(TempPath, &Path, Error) -> Error,
) -> Result<()> {
    let folder = path.parent().context("No folder")?;
    let temp = tempfile::Builder::new().make_in(folder, |at| fs::rename(path, at))?;
    let aside = temp.into_temp_path();
    // It may be locked or in use. Then it has to keep its own name.
    let gone = check(&aside).and_then(|()| Ok(fs::remove_file(&aside)?));
    gone.map_err(|e| back(aside, path, e))
}

/// Returns a file to its place. When something else is there by now it stays beside it, and
/// also if the disk could only copy it: a program may have it open and go on writing.
fn back(aside: TempPath, path: &Path, reason: Error) -> Error {
    // On Windows `persist` would make a read-only file writable, under all of its names.
    let result = super::loose::rename_only(&aside, path);
    #[cfg(unix)]
    let result = match result {
        Err(e) if unsupported(&e) => {
            fs::hard_link(&aside, path).and_then(|()| leave_name(&aside, path))
        }
        result => result,
    };
    returned(result, aside, reason)
}

fn returned(result: io::Result<()>, mut aside: TempPath, reason: Error) -> Error {
    aside.disable_cleanup(true);
    match result {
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

    /// FAT has no second names for a file either, so the contents go into a new one.
    #[cfg(unix)]
    #[test]
    fn a_name_can_be_taken_with_a_copy_that_loses_nothing() -> Result<()> {
        use std::os::unix::fs::{PermissionsExt, symlink};
        use std::time::{Duration, SystemTime};
        let dir = tempfile::tempdir()?;
        let at = |name: &str| dir.path().join(name);
        let names = || fs::read_dir(dir.path()).unwrap().count();
        let when = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let body = "text".repeat(20_000);
        fs::write(at("file"), &body)?;
        #[cfg(target_os = "macos")]
        for args in [
            &["/usr/bin/xattr", "-w", "dev.initd.test", "extra"][..],
            &["/bin/chmod", "+a", "everyone deny execute"],
        ] {
            let mut command = std::process::Command::new(args[0]);
            assert!(command.args(&args[1..]).arg(at("file")).status()?.success());
        }
        fs::set_permissions(at("file"), fs::Permissions::from_mode(0o440))?;
        File::open(at("file"))?.set_modified(when)?;
        fs::write(at("none"), "")?;
        symlink("nowhere", at("link"))?;
        fs::write(at("taken"), "")?;
        symlink("nowhere", at("dangling"))?;
        for from in ["file", "none", "link"] {
            for to in ["taken", "dangling"] {
                let error = copy_name(&at(from), &at(to)).unwrap_err();
                assert_eq!(error.kind(), io::ErrorKind::AlreadyExists, "{from} {to}");
            }
            copy_name(&at(from), &at("new"))?;
            assert!(at(from).symlink_metadata().is_err());
            fs::rename(at("new"), at(from))?;
        }
        assert_eq!(fs::read_to_string(at("file"))?, body);
        assert_eq!(fs::read_link(at("link"))?, Path::new("nowhere"));
        let meta = at("file").metadata()?;
        assert_eq!(meta.permissions().mode() & 0o777, 0o440);
        assert_eq!(meta.modified()?, when);
        #[cfg(target_os = "macos")]
        {
            let shown = std::process::Command::new("/bin/ls")
                .args(["-le@"])
                .arg(at("file"))
                .output()?;
            let shown = String::from_utf8(shown.stdout)?;
            assert!(shown.contains("deny execute") && shown.contains("dev.initd.test"));
        }
        assert_eq!(names(), 5);

        // What cannot leave its old name does not stay under a new one either.
        if fs::File::create("/probe-initd").is_err() {
            fs::create_dir(at("shut"))?;
            fs::write(at("shut/a"), "a")?;
            fs::set_permissions(at("shut"), fs::Permissions::from_mode(0o555))?;
            assert!(copy_name(&at("shut/a"), &at("new")).is_err());
            assert!(!at("new").exists() && at("shut/a").exists());
            fs::set_permissions(at("shut"), fs::Permissions::from_mode(0o755))?;
        }
        Ok(())
    }

    /// Others see the new name before our contents are there.
    #[cfg(unix)]
    #[test]
    fn what_others_do_with_a_name_that_we_just_took_stays() -> Result<()> {
        for replaced in [false, true] {
            let dir = tempfile::tempdir()?;
            let at = |name: &str| dir.path().join(name);
            fs::write(at("from"), "ours")?;
            let mut options = File::options();
            let options = options.read(true).append(true).create_new(true);
            let file = options.open(at("to"))?;
            let other = at(if replaced { "saved" } else { "to" });
            fs::write(&other, "theirs")?;
            if replaced {
                fs::rename(&other, at("to"))?;
            }
            let source = at("from").symlink_metadata()?;
            let error = fill(&file, &at("from"), &at("to"), &source).unwrap_err();
            let error = error.downcast_ref::<io::Error>().unwrap();
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(fs::read(at("to"))?, b"theirs");
            assert_eq!(fs::read(at("from"))?, b"ours");
            assert_eq!(fs::read_dir(dir.path())?.count(), 2);
        }
        Ok(())
    }

    /// The same while our contents are on their way, or just after that.
    #[cfg(unix)]
    #[test]
    fn what_others_add_to_a_copy_keeps_the_file_it_came_from() -> Result<()> {
        for text in ["ours and theirs", "theirs", ""] {
            let dir = tempfile::tempdir()?;
            let at = |name: &str| dir.path().join(name);
            fs::write(at("from"), "ours")?;
            fs::write(at("to"), "ours")?;
            let file = File::open(at("to"))?;
            fs::write(at("to"), text)?;
            let error = leave(&file, &at("from"), &at("to")).unwrap_err();
            let error = error.downcast_ref::<io::Error>().unwrap();
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(fs::read_to_string(at("to"))?, text);
            assert_eq!(fs::read(at("from"))?, b"ours");
            assert_eq!(fs::read_dir(dir.path())?.count(), 2);
            fs::write(at("to"), "ours")?;
            leave(&file, &at("from"), &at("to"))?;
            assert!(!at("from").exists());
        }
        Ok(())
    }

    /// Two programs that take the same name at the same time, many times over.
    #[cfg(unix)]
    #[test]
    fn a_program_that_saves_at_the_same_moment_loses_nothing() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let at = |name: &str| dir.path().join(name);
        let ours = "ours".repeat(10_000);
        let mut won = 0;
        for n in 0..40 {
            fs::write(at("from"), &ours)?;
            fs::write(at("saved"), "theirs")?;
            let done = std::thread::scope(|scope| {
                let save = scope.spawn(|| {
                    // Right when the name shows up, or a little later.
                    while at("to").symlink_metadata().is_err() {}
                    (0..n * 25).for_each(|_| std::hint::spin_loop());
                    fs::rename(at("saved"), at("to")).unwrap();
                });
                let done = copy_name(&at("from"), &at("to"));
                save.join().unwrap();
                done
            });
            // Theirs came last in any case. Ours is still there unless it had its place.
            assert_eq!(fs::read(at("to"))?, b"theirs", "{n} {done:?}");
            if done.is_err() {
                assert_eq!(fs::read_to_string(at("from"))?, ours, "{n}");
                won += 1;
            }
            fs::remove_file(at("to"))?;
        }
        eprintln!("They were faster {won} times.");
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
