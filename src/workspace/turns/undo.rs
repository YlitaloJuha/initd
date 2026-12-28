//! Puts files back as they were before a reply, or as the reply left them. Only a file that
//! is still exactly what is expected on disk is touched.
use super::*;
use crate::{model::normalise, workspace::replace};
use anyhow::anyhow;
use std::{
    fs::File as Disk,
    io::{BufRead, BufReader, ErrorKind, Read},
    path::Component,
    process::{Child, ChildStdout, Stdio},
};

/// Positions in the list of files. Those that were left alone come with the reason.
#[derive(Default)]
pub(crate) struct Outcome {
    pub done: Vec<usize>,
    pub left: Vec<(usize, String)>,
}

/// Undoes what a reply did to files, or with `redo` takes that back. Without `chosen` files
/// this only tells what it would do.
pub(crate) fn restore(
    store: &Path,
    id: &str,
    redo: bool,
    unsaved: &[PathBuf],
    chosen: Option<&BTreeSet<usize>>,
) -> Result<Outcome> {
    let _busy = PUT_BACK.lock();
    let dir = folder(store, id)?;
    let mut repos = open(store, id)?;
    let picked = match chosen {
        Some(chosen) => chosen.clone(),
        None => {
            let files = all(&repos).enumerate();
            let files = files.filter(|(_, (_, file))| file.undone == redo);
            files.map(|(n, _)| n).collect()
        }
    };
    if chosen.is_some() {
        // Should initd end in the middle, there is a way back for every file.
        let mut n = 0..;
        for repo in &mut repos {
            repo.busy = true;
            for file in &mut repo.files {
                if !n.next().is_some_and(|n| picked.contains(&n)) {
                    continue;
                }
                file.undone = !redo;
                if file.sides(redo).1.is_some() {
                    let is_dir = |m: Metadata| m.is_dir();
                    let new = above(Path::new(&file.path))
                        .filter(|f| !repo.root.join(f).symlink_metadata().is_ok_and(is_dir));
                    repo.made.extend(new.map(Path::to_owned));
                }
            }
        }
        save(&dir, &repos)?;
    }
    let (mut places, mut files) = (vec![], vec![]);
    for repo in &mut repos {
        files.extend(repo.files.iter_mut().map(|file| (places.len(), file)));
        let made = repo.made.iter().map(|name| lower(name));
        places.push(Place {
            gone: chosen.is_none().then(|| made.collect()),
            root: &repo.root,
            made: &mut repo.made,
            copies: Copies::open(&dir.join(&repo.git), &repo.root),
            unsaved,
        });
    }
    let files = (0..).zip(files).filter(|(n, _)| picked.contains(n));
    let mut files: Vec<_> = files.map(|(n, (place, file))| (n, place, file)).collect();
    // A file that the reply moved goes back before it leaves its new place, unless that is in
    // the way. It can be where a folder was, or have the same name in another case.
    files.sort_by_cached_key(|(_, place, file)| match file.sides(redo) {
        (_, None) => 1,
        (None, _) if places[*place].taken(Path::new(&file.path)) => 2,
        _ => 0,
    });
    let mut outcome = Outcome::default();
    let (mut removed, mut stuck) = (vec![], HashMap::new());
    for (n, place, file) in files {
        match places[place].put(file, redo, &stuck) {
            Ok(true) if file.sides(redo).1.is_none() => removed.push((n, place, file)),
            Ok(_) => outcome.done.push(n),
            Err(e) => {
                if let Some(to) = file.sides(redo).1 {
                    stuck.insert(to.oid.clone(), file.path.clone());
                }
                file.undone = redo;
                outcome.left.push((n, format!("{e:#}")));
            }
        }
    }
    for (n, place, file) in removed {
        let place = &mut places[place];
        match file.stays(redo, &stuck) {
            Err(e) if place.gone.is_some() || place.put(file, !redo, &stuck).is_ok() => {
                file.undone = redo;
                outcome.left.push((n, e.to_string()));
            }
            _ => outcome.done.push(n),
        }
    }
    if chosen.is_some() {
        repos.iter_mut().for_each(|repo| repo.busy = false);
        save(&dir, &repos)?;
    }
    Ok(outcome)
}

