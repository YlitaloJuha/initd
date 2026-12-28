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

mod rename;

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
    let mut moved = 0;
    let result = names
        .iter()
        .try_for_each(|name| {
            shift(&from.join(name), &to.join(name))
                .with_context(|| format!("Could not move {}", name.to_string_lossy()))?;
            moved += 1;
            Ok(())
        })
        .and_then(|()| {
            // Files added during the move must not be left in a forgotten folder.
            fs::remove_dir(from).context("The temporary folder changed during the move.")
        });
    if let Err(error) = result {
        for name in names[..moved].iter().rev() {
            shift(&to.join(name), &from.join(name)).with_context(|| {
                format!(
                    "{error:#}. {} is in {} now",
                    name.to_string_lossy(),
                    to.display()
                )
            })?;
        }
        return Err(error);
    }
    if let Some(own) = from.parent() {
        let _ = fs::remove_dir(own);
    }
    Ok(())
}

fn shift(from: &Path, to: &Path) -> Result<()> {
    match rename::exclusive(from, to) {
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => across(from, to),
        result => Ok(result?),
    }
}

/// A failed copy can clean up only its private staging directory. Publish
/// the whole entry before removing any originals on the other disk.
fn across(from: &Path, to: &Path) -> Result<()> {
    let staging = tempfile::tempdir_in(to.parent().context("No destination folder")?)?;
    let staged = staging.path().join("item");
    let mut originals = Vec::new();
    copy(from, &staged, &mut originals)?;
    rename::exclusive(&staged, to)?;
    remove_copied(originals).with_context(|| {
        format!(
            "A copy is in {}. Check the original in {}.",
            to.display(),
            from.display()
        )
    })
}

// Children precede their parents. Never recursively remove a source
// directory, as it can contain files added after we listed it.
fn remove_copied(originals: Vec<(PathBuf, fs::Metadata)>) -> Result<()> {
    for (path, old) in originals {
        let now = path.symlink_metadata()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            ensure!(
                (old.dev(), old.ino()) == (now.dev(), now.ino()),
                "{} was replaced during the move.",
                path.display()
            );
        }
        if old.is_dir() {
            fs::remove_dir(&path)?;
        } else {
            ensure!(
                old.file_type() == now.file_type()
                    && old.len() == now.len()
                    && old.modified()? == now.modified()?,
                "{} changed during the move.",
                path.display()
            );
            fs::remove_file(&path)?;
        }
    }
    Ok(())
}

fn copy(from: &Path, to: &Path, originals: &mut Vec<(PathBuf, fs::Metadata)>) -> Result<()> {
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
            copy(&entry.path(), &to.join(entry.file_name()), originals)?;
        }
        fs::set_permissions(to, kind.permissions())?;
    } else {
        ensure!(kind.is_file(), "{} is not a file", from.display());
        // Two spellings may refer to a single file on the destination disk.
        fs::File::create_new(to)?;
        fs::copy(from, to)?;
    }
    originals.push((from.to_owned(), kind));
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

    #[test]
    fn a_late_file_or_edit_is_not_deleted_after_a_cross_disk_copy() -> Result<()> {
        let home = tempfile::tempdir()?;
        for edit in [false, true] {
            let dir = filled(home.path())?;
            let dest = home.path().join(if edit { "first" } else { "second" });
            let mut originals = Vec::new();
            copy(&dir, &dest, &mut originals)?;
            let changed = dir.join(if edit { "src/app.py" } else { "src/late" });
            fs::write(&changed, "keep this edit")?;
            assert!(remove_copied(originals).is_err());
            assert_eq!(fs::read_to_string(&changed)?, "keep this edit");
            assert_eq!(fs::read_to_string(dest.join("src/app.py"))?, "print()");
        }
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

    #[test]
    fn a_file_created_after_the_move_preflight_survives() -> Result<()> {
        let home = tempfile::tempdir()?;
        let source = home.path().join("source");
        let later = home.path().join("target");
        fs::write(&source, "in the chat")?;
        fs::write(&later, "mine")?;
        let result = shift(&source, &later);
        assert_eq!(fs::read_to_string(&later)?, "mine");
        assert_eq!(fs::read_to_string(&source)?, "in the chat");
        assert!(result.is_err());
        Ok(())
    }

    #[test]
    fn a_failed_copy_does_not_remove_an_existing_directory() -> Result<()> {
        let home = tempfile::tempdir()?;
        let source = home.path().join("source");
        let later = home.path().join("target");
        fs::create_dir(&source)?;
        fs::create_dir(&later)?;
        fs::write(later.join("file"), "mine")?;
        assert!(across(&source, &later).is_err());
        assert_eq!(fs::read_to_string(later.join("file"))?, "mine");
        Ok(())
    }
}
