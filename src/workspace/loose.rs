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
pub(super) use rename::{exclusive as rename_new, only as rename_only};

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

/// The names that are still in the temporary folder after a copy to another disk.
/// Nothing if initd could not look.
pub(crate) type Left = Option<Vec<OsString>>;

/// Move only into vacant names. Use the same rule during rollback in case
/// another writer has taken a name in the meantime.
pub(crate) fn keep(from: &Path, to: &Path) -> Result<Left> {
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
    let left = match move_entries(from, to, &mut moved) {
        Ok(left) => left,
        Err(error) => {
            back(&moved, to, from)?;
            return Err(error);
        }
    };
    if let Some(own) = from.parent() {
        let _ = fs::remove_dir(own);
    }
    Ok(left)
}

fn move_entries(from: &Path, to: &Path, moved: &mut Vec<OsString>) -> Result<Left> {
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
                    // Everything has its place by now, whatever stays behind.
                    return Ok(match remove_empty(from) {
                        Ok(()) => Some(vec![]),
                        Err(_) => left(from),
                    });
                }
                Err(e) => return Err(refused(name, e)),
                Ok(()) => moved.push(name.clone()),
            }
        }
    }
    remove_empty(from).context("The temporary folder changed during the move.")?;
    Ok(Some(vec![]))
}

/// Windows keeps a folder as long as a program works in it, and the CLI may need a moment to end.
fn remove_empty(dir: &Path) -> io::Result<()> {
    const SHARING_VIOLATION: i32 = 32;
    let end = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        match fs::remove_dir(dir) {
            Err(e)
                if cfg!(windows)
                    && e.raw_os_error() == Some(SHARING_VIOLATION)
                    && std::time::Instant::now() < end =>
            {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            result => return result,
        }
    }
}

fn left(from: &Path) -> Left {
    match names(from) {
        Ok(names) => Some(names),
        Err(e) => {
            let e = e.downcast_ref().map(io::Error::kind);
            (e == Some(io::ErrorKind::NotFound)).then(Vec::new)
        }
    }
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
mod tests;