/// The folders above a file inside its repository, from the top down.
pub(super) fn above(name: &Path) -> impl Iterator<Item = &Path> {
    let folders: Vec<_> = name.ancestors().skip(1).collect();
    folders.into_iter().rev().skip(1)
}

impl File {
    /// What is on disk now, if nobody touched it, and what it should become.
    fn sides(&self, redo: bool) -> (&Option<Saved>, &Option<Saved>) {
        match redo {
            false => (&self.after, &self.before),
            true => (&self.before, &self.after),
        }
    }

    /// Fails if this would go although its content could not be put back where it came from.
    fn stays(&self, redo: bool, stuck: &HashMap<String, String>) -> Result<()> {
        if let (Some(from), None) = self.sides(redo)
            && let Some(old) = stuck.get(&from.oid)
        {
            bail!("It has the content of {old}, which cannot be put back.");
        }
        Ok(())
    }
}

struct Place<'a> {
    root: &'a Path,
    made: &'a mut BTreeSet<PathBuf>,
    copies: Result<Copies>,
    unsaved: &'a [PathBuf],
    /// Files and folders that would be gone by now, in lower case. With this nothing is written.
    gone: Option<HashSet<String>>,
}

type Content<'a> = Option<(&'a Saved, Vec<u8>)>;

impl Place<'_> {
    /// Whether something is where this file belongs.
    fn taken(&self, name: &Path) -> bool {
        let at = |name: &Path| self.root.join(name).symlink_metadata();
        at(name).is_ok() || above(name).any(|f| at(f).is_ok_and(|m| !m.is_dir()))
    }

    /// Whether there was anything to do.
    fn put(&mut self, file: &File, redo: bool, stuck: &HashMap<String, String>) -> Result<bool> {
        if let Some(why) = &file.left {
            bail!("{why}");
        }
        ensure!(
            !file.older,
            "It was made before this reply, so it may be yours."
        );
        let name = Path::new(&file.path);
        ensure!(
            name.components().all(|c| matches!(c, Component::Normal(_))),
            "Its name is not valid here."
        );
        let path = self.root.join(name);
        // The editor has the name as it is on disk, which Git can spell in another way.
        let real = normalise(&path).ok().filter(|_| !path.is_symlink());
        ensure!(
            ![Some(&path), real.as_ref()]
                .iter()
                .flatten()
                .any(|p| self.unsaved.contains(p)),
            "It has unsaved edits in the editor."
        );
        let (from, to) = file.sides(redo);
        let copies = self.copies.as_mut().map_err(|e| anyhow!("{e:#}"))?;
        let from = copies.content(from)?;
        let to = copies.content(to)?;
        #[cfg(not(unix))]
        ensure!(
            [&from, &to]
                .into_iter()
                .flatten()
                .all(|(s, _)| s.kind() != "120000"),
            "initd cannot put a link back on this system."
        );
        if !self.expected(name, &from, &to)? {
            return Ok(false);
        }
        file.stays(redo, stuck)?;
        if let Some(gone) = &mut self.gone {
            if to.is_none() {
                gone.insert(lower(name));
            }
            return Ok(true);
        }
        // Someone may write to it in the meantime.
        let same = |at: &Path| {
            let is = match (there(at)?, &from) {
                (Some(meta), Some(from)) => holds(at, &meta, from)?,
                _ => false,
            };
            ensure!(is, "It was changed since.");
            Ok(())
        };
        let folder = path.parent().context("No folder")?;
        let Some(target @ (saved, bytes)) = &to else {
            replace::remove(&path, same)?;
            let mut folder = name.parent();
            while let Some(name) = folder.filter(|f| self.made.contains(*f)) {
                if fs::remove_dir(self.root.join(name)).is_err() {
                    break;
                }
                self.made.remove(name);
                folder = name.parent();
            }
            return Ok(true);
        };
        for name in above(name) {
            let _ = fs::create_dir(self.root.join(name));
        }
        let new = tempfile::Builder::new();
        let new = match saved.kind() {
            #[cfg(unix)]
            "120000" => {
                use std::os::unix::{ffi::OsStrExt, fs::symlink};
                let target = std::ffi::OsStr::from_bytes(bytes);
                new.make_in(folder, |at| symlink(target, at))?
                    .into_temp_path()
            }
            _ => {
                let mut new = new.tempfile_in(folder)?;
                new.write_all(bytes)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let mode = fs::Permissions::from_mode(saved.mode & 0o7777);
                    new.as_file().set_permissions(mode)?;
                }
                if from.as_ref().is_some_and(|(s, _)| s.kind() != "120000") {
                    replace::dress(new.as_file(), &path)?;
                } else {
                    new.as_file().sync_all()?;
                }
                new.into_temp_path()
            }
        };
        if self.expected(name, &from, &to)? {
            match from {
                None => replace::create(new, &path)?,
                Some(_) => replace::checked(new, &path, same, |at| {
                    at.symlink_metadata()
                        .is_ok_and(|meta| holds(at, &meta, target).unwrap_or(false))
                })?,
            }
        }
        Ok(true)
    }

    /// Whether the file is there exactly as `from`. It can also be as wanted already.
    fn expected(&self, name: &Path, from: &Content, to: &Content) -> Result<bool> {
        let gone = self.gone.as_ref();
        let freed = |name: &Path| gone.is_some_and(|gone| gone.contains(&lower(name)));
        let path = self.root.join(name);
        let mut found = there(&path);
        for name in above(name) {
            let Some(meta) = there(&self.root.join(name))? else {
                break;
            };
            if !meta.is_dir() {
                let fine = to.is_none() || freed(name);
                ensure!(fine, "Its folder was replaced since.");
                // Where a link leads is not the file.
                found = Ok(None);
                break;
            }
        }
        match (found?, from, to) {
            (None, None, _) => Ok(true),
            (None, _, None) => Ok(false),
            (Some(meta), _, None) if meta.is_dir() => Ok(false),
            (None, ..) => bail!("It was deleted since."),
            (Some(meta), Some(from), _) if holds(&path, &meta, from)? => {
                ensure!(
                    to.is_none() || !meta.is_file() || replace::links(&Disk::open(&path)?)? == 1,
                    "It has several hard links."
                );
                Ok(true)
            }
            (Some(meta), _, Some(to)) if holds(&path, &meta, to)? => Ok(false),
            (Some(_), None, _) if freed(name) => Ok(true),
            (Some(_), None, _) => bail!("Another file has its name now."),
            _ => bail!("It was changed since."),
        }
    }
}

