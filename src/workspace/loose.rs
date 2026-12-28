//! The folder of a chat that was started without one. It is kept with the data of initd, so that
//! its files outlast a restart, until the person gives them a place of their own.
use crate::model::normalise;
use anyhow::{Context, Result, anyhow, bail, ensure};
use std::{
    ffi::{OsStr, OsString},
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

const PARENT: &str = "initd-scratch";
/// What the agents and the file list call it.
const NAME: &str = "temporary";

pub(crate) fn is(dir: &Path) -> bool {
    let above = dir.ancestors().nth(2).and_then(Path::file_name);
    dir.file_name().is_some_and(|name| name == NAME) && above.is_some_and(|name| name == PARENT)
}

pub(crate) fn create(profile: &Path) -> Result<PathBuf> {
    let id = uuid::Uuid::new_v4().simple().to_string();
    let dir = profile.join(PARENT).join(&id[..12]).join(NAME);
    fs::create_dir_all(&dir).context("Could not create a temporary folder")?;
    normalise(&dir)
}

/// Removes it if there is nothing in it.
pub(crate) fn discard(dir: &Path) {
    if is(dir)
        && fs::remove_dir(dir).is_ok()
        && let Some(own) = dir.parent()
    {
        let _ = fs::remove_dir(own);
    }
}

/// Moves everything into `to`, which exists. Nothing there is replaced, and if anything cannot
/// be moved, all of it is back where it was.
pub(crate) fn keep(from: &Path, to: &Path) -> Result<()> {
    ensure!(is(from), "Not a temporary folder");
    ensure!(
        !to.starts_with(from) && !from.starts_with(to),
        "Choose a folder outside of the temporary one."
    );
    let mut moved: Vec<OsString> = vec![];
    // Something may still write there, so look again until nothing is left.
    for _ in 0..5 {
        let names = names(from)?;
        if names.is_empty() {
            break;
        }
        for name in &names {
            let result = match rename_new(&from.join(name), &to.join(name)) {
                Err(e) if e.kind() == io::ErrorKind::CrossesDevices && moved.is_empty() => {
                    across(from, to, &names)?;
                    discard(from);
                    return Ok(());
                }
                result => result.map_err(|e| refused(name, e)),
            };
            if let Err(e) = result {
                back(&moved, to, from)?;
                return Err(e);
            }
            moved.push(name.clone());
        }
    }
    discard(from);
    Ok(())
}

fn names(dir: &Path) -> Result<Vec<OsString>> {
    let names = fs::read_dir(dir)?.map(|entry| Ok(entry?.file_name()));
    Ok(names.collect::<io::Result<_>>()?)
}

fn refused(name: &OsStr, e: io::Error) -> anyhow::Error {
    let name = name.to_string_lossy();
    if e.kind() == io::ErrorKind::AlreadyExists {
        anyhow!("{name} is already in that folder. Nothing was moved.")
    } else {
        anyhow!(e).context(format!("{name} could not be moved. Nothing was moved"))
    }
}

fn back(names: &[OsString], from: &Path, to: &Path) -> Result<()> {
    for name in names.iter().rev() {
        rename_new(&from.join(name), &to.join(name)).with_context(|| {
            let name = name.to_string_lossy();
            format!(
                "Not everything could be moved. {name} is in {}",
                from.display()
            )
        })?;
    }
    Ok(())
}

/// To another disk. Everything is copied into a folder of its own there first, so that a copy
/// that fails touches nothing else, and the originals go only once all of it has its place.
fn across(from: &Path, to: &Path, names: &[OsString]) -> Result<()> {
    let before = stamps(from)?;
    let id = uuid::Uuid::new_v4().simple().to_string();
    let copies = to.join(format!(".initd-{}", &id[..12]));
    fs::create_dir(&copies)?;
    let place = || {
        for name in names {
            let error = || {
                let name = name.to_string_lossy();
                format!("{name} could not be copied. Nothing was moved")
            };
            copy(&from.join(name), &copies.join(name)).with_context(error)?;
        }
        for (n, name) in names.iter().enumerate() {
            if let Err(e) = rename_new(&copies.join(name), &to.join(name)) {
                back(&names[..n], to, &copies)?;
                return Err(refused(name, e));
            }
        }
        // A program that nobody knows of may have written there meanwhile.
        if !stamps(from).is_ok_and(|now| now == before) {
            back(names, to, &copies)?;
            bail!("Something still writes in the temporary folder. Nothing was moved.");
        }
        Ok(())
    };
    let placed = place();
    // Only copies are left in it, if anything.
    let _ = fs::remove_dir_all(&copies);
    placed?;
    // Once for all of it, before the originals go.
    #[cfg(target_os = "macos")]
    let _ = fs::File::open(to).and_then(|dir| dir.sync_all());
    for name in names {
        remove(&from.join(name));
    }
    Ok(())
}

/// Renames only if there is nothing with the new name yet, in one step where the system can.
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let [a, b] = [from, to].map(|path| CString::new(path.as_os_str().as_bytes()));
        let (a, b) = (a?, b?);
        // SAFETY: Both are strings that end with a zero and outlive the call.
        if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_EXCL) } == 0 {
            return Ok(());
        }
        let e = io::Error::last_os_error();
        // Some disks from elsewhere cannot do this.
        if !matches!(e.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL)) {
            return Err(e);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
        let wide =
            |path: &Path| -> Vec<u16> { path.as_os_str().encode_wide().chain([0]).collect() };
        let (a, b) = (wide(from), wide(to));
        // Without a flag it neither replaces nor copies to another disk.
        // SAFETY: Both are strings that end with a zero and outlive the call.
        if unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), 0) } != 0 {
            return Ok(());
        }
        Err(io::Error::last_os_error())
    }
    #[cfg(not(windows))]
    {
        if fs::symlink_metadata(to).is_ok() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        fs::rename(from, to)
    }
}

