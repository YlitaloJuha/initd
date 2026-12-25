//! The numbers and files behind a chat's session info. Everything here only reads, and it can
//! take a while, so it runs in the background.
use super::*;
use std::{
    collections::HashSet,
    io::Read,
    time::{Duration, Instant, SystemTime},
};

/// Untracked files are read to count their lines, up to this many and this much of them.
const NEW_FILES: usize = 500;
const NEW_BYTES: u64 = 16 * 1024 * 1024;
const REPOS: usize = 16;
/// How many replies and files to go through, the newest first.
const REPLIES: usize = 300;
const FILES: usize = 100;
/// A slow disk or a long chat must not hold up the next look for long.
const PATIENCE: Duration = Duration::from_secs(20);

pub(crate) struct Glance {
    pub repos: Vec<Repo>,
    pub files: Vec<File>,
    /// Repositories that are no longer where they were.
    pub gone: Vec<PathBuf>,
}

pub(crate) struct Repo {
    pub root: PathBuf,
    pub branch: String,
    pub worktree: bool,
    /// Status and path of each changed file.
    pub changes: Vec<(String, String)>,
    /// Lines added and removed since the last commit, when they could all be counted.
    pub lines: Option<(usize, usize)>,
}

pub(crate) struct File {
    pub path: PathBuf,
    /// Its name says that it usually holds keys or passwords.
    pub keys: bool,
}

/// What one reply names: its files, and the ID of what it changed on disk.
pub(crate) type Reply = (Vec<PathBuf>, Option<String>);

pub(crate) fn look(
    repos: Vec<PathBuf>,
    replies: Vec<Reply>,
    folders: &[PathBuf],
    media: &Path,
    store: &Path,
) -> Glance {
    let began = Instant::now();
    let on_time = |_: &PathBuf| began.elapsed() < PATIENCE;
    let (repos, gone): (Vec<_>, _) = repos
        .into_iter()
        .partition(|root| root.join(".git").exists());
    let repos = repos.into_iter().take(REPOS).take_while(on_time);
    Glance {
        repos: repos.filter_map(|root| repo(root).ok()).collect(),
        files: files(replies, folders, media, store),
        gone,
    }
}

fn repo(root: PathBuf) -> Result<Repo> {
    let (branch, _, tree) = status(&root)?;
    let changes = tree.list();
    let lines = match changes.is_empty() {
        true => Some((0, 0)),
        false => lines(&root, &changes).ok(),
    };
    // A submodule has a file here too, but no `commondir` where that leads.
    let link = fs::read_to_string(root.join(".git")).unwrap_or_default();
    let link = link.strip_prefix("gitdir:").map(str::trim);
    let worktree = link.is_some_and(|dir| root.join(dir).join("commondir").exists());
    Ok(Repo {
        root,
        branch,
        worktree,
        changes,
        lines,
    })
}

fn lines(root: &Path, changes: &[(String, String)]) -> Result<(usize, usize)> {
    let base = patch::base(root)?;
    let args = [
        "diff",
        "--numstat",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
        &base,
        "--",
    ];
    let bytes = process::output(git(root)?.args(args), 12, 4 * 1024 * 1024)?;
    let (mut added, mut removed) = (0, 0);
    for row in String::from_utf8_lossy(&bytes).lines() {
        // Binary files have a dash here.
        let mut cells = row.split('\t').map(|n| n.parse().unwrap_or(0usize));
        added += cells.next().unwrap_or(0);
        removed += cells.next().unwrap_or(0);
    }
    let mut room = NEW_BYTES;
    let new = changes.iter().filter(|(state, _)| state == "??");
    for (n, (_, path)) in new.enumerate() {
        ensure!(n < NEW_FILES, "Too many new files");
        added += count(&root.join(path), &mut room)?;
    }
    Ok((added, removed))
}

/// The lines of a new file as Git counts them. A link or a binary file has none.
fn count(path: &Path, room: &mut u64) -> Result<usize> {
    let meta = path.symlink_metadata()?;
    if !meta.is_file() {
        return Ok(0);
    }
    ensure!(meta.len() <= *room, "Too much to read");
    let mut bytes = vec![];
    // It can grow meanwhile.
    fs::File::open(path)?.take(*room).read_to_end(&mut bytes)?;
    *room -= bytes.len() as u64;
    if bytes[..bytes.len().min(8000)].contains(&0) {
        return Ok(0);
    }
    let ends = bytes.iter().filter(|b| **b == b'\n').count();
    Ok(ends + usize::from(bytes.last().is_some_and(|b| *b != b'\n')))
}