fn lower(name: &Path) -> String {
    name.to_string_lossy().to_lowercase()
}

fn there(path: &Path) -> Result<Option<Metadata>> {
    match path.symlink_metadata() {
        Ok(meta) => Ok(Some(meta)),
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn holds(path: &Path, meta: &Metadata, (saved, bytes): &(&Saved, Vec<u8>)) -> Result<bool> {
    if meta.is_symlink() {
        let target = fs::read_link(path)?;
        return Ok(saved.kind() == "120000" && target.as_os_str().as_encoded_bytes() == bytes);
    }
    Ok(mode(meta) == saved.mode && meta.len() == bytes.len() as u64 && fs::read(path)? == *bytes)
}

/// The kept contents, by object ID.
struct Copies(Child, BufReader<ChildStdout>);
impl Copies {
    fn open(dir: &Path, work: &Path) -> Result<Self> {
        // Not a link either, because that leads out of the folder.
        let is_dir = work.symlink_metadata().is_ok_and(|meta| meta.is_dir());
        ensure!(is_dir, "Its folder was moved or removed.");
        let mut cmd = command(dir, work, "before")?;
        cmd.args(["cat-file", "--batch"]);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut git = cmd.spawn()?;
        let out = BufReader::new(git.stdout.take().context("No output")?);
        Ok(Self(git, out))
    }
    fn content<'a>(&mut self, saved: &'a Option<Saved>) -> Result<Content<'a>> {
        let Some(saved) = saved else { return Ok(None) };
        let input = self.0.stdin.as_mut().context("No input")?;
        writeln!(input, "{}", saved.oid)?;
        let mut head = String::new();
        self.1.read_line(&mut head)?;
        let size = head.trim().strip_prefix(&format!("{} blob ", saved.oid));
        let size: usize = size.context("initd's copy of it is damaged.")?.parse()?;
        let mut bytes = vec![0; size + 1];
        self.1.read_exact(&mut bytes)?;
        bytes.pop();
        Ok(Some((saved, bytes)))
    }
}
impl Drop for Copies {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        let _ = self.0.wait();
    }
}