/// Every file with its size and the time of its last change.
fn stamps(dir: &Path) -> Result<Vec<(PathBuf, u64, SystemTime)>> {
    let all = walkdir::WalkDir::new(dir).sort_by_file_name().into_iter();
    all.map(|entry| {
        let entry = entry?;
        let meta = entry.metadata()?;
        Ok((entry.into_path(), meta.len(), meta.modified()?))
    })
    .collect()
}

/// Hands the file to the disk. On a Mac, waiting for the disk itself takes far longer, so that
/// is done once at the end.
fn flush(file: &fs::File) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: The file is open for the whole call.
        match unsafe { libc::fsync(file.as_raw_fd()) } {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    }
    #[cfg(not(target_os = "macos"))]
    file.sync_all()
}

fn remove(path: &Path) {
    let _ = match fs::symlink_metadata(path) {
        Ok(kind) if kind.is_dir() => fs::remove_dir_all(path),
        _ => fs::remove_file(path),
    };
}

fn copy(from: &Path, to: &Path) -> Result<()> {
    let kind = fs::symlink_metadata(from)?;
    if kind.is_symlink() {
        #[cfg(unix)]
        std::os::unix::fs::symlink(fs::read_link(from)?, to)?;
        #[cfg(not(unix))]
        bail!("{} is a link to another place", from.display());
    } else if kind.is_dir() {
        fs::create_dir(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy(&entry.path(), &to.join(entry.file_name()))?;
        }
        fs::set_permissions(to, kind.permissions())?;
    } else {
        ensure!(kind.is_file(), "{} is not a file", from.display());
        let mut copy = fs::File::create_new(to)?;
        io::copy(&mut fs::File::open(from)?, &mut copy)?;
        copy.set_modified(kind.modified()?)?;
        flush(&copy)?;
        fs::set_permissions(to, kind.permissions())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(profile: &Path) -> Result<PathBuf> {
        let dir = create(profile)?;
        fs::create_dir(dir.join("src"))?;
        fs::write(dir.join("src/app.py"), "print()")?;
        fs::write(dir.join("notes.md"), "Notes")?;
        Ok(dir)
    }

    #[test]
    fn everything_moves_or_nothing_does() -> Result<()> {
        let home = tempfile::tempdir()?;
        let dir = filled(home.path())?;
        assert!(is(&dir) && !is(home.path()) && !is(&dir.join("src")));
        let to = normalise(home.path())?.join("shop");
        fs::create_dir(&to)?;
        fs::write(to.join("notes.md"), "Mine")?;
        let error = keep(&dir, &to).unwrap_err().to_string();
        assert!(error.starts_with("notes.md is already"), "{error}");
        assert_eq!(fs::read_to_string(to.join("notes.md"))?, "Mine");
        assert!(dir.join("src/app.py").is_file() && !to.join("src").exists());
        assert!(keep(&dir, &dir.join("src")).is_err());
        assert!(keep(&to, home.path()).is_err(), "only a temporary folder");

        fs::rename(to.join("notes.md"), to.join("own.md"))?;
        keep(&dir, &to)?;
        assert_eq!(fs::read_to_string(to.join("src/app.py"))?, "print()");
        assert_eq!(fs::read_to_string(to.join("notes.md"))?, "Notes");
        assert_eq!(fs::read_to_string(to.join("own.md"))?, "Mine");
        assert!(!dir.parent().unwrap().exists());
        Ok(())
    }

    #[test]
    fn a_folder_with_files_is_never_discarded() -> Result<()> {
        let home = tempfile::tempdir()?;
        let dir = filled(home.path())?;
        discard(&dir);
        assert!(dir.join("notes.md").is_file());
        let empty = create(home.path())?;
        discard(&empty);
        assert!(!empty.parent().unwrap().exists());
        Ok(())
    }

    #[test]
    fn to_another_disk_the_copy_is_complete_before_the_original_goes() -> Result<()> {
        let home = tempfile::tempdir()?;
        let dir = filled(home.path())?;
        let to = home.path().join("disk");
        fs::create_dir(&to)?;
        fs::create_dir(to.join("src"))?;
        fs::write(to.join("src/theirs"), "Mine")?;
        // It came after the choice. What is there stays, and so do the originals.
        let all = names(&dir)?;
        let error = across(&dir, &to, &all).unwrap_err().to_string();
        assert!(error.contains("src is already"), "{error}");
        assert_eq!(fs::read_to_string(to.join("src/theirs"))?, "Mine");
        assert_eq!(names(&to)?, ["src"]);
        assert!(dir.join("src/app.py").is_file() && dir.join("notes.md").is_file());

        fs::remove_dir_all(to.join("src"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt, symlink};
            fs::set_permissions(dir.join("src/app.py"), fs::Permissions::from_mode(0o755))?;
            symlink("app.py", dir.join("src/link"))?;
        }
        across(&dir, &to, &all)?;
        assert!(names(&dir)?.is_empty() && names(&to)?.len() == 2);
        assert_eq!(fs::read_to_string(to.join("src/app.py"))?, "print()");
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            assert_eq!(fs::read_link(to.join("src/link"))?, Path::new("app.py"));
            assert_eq!(fs::metadata(to.join("src/app.py"))?.mode() & 0o777, 0o755);
            // One file that cannot be read keeps the originals and leaves no copy.
            let dir = filled(home.path())?;
            let locked = dir.join("src/locked");
            fs::write(&locked, "x")?;
            fs::set_permissions(&locked, fs::Permissions::from_mode(0o000))?;
            let other = home.path().join("other");
            fs::create_dir(&other)?;
            if fs::read(&locked).is_err() {
                assert!(across(&dir, &other, &names(&dir)?).is_err());
                assert!(dir.join("notes.md").is_file() && names(&other)?.is_empty());
            }
        }
        Ok(())
    }

    #[test]
    fn a_name_that_is_taken_is_never_replaced() -> Result<()> {
        let home = tempfile::tempdir()?;
        let (a, b) = (home.path().join("a"), home.path().join("b"));
        fs::write(&a, "a")?;
        fs::write(&b, "b")?;
        let error = rename_new(&a, &b).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&b)?, "b");
        assert!(copy(&a, &b).is_err());
        assert_eq!(fs::read_to_string(&b)?, "b");
        fs::remove_file(&b)?;
        rename_new(&a, &b)?;
        assert_eq!(fs::read_to_string(&b)?, "a");
        Ok(())
    }

    #[test]
    fn what_is_written_during_a_copy_is_not_lost() -> Result<()> {
        let home = tempfile::tempdir()?;
        let dir = filled(home.path())?;
        fs::create_dir(dir.join("big"))?;
        for n in 0..400 {
            fs::write(dir.join(format!("big/{n}")), "x")?;
        }
        let to = home.path().join("disk");
        fs::create_dir(&to)?;
        let all = names(&dir)?;
        let (from, target) = (dir.clone(), to.clone());
        let writer = std::thread::spawn(move || {
            let copied = || {
                let mut inner = fs::read_dir(&target).into_iter().flatten().flatten();
                inner.any(|e| e.path().join("notes.md").exists() && e.path().join("big/1").exists())
            };
            while !copied() {
                std::hint::spin_loop();
            }
            fs::write(from.join("notes.md"), "Newer").unwrap();
            fs::write(from.join("late.txt"), "late").unwrap();
        });
        let moved = across(&dir, &to, &all);
        writer.join().unwrap();
        let place = if moved.is_ok() { &to } else { &dir };
        assert_eq!(fs::read_to_string(place.join("notes.md"))?, "Newer");
        assert!(place.join("late.txt").exists());
        Ok(())
    }

    #[test]
    fn many_small_files_move_quickly() -> Result<()> {
        let home = tempfile::tempdir()?;
        let dir = filled(home.path())?;
        fs::create_dir(dir.join("node_modules"))?;
        for n in 0..600 {
            fs::write(dir.join(format!("node_modules/{n}")), "x".repeat(2000))?;
        }
        let to = home.path().join("disk");
        fs::create_dir(&to)?;
        let t = std::time::Instant::now();
        across(&dir, &to, &names(&dir)?)?;
        // Waiting for the disk after every file took over ten times as long.
        assert!(t.elapsed().as_secs() < 8, "{:?}", t.elapsed());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_second_look_leaves_no_copies() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir()?;
        let dir = filled(home.path())?;
        fs::create_dir(dir.join("big"))?;
        for n in 0..400 {
            fs::write(dir.join(format!("big/{n}")), "x")?;
        }
        let to = home.path().join("disk");
        fs::create_dir(&to)?;
        let all = names(&dir)?;
        let (from, target) = (dir.clone(), to.clone());
        let writer = std::thread::spawn(move || {
            let copied = || {
                let mut inner = fs::read_dir(&target).into_iter().flatten().flatten();
                inner.any(|e| {
                    let p = e.path();
                    p.join("notes.md").exists()
                        && p.join("src/app.py").exists()
                        && p.join("big/1").exists()
                })
            };
            while !copied() {
                std::hint::spin_loop();
            }
            fs::set_permissions(from.join("src"), fs::Permissions::from_mode(0o000)).unwrap();
        });
        let error = across(&dir, &to, &all).unwrap_err();
        writer.join().unwrap();
        fs::set_permissions(dir.join("src"), fs::Permissions::from_mode(0o755))?;
        assert!(
            names(&to)?.is_empty(),
            "left behind: {:?} ({error:#})",
            names(&to)?
        );
        assert!(dir.join("src/app.py").is_file() && dir.join("notes.md").is_file());
        Ok(())
    }
}