/// The files that are still there, each one once, those of the latest reply first.
fn files(replies: Vec<Reply>, folders: &[PathBuf], media: &Path, store: &Path) -> Vec<File> {
    let media = normalise(media).ok();
    let mut seen = HashSet::new();
    let mut all = vec![];
    for (named, changes) in replies.into_iter().take(REPLIES) {
        let changed = changes.and_then(|id| turns::open(store, &id).ok());
        let changed = changed
            .map(|repos| turns::paths(&repos))
            .unwrap_or_default();
        let mut found = vec![];
        for path in named.into_iter().chain(changed) {
            let path = match folders.first() {
                Some(first) if path.is_relative() => first.join(path),
                _ => path,
            };
            // Follows links, so that a file counts for where it really is.
            let Ok(path) = normalise(&path) else { continue };
            let folder = folders.iter().find(|f| path.starts_with(f));
            let made = media.as_ref().is_some_and(|m| path.starts_with(m));
            if !(folder.is_some() || made) || !seen.insert(path.clone()) {
                continue;
            }
            let Ok(meta) = path.metadata() else { continue };
            if meta.is_file() {
                let time = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                let name = folder.and_then(|f| path.strip_prefix(f).ok());
                let keys = turns::holds_keys_on_disk(&path, name.unwrap_or(&path));
                found.push((time, File { path, keys }));
            }
        }
        found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.path.cmp(&b.1.path)));
        all.extend(found.into_iter().map(|(_, file)| file));
        if all.len() >= FILES {
            all.truncate(FILES);
            break;
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_count_what_is_staged_unstaged_and_new() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = normalise(dir.path())?;
        let run = |args: &[&str]| fixture_git(&root, args);
        run(&["init", "-q", "-b", "main"])?;
        fs::write(root.join("a.txt"), "1\n2\n3\n")?;
        // Before the first commit everything is new.
        let first = repo(root.clone())?;
        assert_eq!((first.branch.as_str(), first.lines), ("main", Some((3, 0))));
        run(&["add", "."])?;
        assert_eq!(repo(root.clone())?.lines, Some((3, 0)));
        run(&["commit", "-qm", "First"])?;
        assert!(repo(root.clone())?.changes.is_empty());

        fs::write(root.join("a.txt"), "1\n2\n3\nstaged\n")?;
        run(&["add", "."])?;
        fs::write(root.join("a.txt"), "1\n3\nstaged\n")?;
        fs::create_dir(root.join("new"))?;
        fs::write(root.join("new/ä b.txt"), "one\nno end")?;
        fs::write(root.join("new/icon"), b"\x89\0\n\n\n")?;
        fs::write(root.join("new/empty"), "")?;
        let now = repo(root.clone())?;
        assert_eq!(now.lines, Some((3, 1)));
        assert_eq!(now.changes.len(), 4);
        assert!(!now.worktree);
        // Too much to read is not counted halfway.
        let huge = fs::File::create(root.join("new/huge"))?;
        huge.set_len(NEW_BYTES + 1)?;
        let now = repo(root.clone())?;
        assert_eq!((now.lines, now.changes.len()), (None, 5));

        let tree = root.join("tree");
        run(&["worktree", "add", "-qb", "fix", tree.to_str().unwrap()])?;
        let tree = repo(tree)?;
        assert_eq!((tree.branch.as_str(), tree.worktree), ("fix", true));
        // A submodule in it keeps its data below that of the worktree, but is none.
        let lib = tempfile::tempdir()?;
        let lib = normalise(lib.path())?;
        fixture_git(&lib, &["init", "-q", "-b", "main"])?;
        fs::write(lib.join("b.txt"), "1\n")?;
        fixture_git(&lib, &["add", "."])?;
        fixture_git(&lib, &["commit", "-qm", "First"])?;
        let from = lib.to_str().unwrap();
        let add = ["-c", "protocol.file.allow=always", "submodule", "add", "-q"];
        fixture_git(&tree.root, &[&add[..], &[from, "lib"]].concat())?;
        assert!(!repo(tree.root.join("lib"))?.worktree);
        Ok(())
    }

    #[test]
    fn files_are_the_ones_still_there_and_newest_first() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let base = normalise(dir.path())?;
        let (shop, media) = (base.join("shop"), base.join("media"));
        for folder in [&shop.join("src"), &media, &base.join("other")] {
            fs::create_dir_all(folder)?;
        }
        let old = SystemTime::now() - Duration::from_secs(600);
        for (n, name) in [
            "shop/src/cart.ts",
            "shop/a.md",
            "shop/.env",
            "shop/.env.example",
            "media/x.png",
            "other/private.txt",
        ]
        .iter()
        .enumerate()
        {
            fs::write(base.join(name), "text")?;
            let file = fs::File::options().write(true).open(base.join(name))?;
            file.set_modified(old + Duration::from_secs(n as u64))?;
        }
        let paths = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
        let replies = vec![
            (paths(&["src/cart.ts", "a.md", "gone.ts", "src"]), None),
            (
                vec![
                    shop.join("../other/private.txt"),
                    base.join("other/private.txt"),
                    shop.join("a.md"),
                    shop.join(".env"),
                    shop.join(".env.example"),
                    media.join("x.png"),
                ],
                Some("not an id".into()),
            ),
        ];
        let found = files(replies, std::slice::from_ref(&shop), &media, &base);
        let shown = |f: &File| (f.path.strip_prefix(&base).unwrap().to_owned(), f.keys);
        assert_eq!(
            found.iter().map(shown).collect::<Vec<_>>(),
            [
                ("shop/a.md", false),
                ("shop/src/cart.ts", false),
                ("media/x.png", false),
                ("shop/.env.example", false),
                ("shop/.env", true),
            ]
            .map(|(name, keys)| (PathBuf::from(name), keys))
        );
        Ok(())
    }
}
