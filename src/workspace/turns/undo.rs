//! Puts files back as they were before a reply, or as the reply left them. Only a file that
//! is still exactly what is expected on disk is touched.
use super::*;
use crate::{model::normalise, workspace::replace};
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
    let copies = repos
        .iter()
        .map(|r| Copies::open(&dir.join(&r.git), &r.root));
    let copies = copies.collect::<Result<Vec<_>>>()?;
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
    let mut outcome = Outcome::default();
    let mut first = 0;
    for (repo, copies) in repos.iter_mut().zip(copies) {
        let made = repo.made.iter().map(|name| lower(name));
        let gone = chosen.is_none().then(|| made.collect());
        let mut place = Place {
            root: &repo.root,
            made: &mut repo.made,
            copies,
            unsaved,
            gone,
        };
        let count = repo.files.len();
        let files = (first..).zip(&mut repo.files);
        let mut files: Vec<_> = files.filter(|(n, _)| picked.contains(n)).collect();
        // A file that the reply moved goes back before it leaves its new place, unless that is in
        // the way. It can be where a folder was, or have the same name in another case.
        let blocked = |file: &File| {
            let at = |name: &Path| place.root.join(name).symlink_metadata();
            let name = Path::new(&file.path);
            at(name).is_ok() || above(name).any(|f| at(f).is_ok_and(|m| !m.is_dir()))
        };
        files.sort_by_cached_key(|(_, file)| match file.sides(redo) {
            (_, None) => 1,
            (None, _) if blocked(file) => 2,
            _ => 0,
        });
        let (mut removed, mut stuck) = (vec![], HashMap::new());
        for (n, file) in files {
            let (from, to) = file.sides(redo);
            let moved = from
                .as_ref()
                .is_some_and(|from| stuck.contains_key(&from.oid));
            if to.is_none() && moved {
                removed.push((n, file));
                continue;
            }
            match place.put(file, redo) {
                Ok(()) if to.is_none() => removed.push((n, file)),
                Ok(()) => outcome.done.push(n),
                Err(e) => {
                    if let Some(to) = to {
                        stuck.insert(to.oid.clone(), file.path.clone());
                    }
                    file.undone = redo;
                    outcome.left.push((n, format!("{e:#}")));
                }
            }
        }
        // It stays, or comes back, when its old place cannot be filled.
        for (n, file) in removed {
            let from = file.sides(redo).0.as_ref();
            let old = from.and_then(|from| stuck.get(&from.oid));
            if let Some(old) = old
                && (place.gone.is_some() || place.put(file, !redo).is_ok())
            {
                let why = format!("It has the content of {old}, which cannot be put back.");
                file.undone = redo;
                outcome.left.push((n, why));
            } else {
                outcome.done.push(n);
            }
        }
        first += count;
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
}

struct Place<'a> {
    root: &'a Path,
    made: &'a mut BTreeSet<PathBuf>,
    copies: Copies,
    unsaved: &'a [PathBuf],
    /// Files and folders that would be gone by now, in lower case. With this nothing is written.
    gone: Option<HashSet<String>>,
}

type Content<'a> = Option<(&'a Saved, Vec<u8>)>;

impl Place<'_> {
    fn put(&mut self, file: &File, redo: bool) -> Result<()> {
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
        let from = self.copies.content(from)?;
        let to = self.copies.content(to)?;
        #[cfg(not(unix))]
        ensure!(
            [&from, &to]
                .into_iter()
                .flatten()
                .all(|(s, _)| s.kind() != "120000"),
            "initd cannot put a link back on this system."
        );
        if !self.expected(name, &from, &to)? {
            return Ok(());
        }
        if let Some(gone) = &mut self.gone {
            if to.is_none() {
                gone.insert(lower(name));
            }
            return Ok(());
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
        let Some((saved, bytes)) = &to else {
            replace::remove(&path, same)?;
            let mut folder = name.parent();
            while let Some(name) = folder.filter(|f| self.made.contains(*f)) {
                if fs::remove_dir(self.root.join(name)).is_err() {
                    break;
                }
                self.made.remove(name);
                folder = name.parent();
            }
            return Ok(());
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
                Some(_) => replace::checked(new, &path, same)?,
            }
        }
        Ok(())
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
                ensure!(freed(name), "Its folder was replaced since.");
                // Where a link leads is not the file.
                found = Ok(None);
                break;
            }
        }
        match (found?, from, to) {
            (None, None, _) => Ok(true),
            (None, _, None) => Ok(false),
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
        ensure!(is_dir, "This folder was moved or removed.");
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
