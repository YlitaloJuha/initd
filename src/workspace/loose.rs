//! The folder of a chat that was started without one. It is kept with the data of initd, so that
//! its files outlast a restart, until the person gives them a place of their own.
use crate::model::normalise;
use anyhow::{Context, Result, anyhow, ensure};
use std::{
    ffi::{OsStr, OsString},
    fs, io,
    path::{Path, PathBuf},
};

const PARENT: &str = "initd-scratch";
/// What the agents and the file list call it.
const NAME: &str = "temporary";

mod cross;
mod rename;
use rename::exclusive as rename_new;

const ID_LEN: usize = 12;

pub(crate) fn is(dir: &Path) -> bool {
    let Some(own) = dir.parent() else {
        return false;
    };
    let id = own.file_name().and_then(|id| id.to_str());
    dir.file_name().is_some_and(|name| name == NAME)
        && own
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|name| name == PARENT)
        && id.is_some_and(|id| {
            id.len() == ID_LEN && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
}

pub(crate) fn check_profile(profile: &Path, dir: &Path) -> Result<()> {
    let base = normalise(profile)?.join(PARENT);
    ensure!(
        is(dir) && dir.ancestors().nth(2) == Some(base.as_path()),
        "This temporary folder does not belong to this profile."
    );
    Ok(())
}

/// A stored path may have been replaced by a link. Only recreate missing
/// directories below the current profile, checking each parent first.
pub(crate) fn prepare(profile: &Path, dir: &Path) -> Result<()> {
    check_profile(profile, dir)?;
    let own = dir.parent().context("Missing temporary folder")?;
    for part in [own.parent().context("Missing scratch root")?, own, dir] {
        if !part.try_exists()? {
            fs::create_dir(part)?;
        }
        ensure!(
            part.symlink_metadata()?.is_dir() && normalise(part)? == part,
            "The temporary folder has been moved or replaced."
        );
    }
    Ok(())
}

pub(crate) fn create(profile: &Path) -> Result<PathBuf> {
    let id = uuid::Uuid::new_v4().simple().to_string();
    let dir = normalise(profile)?
        .join(PARENT)
        .join(&id[..ID_LEN])
        .join(NAME);
    ensure!(!dir.try_exists()?, "Temporary folder is already in use.");
    prepare(profile, &dir).context("Could not create a temporary folder")?;
    Ok(dir)
}

/// Removes it if there is nothing in it.
pub(crate) fn discard(dir: &Path) {
    if is(dir)
        && normalise(dir).is_ok_and(|at| at == dir)
        && fs::remove_dir(dir).is_ok()
        && let Some(own) = dir.parent()
    {
        let _ = fs::remove_dir(own);
    }
}

/// Move only into vacant names. Use the same rule during rollback in case
/// another writer has taken a name in the meantime.
pub(crate) fn keep(from: &Path, to: &Path) -> Result<()> {
    ensure!(
        is(from) && normalise(from)? == from,
        "The temporary folder has been moved or replaced."
    );
    ensure!(
        normalise(to)? == to && to.is_dir(),
        "The destination has changed."
    );
    ensure!(
        !to.starts_with(from) && !from.starts_with(to),
        "Choose a folder outside of the temporary one."
    );

    let mut moved = Vec::new();
    if let Err(error) = move_entries(from, to, &mut moved) {
        back(&moved, to, from)?;
        return Err(error);
    }
    if let Some(own) = from.parent() {
        let _ = fs::remove_dir(own);
    }
    Ok(())
}

fn move_entries(from: &Path, to: &Path, moved: &mut Vec<OsString>) -> Result<()> {
    // Writers may still have the folder open. Retry briefly, then fail visibly
    // and put the files back if we cannot remove the empty folder.
    for _ in 0..5 {
        let names = names(from)?;
        if names.is_empty() {
            break;
        }
        for name in &names {
            match rename_new(&from.join(name), &to.join(name)) {
                Err(e) if e.kind() == io::ErrorKind::CrossesDevices && moved.is_empty() => {
                    cross::across(from, to, &names)?;
                    return fs::remove_dir(from).with_context(|| format!(
                        "The copies are in {}. The temporary folder changed and is still in {}.",
                        to.display(), from.display()
                    ));
                }
                Err(e) => return Err(refused(name, e)),
                Ok(()) => moved.push(name.clone()),
            }
        }
    }
    fs::remove_dir(from).context("The temporary folder changed during the move.")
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

#[cfg(test)]
mod tests {
    use super::*;
    use cross::across;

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
            use std::os::unix::fs::MetadataExt;
            assert_eq!(fs::read_link(to.join("src/link"))?, Path::new("app.py"));
            assert_eq!(fs::metadata(to.join("src/app.py"))?.mode() & 0o777, 0o755);
            // A socket is never a plain file, even for an administrator.
            let dir = filled(home.path())?;
            let socket = home.path().join("socket");
            let _socket = std::os::unix::net::UnixListener::bind(&socket)?;
            fs::rename(socket, dir.join("socket"))?;
            let other = home.path().join("other");
            fs::create_dir(&other)?;
            assert!(across(&dir, &other, &names(&dir)?).is_err());
            assert!(dir.join("notes.md").is_file() && names(&other)?.is_empty());
        }
        Ok(())
    }

    #[test]
    #[ignore = "Set INITD_TEST_VOLUME to a writable directory on a second volume"]
    fn keep_files_on_a_second_volume() -> Result<()> {
        let home = tempfile::tempdir()?;
        let dir = filled(home.path())?;
        let volume = std::env::var_os("INITD_TEST_VOLUME").context("Missing INITD_TEST_VOLUME")?;
        let dest = tempfile::tempdir_in(volume)?;
        let to = normalise(dest.path())?;
        let error = rename_new(&dir.join("notes.md"), &to.join("probe")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::CrossesDevices, "{error}");

        fs::write(to.join("notes.md"), "Mine")?;
        assert!(keep(&dir, &to).is_err());
        assert_eq!(names(&to)?, ["notes.md"]);
        assert_eq!(fs::read_to_string(to.join("notes.md"))?, "Mine");
        assert_eq!(fs::read_to_string(dir.join("notes.md"))?, "Notes");
        assert_eq!(fs::read_to_string(dir.join("src/app.py"))?, "print()");

        fs::rename(to.join("notes.md"), to.join("own.md"))?;
        fs::create_dir(dir.join(".empty"))?;
        #[cfg(unix)]
        std::os::unix::fs::symlink("app.py", dir.join("src/link"))?;
        keep(&dir, &to)?;
        assert!(!dir.parent().unwrap().exists());
        assert_eq!(names(&to)?.len(), 4);
        assert!(to.join(".empty").is_dir());
        assert_eq!(fs::read_to_string(to.join("own.md"))?, "Mine");
        assert_eq!(fs::read_to_string(to.join("notes.md"))?, "Notes");
        assert_eq!(fs::read_to_string(to.join("src/app.py"))?, "print()");
        #[cfg(unix)]
        assert_eq!(fs::read_link(to.join("src/link"))?, Path::new("app.py"));
        // A Windows share can reject TempDir's recursive removal.
        #[cfg(windows)]
        {
            for file in ["own.md", "notes.md", "src/app.py"] {
                fs::remove_file(to.join(file))?;
            }
            fs::remove_dir(to.join("src"))?;
            fs::remove_dir(to.join(".empty"))?;
            // Some shares accept CopyFileW but silently drop named streams.
            // Either keep the stream or report the problem before publication.
            for name in ["notes.md:initd-test", "src:initd-test"] {
                let dir = filled(home.path())?;
                fs::write(dir.join(name), "extra")?;
                match keep(&dir, &to) {
                    Ok(()) => {
                        assert_eq!(
                            fs::read_to_string(to.join(name)).context("missing stream")?,
                            "extra"
                        );
                        fs::remove_file(to.join("notes.md"))?;
                        fs::remove_file(to.join("src/app.py"))?;
                        fs::remove_dir(to.join("src"))?;
                    }
                    Err(error) => {
                        assert!(format!("{error:#}").contains("stream"), "{error:#}");
                        assert_eq!(fs::read_to_string(dir.join(name))?, "extra");
                        assert_eq!(fs::read_to_string(dir.join("notes.md"))?, "Notes");
                        assert_eq!(fs::read_to_string(dir.join("src/app.py"))?, "print()");
                        assert!(names(&to)?.is_empty());
                    }
                }
            }
            fs::remove_dir(dest.keep())?;
        }
        Ok(())
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn a_cross_volume_move_keeps_attached_file_data() -> Result<()> {
        let home = tempfile::tempdir()?;
        let dir = filled(home.path())?;
        let to = tempfile::tempdir()?;
        #[cfg(target_os = "macos")]
        let attr = |root: &Path, args: &[&str]| {
            std::process::Command::new("/usr/bin/xattr")
                .args(args)
                .arg(root.join("notes.md"))
                .output()
        };
        #[cfg(target_os = "macos")]
        assert!(
            attr(&dir, &["-w", "dev.initd.test", "extra"])?
                .status
                .success()
        );
        #[cfg(windows)]
        {
            fs::write(dir.join("notes.md:initd-test"), "extra")?;
            fs::write(dir.join("src:initd-test"), "folder")?;
        }
        across(&dir, to.path(), &names(&dir)?)?;
        assert_eq!(fs::read_to_string(to.path().join("notes.md"))?, "Notes");
        #[cfg(target_os = "macos")]
        assert_eq!(
            attr(to.path(), &["-p", "dev.initd.test"])?.stdout,
            b"extra\n"
        );
        #[cfg(windows)]
        {
            assert_eq!(
                fs::read_to_string(to.path().join("notes.md:initd-test"))?,
                "extra"
            );
            assert_eq!(
                fs::read_to_string(to.path().join("src:initd-test"))
                    .context("The folder lost its alternate data stream")?,
                "folder"
            );
        }
        Ok(())
    }

    #[test]
    fn a_cross_volume_move_does_not_break_hard_links() -> Result<()> {
        let home = tempfile::tempdir()?;
        let dir = filled(home.path())?;
        let to = tempfile::tempdir()?;
        let alias = home.path().join("copy");
        fs::hard_link(dir.join("notes.md"), &alias)?;
        assert!(across(&dir, to.path(), &names(&dir)?).is_err());
        assert!(names(to.path())?.is_empty());
        fs::write(&alias, "updated")?;
        assert_eq!(fs::read_to_string(dir.join("notes.md"))?, "updated");
        assert_eq!(fs::read_to_string(dir.join("src/app.py"))?, "print()");
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_move_keeps_attributes_on_folders_and_links_without_following_them() -> Result<()> {
        use std::{os::unix::fs::symlink, process::Command, time::SystemTime};

        let home = tempfile::tempdir()?;
        let dir = filled(home.path())?;
        let to = tempfile::tempdir()?;
        symlink("missing", dir.join("src/link"))?;
        let items = [("src", "folder"), ("src/link", "link")];
        for (name, value) in items {
            let result = Command::new("/usr/bin/xattr")
                .args(["-sw", "dev.initd.test", value])
                .arg(dir.join(name))
                .output()?;
            assert!(result.status.success(), "{result:?}");
        }
        fs::File::open(dir.join("src"))?.set_modified(SystemTime::UNIX_EPOCH)?;
        across(&dir, to.path(), &names(&dir)?)?;
        for (name, value) in items {
            let result = Command::new("/usr/bin/xattr")
                .args(["-sp", "dev.initd.test"])
                .arg(to.path().join(name))
                .output()?;
            assert!(result.status.success(), "{name} {result:?}");
            assert_eq!(result.stdout, format!("{value}\n").as_bytes());
        }
        assert_eq!(
            fs::metadata(to.path().join("src"))?.modified()?,
            SystemTime::UNIX_EPOCH
        );
        assert_eq!(
            fs::read_link(to.path().join("src/link"))?,
            Path::new("missing")
        );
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
        fs::remove_file(&b)?;
        rename_new(&a, &b)?;
        assert_eq!(fs::read_to_string(&b)?, "a");
        Ok(())
    }
    #[test]
    fn another_profiles_folder_cannot_be_recreated_here() -> Result<()> {
        let home = tempfile::tempdir()?;
        let other = tempfile::tempdir()?;
        let dir = create(other.path())?;
        discard(&dir);
        assert!(prepare(home.path(), &dir).is_err());
        assert!(!dir.exists());
        prepare(other.path(), &dir)?;
        assert!(dir.is_dir());
        Ok(())
    }

    #[test]
    fn a_project_with_similar_folder_names_is_not_scratch_space() -> Result<()> {
        let home = tempfile::tempdir()?;
        let project = normalise(home.path())?
            .join(PARENT)
            .join("release")
            .join(NAME);
        fs::create_dir_all(&project)?;
        discard(&project);
        assert!(project.is_dir());
        assert!(!is(&project));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_link_substituted_for_the_temporary_folder_is_not_followed() -> Result<()> {
        let home = tempfile::tempdir()?;
        let dir = create(home.path())?;
        let root = normalise(home.path())?;
        let other = root.join("other");
        let to = root.join("project");
        fs::create_dir(&other)?;
        fs::write(other.join("notes"), "mine")?;
        fs::create_dir(&to)?;
        fs::remove_dir(&dir)?;
        std::os::unix::fs::symlink(&other, &dir)?;
        let result = keep(&dir, &to);
        assert_eq!(fs::read_to_string(other.join("notes"))?, "mine");
        assert!(result.is_err() && !to.join("notes").exists());
        Ok(())
    }

    fn move_batch() -> Result<std::time::Duration> {
        let home = tempfile::tempdir()?;
        let dir = filled(home.path())?;
        fs::create_dir(dir.join("node_modules"))?;
        let body = |n| format!("{n:04}{}", "x".repeat(1996));
        for n in 0..600 {
            fs::write(dir.join(format!("node_modules/{n}")), body(n))?;
        }
        let to = home.path().join("disk");
        fs::create_dir(&to)?;
        let t = std::time::Instant::now();
        across(&dir, &to, &names(&dir)?)?;
        let elapsed = t.elapsed();
        assert!(names(&dir)?.is_empty());
        assert_eq!(names(&to.join("node_modules"))?.len(), 600);
        for n in 0..600 {
            assert_eq!(
                fs::read_to_string(to.join(format!("node_modules/{n}")))?,
                body(n)
            );
        }
        assert_eq!(fs::read_to_string(to.join("src/app.py"))?, "print()");
        assert_eq!(fs::read_to_string(to.join("notes.md"))?, "Notes");
        Ok(elapsed)
    }

    #[test]
    fn every_small_file_keeps_its_own_contents() -> Result<()> {
        move_batch()?;
        Ok(())
    }

    // Both desktop jobs run this separately. Hundreds of other writes in the
    // parallel test suite can hide a regression in the number of disk flushes.
    #[test]
    #[ignore = "timed on its own after the regular tests"]
    fn many_small_files_move_quickly() -> Result<()> {
        let elapsed = move_batch()?;
        eprintln!("Moved 600 small files in {elapsed:?}");
        assert!(elapsed < std::time::Duration::from_secs(8), "{elapsed:?}");
        Ok(())
    }
}
