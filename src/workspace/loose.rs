//! The folder of a chat that was started without one. It is kept with the data of initd, so that
//! its files outlast a restart, until the person gives them a place of their own.
use crate::model::normalise;
use anyhow::{Context, Result, bail, ensure};
use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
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
    let names = fs::read_dir(from)?
        .map(|entry| Ok(entry?.file_name()))
        .collect::<io::Result<Vec<OsString>>>()?;
    if let Some(name) = names
        .iter()
        .find(|name| fs::symlink_metadata(to.join(name)).is_ok())
    {
        bail!(
            "{} is already in that folder. Nothing was moved.",
            name.to_string_lossy()
        );
    }
    for (n, name) in names.iter().enumerate() {
        if let Err(e) = shift(&from.join(name), &to.join(name)) {
            for name in names[..n].iter().rev() {
                shift(&to.join(name), &from.join(name)).with_context(|| {
                    format!("{} is in {} now", name.to_string_lossy(), to.display())
                })?;
            }
            return Err(e).with_context(|| {
                format!(
                    "{} could not be moved. Nothing was moved",
                    name.to_string_lossy()
                )
            });
        }
    }
    discard(from);
    Ok(())
}

fn shift(from: &Path, to: &Path) -> Result<()> {
    match fs::rename(from, to) {
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => across(from, to),
        result => Ok(result?),
    }
}

/// To another disk. What is there already counts only once all of it is.
fn across(from: &Path, to: &Path) -> Result<()> {
    if let Err(e) = copy(from, to) {
        remove(to);
        return Err(e);
    }
    remove(from);
    Ok(())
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
        fs::copy(from, to)?;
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
        let to = home.path().join("copy");
        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt, symlink};
            fs::set_permissions(dir.join("src/app.py"), fs::Permissions::from_mode(0o755))?;
            symlink("app.py", dir.join("src/link"))?;
        }
        across(&dir.join("src"), &to)?;
        assert!(!dir.join("src").exists());
        assert_eq!(fs::read_to_string(to.join("app.py"))?, "print()");
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            assert_eq!(fs::read_link(to.join("link"))?, Path::new("app.py"));
            assert_eq!(fs::metadata(to.join("app.py"))?.mode() & 0o777, 0o755);
            // One file that cannot be read keeps the original and leaves no copy.
            let locked = to.join("locked");
            fs::write(&locked, "x")?;
            fs::set_permissions(&locked, fs::Permissions::from_mode(0o000))?;
            let again = home.path().join("again");
            if fs::read(&locked).is_err() {
                assert!(across(&to, &again).is_err());
                assert!(to.join("app.py").is_file() && !again.exists());
            }
        }
        Ok(())
    }
}
