pub(crate) mod commit;
pub(crate) mod glance;
pub mod history;
pub(crate) mod host;
pub(crate) mod leaks;
pub(crate) mod loose;
mod own_git;
pub(crate) mod projects;
pub(crate) mod push;
pub(crate) mod replace;
pub mod search;
pub(crate) mod trees;
pub(crate) mod turns;
const DOCUMENT_LIMIT: u64 = 2 * 1024 * 1024;
/// Files and folders to go through in each session folder.
const ENTRIES: usize = 50_000;
pub mod patch;
use crate::{model::normalise, process};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    ffi::{OsStr, OsString},
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Weak,
        atomic::AtomicBool,
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

pub type Ahead = (Receiver<Workspace>, Sender<()>);
#[derive(Default)]
pub struct Workspace {
    pub roots: Vec<PathBuf>,
    pub repos: Vec<Repo>,
    pub truncated: bool,
    pub children: BTreeMap<PathBuf, Vec<Node>>,
    pub files: Vec<PathBuf>,
}
pub struct Repo {
    pub root: PathBuf,
    pub branch: String,
    pub tracking: Tracking,
    pub changes: ChangeTree,
    pub error: Option<String>,
}
impl Repo {
    fn read(root: PathBuf) -> Self {
        let mut error = None;
        let (branch, tracking, changes) = status(&root).unwrap_or_else(|e| {
            error = Some(e.to_string());
            Default::default()
        });
        Self {
            root,
            branch,
            tracking,
            changes,
            error,
        }
    }
    pub fn status(&self, path: &Path) -> Option<&str> {
        self.changes.status(path.strip_prefix(&self.root).ok()?)
    }
}
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Tracking {
    /// The branch that the numbers compare with, such as `origin/main`.
    pub upstream: String,
    pub ahead: usize,
    pub behind: usize,
}
impl Tracking {
    fn parse(header: &str) -> Self {
        let mut result = Self::default();
        if let Some((_, rest)) = header.split_once("...") {
            result.upstream = rest.split(' ').next().unwrap_or_default().into();
        }
        if let Some((_, summary)) = header.rsplit_once(" [") {
            for item in summary.trim_end_matches(']').split(", ") {
                if let Some(n) = item.strip_prefix("ahead ") {
                    result.ahead = n.parse().unwrap_or_default();
                } else if let Some(n) = item.strip_prefix("behind ") {
                    result.behind = n.parse().unwrap_or_default();
                }
            }
        }
        result
    }
}
impl Workspace {
    pub fn tabs(&self) -> Vec<PathBuf> {
        let mut roots = self.roots.clone();
        for r in &self.repos {
            if !roots.contains(&r.root) {
                roots.push(r.root.clone());
            }
        }
        roots
    }
    /// Files that are new since `old`, or that Git says something else about, and no more than
    /// `most`. The walk keeps its order, so all but the new part can be skipped.
    pub fn fresh(&self, old: &Self, most: usize) -> Vec<PathBuf> {
        if old.roots != self.roots {
            return vec![];
        }
        let same = |(a, b): &(&PathBuf, &PathBuf)| a.as_os_str() == b.as_os_str();
        let start = self.files.iter().zip(&old.files);
        let start = start.take_while(same).count();
        let (new, before) = (&self.files[start..], &old.files[start..]);
        let end = new.iter().rev().zip(before.iter().rev());
        let end = end.take_while(same).count();
        let (new, before) = (&new[..new.len() - end], &before[..before.len() - end]);
        let before: HashSet<_> = before.iter().map(|p| p.as_os_str()).collect();
        let new = new.iter().filter(|p| !before.contains(p.as_os_str()));
        // One more than fits is enough to know that there are too many.
        let mut fresh: BTreeSet<_> = new.take(most + 1).cloned().collect();
        for repo in &self.repos {
            let Some(was) = old.repos.iter().find(|r| r.root == repo.root) else {
                continue;
            };
            if repo.changes.count > 20 * most {
                continue;
            }
            for (status, path) in repo.changes.list() {
                let path = Path::new(&path);
                if was.changes.status(path) != Some(&status) {
                    fresh.insert(repo.root.join(path));
                }
            }
        }
        if fresh.len() > most {
            return vec![];
        }
        fresh.into_iter().collect()
    }
    pub fn repo_for(&self, path: &Path) -> Option<&Repo> {
        self.repos
            .iter()
            .filter(|r| path.starts_with(&r.root))
            .max_by_key(|r| r.root.as_os_str().len())
    }
}
#[derive(Default)]
pub struct ChangeTree {
    pub count: usize,
    pub dirs: BTreeMap<PathBuf, ChangeTree>,
    pub files: BTreeMap<PathBuf, String>,
}

impl ChangeTree {
    pub fn status(&self, path: &Path) -> Option<&str> {
        let mut current = self;
        for component in path.parent()?.components() {
            current = current.dirs.get(Path::new(component.as_os_str()))?;
        }
        if current.dirs.contains_key(Path::new(path.file_name()?)) {
            return Some("•");
        }
        current.files.get(path).map(String::as_str)
    }

    /// Status and path of every changed file, in path order.
    pub fn list(&self) -> Vec<(String, String)> {
        let mut files: Vec<_> = self.dirs.values().flat_map(Self::list).collect();
        let own = self.files.iter();
        files.extend(own.map(|(p, s)| (s.clone(), p.to_string_lossy().into_owned())));
        files.sort_by(|a, b| a.1.cmp(&b.1));
        files
    }

    fn add(&mut self, status: String, path: PathBuf) {
        let Some(parent) = path.parent() else { return };
        let mut current = self;
        current.count += 1;
        for component in parent.components().take(40) {
            current = current
                .dirs
                .entry(component.as_os_str().into())
                .or_default();
            current.count += 1;
        }
        current.files.insert(path, status);
    }
}
pub struct Node {
    pub path: PathBuf,
    pub folder: bool,
}

// Git on macOS composes accents, while the file tree and the editor use the
// name on disk. Finder and Cocoa apps store decomposed names.
#[cfg(target_os = "macos")]
fn stored_name(root: &Path, path: PathBuf) -> PathBuf {
    let file = root.join(&path);
    if path.as_os_str().is_ascii() || file.is_symlink() {
        return path;
    }
    normalise(&file)
        .ok()
        .and_then(|p| Some(p.strip_prefix(root).ok()?.to_owned()))
        .unwrap_or(path)
}

fn git(root: &Path) -> Result<Command> {
    let exe = process::locate("git").context("Git is missing")?;
    let mut cmd = process::command(&exe);
    cmd.current_dir(root)
        .env("LC_ALL", "C")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false"])
        // Without this a diff still writes to the index.
        .args(["-c", "diff.autoRefreshIndex=false"]);
    Ok(cmd)
}

/// A row of `git status`.
struct Change {
    /// Compared with the last commit, first what is staged and then the file on disk.
    state: String,
    /// The name as Git has it.
    raw: Vec<u8>,
    path: PathBuf,
}

fn changes(dir: &Path) -> Result<(String, Tracking, Vec<Change>)> {
    let bytes = process::output(
        git(dir)?.args([
            "status",
            "--porcelain=v1",
            "--branch",
            "-z",
            "--no-renames",
            "--untracked-files=all",
        ]),
        12,
        2 * 1024 * 1024,
    )?;
    let mut rows = vec![];
    let mut branch = String::new();
    let mut tracking = Tracking::default();
    for row in bytes.split(|c| *c == 0).filter(|s| s.len() > 3) {
        if let Some(name) = row.strip_prefix(b"## ") {
            let header = String::from_utf8_lossy(name);
            tracking = Tracking::parse(&header);
            branch = header
                .trim_start_matches("No commits yet on ")
                .trim_start_matches("Initial commit on ")
                .split("...")
                .next()
                .unwrap_or_default()
                .into();
            continue;
        }
        let path = PathBuf::from(String::from_utf8_lossy(&row[3..]).as_ref());
        #[cfg(target_os = "macos")]
        let path = stored_name(dir, path);
        rows.push(Change {
            state: String::from_utf8_lossy(&row[..2]).into(),
            raw: row[3..].into(),
            path,
        });
    }
    Ok((branch, tracking, rows))
}

fn status(dir: &Path) -> Result<(String, Tracking, ChangeTree)> {
    let (branch, tracking, rows) = changes(dir)?;
    // Untracking a file reports a staged deletion and then the file itself.
    let files: BTreeMap<_, _> = rows.into_iter().map(|r| (r.path, r.state)).collect();
    let mut tree = ChangeTree::default();
    for (path, state) in files {
        tree.add(state.trim().into(), path);
    }
    Ok((branch, tracking, tree))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    Added,
    Modified,
    Removed,
}

#[derive(Default)]
pub struct LineChanges {
    pub added: usize,
    pub removed: usize,
    bands: Vec<(std::ops::Range<usize>, Mark)>,
}

impl LineChanges {
    fn parse(patch: &[u8]) -> Self {
        // Only hunk headers matter. Avoid decoding the file or retaining
        // its contents and store a single range per contiguous change.
        let mut changes = Self::default();
        for line in patch.split(|b| *b == b'\n') {
            let Some(line) = line.strip_prefix(b"@@ -") else {
                continue;
            };
            let Ok(header) = std::str::from_utf8(line.split(|b| *b == b'@').next().unwrap()) else {
                continue;
            };
            let Some((old, new)) = header.trim_end().split_once(" +") else {
                continue;
            };
            let span = |s: &str| -> Option<(usize, usize)> {
                let (start, len) = s.split_once(',').unwrap_or((s, "1"));
                Some((start.parse().ok()?, len.parse().ok()?))
            };
            let (Some((_, removed)), Some((first, added))) = (span(old), span(new)) else {
                continue;
            };
            changes.added = changes.added.saturating_add(added);
            changes.removed = changes.removed.saturating_add(removed);
            let (start, mark) = if added == 0 {
                (first.saturating_add(1), Mark::Removed)
            } else if removed > 0 {
                (first, Mark::Modified)
            } else {
                (first, Mark::Added)
            };
            changes
                .bands
                .push((start..start.saturating_add(added.max(1)), mark));
        }
        changes
    }
    pub(crate) fn intersects(&self, first: usize, last: usize) -> bool {
        let n = self.bands.partition_point(|(range, _)| range.start <= last);
        n > 0 && self.bands[n - 1].0.end > first
    }

    pub fn at(&self, line: usize) -> Option<Mark> {
        let n = self.bands.partition_point(|(range, _)| range.start <= line);
        let (range, mark) = self.bands.get(n.checked_sub(1)?)?;
        range.contains(&line).then_some(*mark)
    }
}

// A file can replace a directory, or vice versa. A literal Git pathspec
// still matches children, so exclude them from single-file diffs. Excluding
// a literal "path/" would also drop the submodule at path.
fn file_pathspecs(path: &Path) -> [OsString; 2] {
    let path = path.iter().collect::<Vec<_>>().join(OsStr::new("/"));
    let mut include = OsString::from(":(top,literal)");
    include.push(&path);
    let mut exclude = String::from(":(top,glob,exclude)");
    for c in path.to_string_lossy().chars() {
        if matches!(c, '*' | '?' | '[' | '\\') {
            exclude.push('\\');
        }
        exclude.push(c);
    }
    exclude.push_str("/**");
    [include, exclude.into()]
}

pub fn line_changes(root: &Path, path: &Path) -> Result<LineChanges> {
    let bytes = process::output(
        git(root)?
            .env_remove("GIT_LITERAL_PATHSPECS")
            .env_remove("GIT_ICASE_PATHSPECS")
            .args([
                "diff",
                "--no-color",
                "--no-ext-diff",
                "--no-textconv",
                "--no-renames",
                "--unified=0",
                // LineChanges treats every line in a hunk as changed.
                "--inter-hunk-context=0",
                "HEAD",
                "--",
            ])
            .args(file_pathspecs(path.strip_prefix(root)?)),
        8,
        2 * 1024 * 1024,
    )?;
    Ok(LineChanges::parse(&bytes))
}

/// Start on the file list before there is a window to show it in. Git's many
/// threads would delay the window, so Git waits for the walk or for a word sent.
pub fn scan_ahead(roots: Vec<PathBuf>) -> Ahead {
    let (tx, rx) = mpsc::channel();
    let (go, gate) = mpsc::channel();
    let walked = go.clone();
    thread::spawn(move || tx.send(gather(roots, walked, gate)));
    (rx, go)
}

/// Everything in a folder except Git's own data, dependencies, build output and what to `skip`.
fn walk(root: &Path, skip: impl Fn(&Path) -> bool) -> impl Iterator<Item = walkdir::DirEntry> {
    let wanted = move |e: &walkdir::DirEntry| {
        let name = e.file_name().to_str();
        let pruned = matches!(
            name,
            Some(
                ".git"
                    | "target"
                    | "node_modules"
                    | ".cache"
                    | ".venv"
                    | "DerivedData"
                    | "vendor"
                    | ".build"
            )
        );
        e.depth() == 0 || !pruned && !skip(e.path())
    };
    let walk = walkdir::WalkDir::new(root).max_depth(15).into_iter();
    walk.filter_entry(wanted).flatten()
}

pub fn scan(roots: Vec<PathBuf>) -> Workspace {
    let (go, gate) = mpsc::channel();
    let _ = go.send(());
    gather(roots, go, gate)
}
fn gather(roots: Vec<PathBuf>, walked: Sender<()>, gate: Receiver<()>) -> Workspace {
    let mut ws = Workspace {
        roots,
        ..Default::default()
    };
    let mut dirs = BTreeSet::new();
    let (found, repos) = mpsc::channel::<PathBuf>();
    // Git reads one repository while the walk is still looking for more.
    let statuses = thread::spawn(move || {
        let _ = gate.recv();
        repos.into_iter().map(Repo::read).collect::<Vec<_>>()
    });
    for root in &ws.roots {
        // Discover nested repositories including linked worktrees, for which
        // .git is a plain file.
        for (n, e) in walk(root, |_| false).enumerate() {
            if n == ENTRIES || dirs.len() >= 64 {
                ws.truncated = true;
                break;
            }
            if e.file_type().is_dir() && e.path().join(".git").exists() {
                if dirs.insert(e.path().to_owned()) {
                    let _ = found.send(e.into_path());
                }
            } else if e.file_type().is_file() && ws.files.len() < ENTRIES {
                ws.files.push(e.into_path());
            }
        }
    }
    drop(found);
    let _ = walked.send(());
    ws.repos = statuses.join().unwrap();
    ws.repos.sort_by(|a, b| a.root.cmp(&b.root));
    for dir in ws.roots.iter().chain(ws.repos.iter().map(|r| &r.root)) {
        if let Ok(nodes) = list(dir) {
            ws.children.insert(dir.clone(), nodes);
        }
    }
    ws
}
/// Create one empty file in the chosen tree node without replacing an existing entry.
pub fn create_file(folder: &Path, name: &str, roots: &[PathBuf]) -> Result<PathBuf> {
    ensure!(
        !name.trim().is_empty()
            && Path::new(name).file_name() == Some(OsStr::new(name))
            && !name.contains(['/', '\\'])
            && !name.eq_ignore_ascii_case(".git")
            && !name.chars().any(char::is_control),
        "Enter a file name without a folder path."
    );
    #[cfg(windows)]
    ensure!(
        !name.contains(':') && !name.ends_with([' ', '.']),
        "Invalid Windows file name."
    );
    let dir = normalise(folder).context("Cannot open the selected folder")?;
    ensure!(
        roots.iter().any(|root| dir.starts_with(root)),
        "Outside the session folders."
    );
    let path = dir.join(name);
    match fs::File::create_new(&path) {
        Ok(_) => Ok(path),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            bail!("“{name}” already exists. Choose another name.")
        }
        Err(e) => bail!("Cannot create “{name}” · {e}"),
    }
}

pub fn list(dir: &Path) -> Result<Vec<Node>> {
    let mut nodes = vec![];
    for e in fs::read_dir(dir)? {
        let e = e?;
        if e.file_name() == ".git" {
            continue;
        }
        let kind = e.file_type()?;
        if kind.is_file() || kind.is_dir() {
            nodes.push(Node {
                path: e.path(),
                folder: kind.is_dir(),
            });
        }
    }
    nodes.sort_by_cached_key(|n| {
        (
            !n.folder,
            n.path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase(),
        )
    });
    Ok(nodes)
}

#[derive(Clone, Debug, Deserialize)]
pub struct Remote {
    #[serde(rename = "nameWithOwner")]
    pub name: String,
    #[serde(rename = "isPrivate")]
    pub private: bool,
}
impl Remote {
    fn valid(&self) -> bool {
        self.name.split('/').count() == 2
            && self.name.split('/').all(|s| {
                !s.is_empty()
                    && s != "."
                    && s != ".."
                    && !s.starts_with('-')
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-._".contains(&b))
            })
    }
}
#[derive(Default)]
pub struct Page {
    pub items: Vec<Remote>,
    pub cursor: Option<String>,
}
pub fn github(committed: bool, after: Option<String>) -> Result<Page> {
    let gh = process::locate("gh").context("Install GitHub CLI and run gh auth login first")?;
    github_with(&gh, committed, after, 30)
}
/// It can be renewing its sign-in, which would be lost if it were killed. So it goes on when nobody
/// waits any more.
fn gh_says(cmd: Command, about: &str, seconds: u64, limit: usize) -> Result<Vec<u8>> {
    let never = AtomicBool::new(false);
    let (status, out, err) = process::let_finish(cmd, about, seconds, limit, (), &never)?;
    let err = String::from_utf8_lossy(&err);
    ensure!(status.success(), "gh exited with {status} · {}", err.trim());
    Ok(out)
}
fn github_with(gh: &Path, committed: bool, after: Option<String>, seconds: u64) -> Result<Page> {
    let field = if committed {
        "repositoriesContributedTo(contributionTypes: [COMMIT], includeUserRepositories: true"
    } else {
        "repositories(affiliations: [OWNER, COLLABORATOR, ORGANIZATION_MEMBER]"
    };
    let query = format!(
        "query($end:String) {{viewer {{repos: {field}, first: 50, after: $end, orderBy: {{field: PUSHED_AT, direction: DESC}}) {{nodes {{nameWithOwner isPrivate}} pageInfo {{hasNextPage endCursor}}}}}}}}"
    );
    let mut cmd = process::command(gh);
    cmd.args([
        "api",
        "graphql",
        "--hostname",
        "github.com",
        "-f",
        &format!("query={query}"),
    ]);
    if let Some(cursor) = after {
        cmd.args(["-f", &format!("end={cursor}")]);
    }
    let bytes = gh_says(cmd, "repositories", seconds, 128 * 1024)?;
    let v: serde_json::Value = serde_json::from_slice(&bytes)?;
    if let Some(err) = v["errors"][0]["message"].as_str() {
        bail!("{err}")
    }
    let page = &v["data"]["viewer"]["repos"];
    let mut items: Vec<Remote> = serde_json::from_value(page["nodes"].clone())?;
    items.retain(Remote::valid);
    let cursor = if page["pageInfo"]["hasNextPage"] == true {
        page["pageInfo"]["endCursor"].as_str().map(str::to_owned)
    } else {
        None
    };
    Ok(Page { items, cursor })
}
pub fn clone_repo(remote: Remote, into: PathBuf) -> Result<PathBuf> {
    ensure!(remote.valid(), "Invalid repository");
    let gh = process::locate("gh").context("Install GitHub CLI first")?;
    clone_with(&gh, remote, into, process::HANGS)
}
fn clone_with(gh: &Path, remote: Remote, into: PathBuf, seconds: u64) -> Result<PathBuf> {
    let parent = normalise(&into)?;
    let name = remote.name.split_once('/').unwrap().1;
    let dest = parent.join(name);
    ensure!(!dest.try_exists()?, "{} already exists", dest.display());
    let mut cmd = process::command(gh);
    cmd.current_dir(&parent).args([
        "repo",
        "clone",
        &format!("github.com/{}", remote.name),
        name,
        "--",
        "--filter=blob:none",
    ]);
    gh_says(cmd, &remote.name, seconds, 64 * 1024).map_err(|e| {
        // Git removes them only when it can end by itself. They are in the way of the next try.
        if dest.exists() {
            anyhow::anyhow!("{e}\nInspect {} for partial files.", dest.display())
        } else {
            e
        }
    })?;
    normalise(&dest)
}

#[derive(Clone)]
pub struct Document {
    pub path: PathBuf,
    text: Arc<String>,
    saved: Arc<String>,
    crlf: bool,
    bom: bool,
}
impl Document {
    pub fn same_revision(&self, other: &Self) -> bool {
        self.saved == other.saved && self.crlf == other.crlf && self.bom == other.bom
    }
    pub fn open(path: PathBuf, roots: &[PathBuf]) -> Result<Self> {
        let path = normalise(&path)?;
        ensure!(
            roots.iter().any(|r| path.starts_with(r)),
            "Outside the session folders"
        );
        ensure!(
            path.is_file() && path.metadata()?.len() <= DOCUMENT_LIMIT,
            "Open text files up to 2 MiB"
        );
        let text = fs::read_to_string(&path).context("Not a UTF-8 text file")?;
        ensure!(!text.contains('\0'), "Binary file");
        let bom = text.starts_with('\u{feff}');
        let body = text.strip_prefix('\u{feff}').unwrap_or(&text);
        // egui inserts LF on Enter. Convert only uniform Windows files, so
        // opening a mixed file never silently normalises the whole document.
        // CR CR LF would lose a CR on the way back.
        let crlf = body.contains("\r\n")
            && !body.contains("\r\r\n")
            && body
                .split_inclusive('\n')
                .all(|line| !line.ends_with('\n') || line.ends_with("\r\n"));
        let text = if crlf {
            body.replace("\r\n", "\n")
        } else {
            body.to_owned()
        };
        let text = Arc::new(text);
        Ok(Self {
            path,
            text: text.clone(),
            saved: text,
            crlf,
            bom,
        })
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    /// Tells whether the text is still the same without comparing it. While
    /// this is held, an edit has to move the text to a new allocation.
    pub fn revision(&self) -> Weak<String> {
        Arc::downgrade(&self.text)
    }

    // Sharing an unchanged revision keeps open tabs and in-flight saves
    // cheap. Compare text only on edits, including undo, never on a frame.
    pub fn edit(&mut self, f: impl FnOnce(&mut String)) {
        f(Arc::make_mut(&mut self.text));
        self.reconcile();
    }
    fn reconcile(&mut self) {
        if self.text == self.saved {
            self.text = self.saved.clone();
        }
    }
    pub fn dirty(&self) -> bool {
        !Arc::ptr_eq(&self.text, &self.saved)
    }
    fn encoded(&self, text: &str) -> String {
        let mut out = if self.bom {
            "\u{feff}".to_owned()
        } else {
            String::new()
        };
        if self.crlf {
            out.push_str(&text.replace("\r\n", "\n").replace('\n', "\r\n"));
        } else {
            out.push_str(text);
        }
        out
    }

    /// Completing an asynchronous save advances the baseline only. A newer
    /// keystroke made during the write still belongs to the editor.
    pub fn acknowledge(&mut self, snapshot: Self) {
        self.saved = snapshot.saved;
        self.reconcile();
        self.crlf = snapshot.crlf;
        self.bom = snapshot.bom;
    }
    pub fn save(&mut self) -> Result<()> {
        ensure!(
            normalise(&self.path)? == self.path,
            "The file moved on disk"
        );
        let bytes = self.encoded(&self.text);
        ensure!(
            bytes.len() as u64 <= DOCUMENT_LIMIT,
            "File exceeds 2 MiB after encoding. Your edits are still open. Shorten the file or copy the text to a new document."
        );
        let mut tmp = tempfile::NamedTempFile::new_in(self.path.parent().unwrap())?;
        tmp.write_all(bytes.as_bytes())?;
        tmp.as_file()
            .set_permissions(self.path.metadata()?.permissions())?;
        ensure!(
            normalise(&self.path)? == self.path
                && fs::read_to_string(&self.path)? == self.encoded(&self.saved),
            "The file changed on disk. Copy your edits before reloading."
        );
        replace::existing(tmp, &self.path)?;
        self.saved.clone_from(&self.text);
        Ok(())
    }
}
#[cfg(test)]
pub(crate) fn fixture_git(root: &Path, args: &[&str]) -> Result<String> {
    let git = process::locate("git").context("Git is missing")?;
    let bytes = process::output(
        process::command(&git)
            .current_dir(root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", root.join(".git/no-global-config"))
            .args([
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.invalid",
            ])
            .args(args),
        // A busy computer needs its time.
        60,
        4096,
    )?;
    Ok(String::from_utf8(bytes)?.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_inherited_repository_never_replaces_the_opened_folder() -> Result<()> {
        // Git sets these for hooks and shell aliases, which can start initd.
        let cmd = git(Path::new("."))?;
        let removed = |key: &str| cmd.get_envs().any(|(k, v)| k == key && v.is_none());
        assert!(
            ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"]
                .into_iter()
                .all(removed)
        );
        Ok(())
    }
    #[cfg(unix)]
    #[test]
    fn scan_two_pages_and_clone_without_overwriting() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir()?;
        let gh = dir.path().join("offline-gh");
        fs::write(
            &gh,
            r#"#!/usr/bin/env python3
import json,sys
from pathlib import Path
args=sys.argv[1:]
if args[:2]==['api','graphql']:
    assert args[2:5]==['--hostname','github.com','-f']
    query=args[5]
    assert 'first: 50' in query and 'nameWithOwner isPrivate' in query
    mine='repositoriesContributedTo' in query
    assert ('[COMMIT]' in query) if mine else ('ORGANIZATION_MEMBER' in query)
    last='end=next' in args
    page={'nodes':[{'nameWithOwner':'example/lib','isPrivate':mine}],'pageInfo':{'hasNextPage':not last,'endCursor':'next'}}
    print(json.dumps({'data':{'viewer':{'repos':page}}}))
else:
    assert args==['repo','clone','github.com/example/lib','lib','--','--filter=blob:none']
    Path('lib').mkdir()
"#,
        )?;
        fs::set_permissions(&gh, fs::Permissions::from_mode(0o700))?;
        let first = github_with(&gh, true, None, 30)?;
        assert!(first.items[0].private);
        assert_eq!(first.cursor.as_deref(), Some("next"));
        assert!(github_with(&gh, true, first.cursor, 30)?.cursor.is_none());
        let mut all = github_with(&gh, false, None, 30)?;
        let remote = all.items.remove(0);
        assert!(!remote.private);
        let cloned = clone_with(&gh, remote.clone(), dir.path().into(), 30)?;
        assert_eq!(cloned, normalise(dir.path())?.join("lib"));
        let again = clone_with(&gh, remote, dir.path().into(), 30);
        assert!(again.unwrap_err().to_string().contains("already exists"));
        Ok(())
    }
    /// A sign-in that `gh` is renewing is lost when it is killed.
    #[cfg(unix)]
    #[test]
    fn a_slow_list_or_clone_is_not_killed_when_nobody_waits_any_more() -> Result<()> {
        use std::{os::unix::fs::PermissionsExt, time::Duration, time::Instant};
        let dir = tempfile::tempdir()?;
        let gh = dir.path().join("offline-gh");
        let at = |name: &str| dir.path().join(name);
        let (go, ended) = (at("go"), at("ended"));
        // It ends only once the test has stopped waiting for it.
        let script = format!(
            "#!/bin/sh\n[ \"$1\" = api ] || mkdir \"$4\"\n\
             while [ ! -e '{}' ]; do sleep 0.05; done\necho \"$1\" >> '{}'\n",
            go.display(),
            ended.display()
        );
        fs::write(&gh, script)?;
        fs::set_permissions(&gh, fs::Permissions::from_mode(0o700))?;
        let list = github_with(&gh, false, None, 1).err().unwrap();
        let remote = Remote {
            name: "example/lib".into(),
            private: false,
        };
        let clone = clone_with(&gh, remote, dir.path().into(), 1).err().unwrap();
        let late = "offline-gh did not answer in time.";
        assert_eq!(list.to_string(), late);
        let left = normalise(dir.path())?.join("lib");
        let left = format!("{late}\nInspect {} for partial files.", left.display());
        assert_eq!(clone.to_string(), left);
        fs::write(go, "")?;
        let end = Instant::now() + Duration::from_secs(20);
        while fs::read_to_string(&ended).map_or(0, |text| text.lines().count()) < 2 {
            assert!(Instant::now() < end, "it was killed");
            std::thread::sleep(Duration::from_millis(20));
        }
        process::quiet(&gh);
        Ok(())
    }
    /// What it leaves there stops the next try.
    #[cfg(unix)]
    #[test]
    fn a_clone_that_failed_halfway_names_what_it_left() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir()?;
        let gh = dir.path().join("offline-gh");
        let left = normalise(dir.path())?.join("lib");
        let left = format!("\nInspect {} for partial files.", left.display());
        for (first, left) in [("", ""), ("mkdir \"$4\"", &*left)] {
            fs::write(&gh, format!("#!/bin/sh\n{first}\necho lost >&2\nexit 1\n"))?;
            fs::set_permissions(&gh, fs::Permissions::from_mode(0o700))?;
            let remote = Remote {
                name: "example/lib".into(),
                private: false,
            };
            let error = clone_with(&gh, remote, dir.path().into(), 30).unwrap_err();
            assert_eq!(
                error.to_string(),
                format!("gh exited with exit status: 1 · lost{left}")
            );
        }
        Ok(())
    }
    #[test]
    fn two_new_files_far_apart_light_up() {
        let look = |extra: &[usize]| {
            let mut files: Vec<PathBuf> = vec![];
            for n in 0..6000 {
                files.push(format!("/a/{n:05}").into());
                if extra.contains(&n) {
                    files.push(format!("/a/{n:05}new").into());
                }
            }
            Workspace {
                roots: vec!["/a".into()],
                files,
                ..Default::default()
            }
        };
        let old = look(&[]);
        assert_eq!(look(&[10, 20]).fresh(&old, 200).len(), 2);
        assert_eq!(look(&[10, 5900]).fresh(&old, 200).len(), 2);
        let mut cut = look(&[10]);
        cut.files.truncate(6000);
        assert_eq!(cut.fresh(&old, 200).len(), 1);
    }

    #[test]
    fn only_new_files_and_other_git_states_are_fresh() {
        let files = |names: &[&str]| names.iter().map(|n| format!("/a/{n}").into()).collect();
        let look = |names: &[&str], changes: &[(&str, &str)]| {
            let mut tree = ChangeTree::default();
            for (status, path) in changes {
                tree.add((*status).into(), (*path).into());
            }
            Workspace {
                roots: vec!["/a".into()],
                files: files(names),
                repos: vec![Repo {
                    root: "/a".into(),
                    branch: String::new(),
                    tracking: Tracking::default(),
                    changes: tree,
                    error: None,
                }],
                ..Default::default()
            }
        };
        let old = look(&["x", "src/b", "src/c", "z"], &[("M", "x"), ("??", "z")]);
        let fresh = |names: &[&str], changes: &[(&str, &str)], most| -> Vec<PathBuf> {
            look(names, changes).fresh(&old, most)
        };
        let same = [("M", "x"), ("??", "z")];
        assert!(fresh(&["x", "src/b", "src/c", "z"], &same, 9).is_empty());
        // One came and one went, in the middle.
        let now = ["x", "src/b", "src/n", "z"];
        assert_eq!(fresh(&now, &same, 9), files(&["src/n"]) as Vec<PathBuf>);
        let other = [("M", "src/b"), ("M", "x"), ("A", "z")];
        let expected: Vec<PathBuf> = files(&["src/b", "src/n", "z"]);
        assert_eq!(fresh(&now, &other, 9), expected);
        assert!(fresh(&now, &other, 2).is_empty(), "too many to show");
        let elsewhere = Workspace {
            roots: vec!["/b".into()],
            ..look(&["new"], &[])
        };
        assert!(elsewhere.fresh(&old, 9).is_empty());
    }
    #[test]
    fn git_header_and_diffs_keep_changes_in_file_coordinates() {
        assert_eq!(
            Tracking::parse("topic...origin/topic [ahead 2, behind 3]"),
            Tracking {
                upstream: "origin/topic".into(),
                ahead: 2,
                behind: 3
            }
        );
        assert_eq!(Tracking::parse("topic"), Tracking::default());
        let lines = LineChanges::parse(b"@@ -0,0 +1,2 @@\n+text\n+text\n@@ -6 +8 @@ name\n-old\n+new\n@@ -12,2 +13,0 @@\n-gone\n-gone\n");
        assert_eq!((lines.added, lines.removed), (3, 3));
        assert_eq!(lines.at(1), Some(Mark::Added));
        assert_eq!(lines.at(2), Some(Mark::Added));
        assert_eq!(lines.at(3), None);
        assert_eq!(lines.at(8), Some(Mark::Modified));
        assert_eq!(lines.at(14), Some(Mark::Removed));
    }
    #[test]
    fn editor_marks_only_changed_lines_in_the_selected_file() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let run = |args: &[&str]| fixture_git(root, args);
        run(&["init", "-q"])?;
        run(&["config", "diff.interHunkContext", "4"])?;
        let src = root.join("src");
        let file = src.join("[a].rs");
        let replacement = src.join("[i]tem");
        fs::create_dir_all(&replacement)?;
        fs::write(&file, "old\nkeep\nremove\nlast\n")?;
        fs::write(src.join("a.rs"), "unrelated\n")?;
        fs::write(replacement.join("child"), "one\ntwo\n")?;
        run(&["add", "."])?;
        run(&["commit", "-qm", "base"])?;

        fs::write(&file, "new\nkeep\nlast\n")?;
        fs::write(src.join("a.rs"), "still unrelated\n")?;
        let lines = line_changes(root, &file)?;
        assert_eq!((lines.added, lines.removed), (1, 2));
        assert_eq!(lines.at(1), Some(Mark::Modified));
        assert_eq!(lines.at(2), None);
        assert_eq!(lines.at(3), Some(Mark::Removed));

        fs::rename(&replacement, src.join("moved"))?;
        fs::write(&replacement, "now a file\n")?;
        run(&["add", "src/[i]tem"])?;
        let lines = line_changes(root, &replacement)?;
        assert_eq!((lines.added, lines.removed), (1, 0));
        assert_eq!(lines.at(1), Some(Mark::Added));
        Ok(())
    }
    #[test]
    fn separate_nested_and_sibling_trees() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = normalise(temp.path())?;
        for dir in ["one", "two", "one/inner"] {
            fs::create_dir_all(root.join(dir))?;
            process::output(
                process::command(&process::locate("git").unwrap())
                    .args(["init", "-q"])
                    .arg(root.join(dir)),
                10,
                4096,
            )?;
            fs::write(root.join(dir).join("note"), "test")?;
        }
        let ws = scan(vec![root]);
        assert_eq!(ws.repos.len(), 3);
        assert!(ws.repos.is_sorted_by_key(|repo| &repo.root));
        assert!(
            ws.repos.iter().all(|repo| !repo.branch.is_empty()
                && repo.changes.status(Path::new("note")) == Some("??"))
        );
        Ok(())
    }
    #[test]
    fn untracking_a_file_counts_as_one_change() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let run = |args: &[&str]| fixture_git(root, args);
        run(&["init", "-q"])?;
        fs::create_dir(root.join("config"))?;
        fs::write(root.join("config/local"), "x")?;
        run(&["add", "."])?;
        run(&["commit", "-qm", "base"])?;
        // Git lists the staged deletion and the untracked file separately.
        run(&["rm", "-q", "--cached", "config/local"])?;
        let changes = status(root)?.2;
        assert_eq!(changes.status(Path::new("config/local")), Some("??"));
        assert_eq!(
            (changes.count, changes.dirs[Path::new("config")].count),
            (1, 1)
        );
        Ok(())
    }
    // Finder and Cocoa apps store decomposed names. Git reports them composed.
    #[cfg(target_os = "macos")]
    #[test]
    fn changes_match_names_with_decomposed_accents() -> Result<()> {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir()?;
        let root = normalise(temp.path())?;
        let run = |args: &[&str]| fixture_git(&root, args);
        run(&["init", "-q"])?;
        run(&["config", "core.precomposeunicode", "true"])?;
        let name = "Po\u{308}yta\u{308}/muistio\u{308}.md";
        let [file, link] = [name, "a\u{308}"].map(|n| root.join(n));
        fs::create_dir(file.parent().unwrap())?;
        fs::write(&file, "one\n")?;
        symlink("elsewhere", &link)?;
        run(&["add", "."])?;
        run(&["commit", "-qm", "base"])?;
        fs::write(&file, "two\n")?;
        fs::remove_file(&link)?;
        symlink(name, &link)?;
        let changes = status(&root)?.2;
        assert_eq!(changes.count, 2);
        assert_eq!(changes.status(Path::new(name)), Some("M"));
        fs::remove_file(&file)?;
        assert_eq!(status(&root)?.2.count, 2);
        Ok(())
    }
    #[test]
    fn git_tree_groups_files_by_directory_and_counts_descendants() {
        let mut tree = ChangeTree::default();
        for name in [
            "README",
            "src/lib.rs",
            "src/ui/mod.rs",
            "src/ui/chat.rs",
            "tests/test.rs",
        ] {
            tree.add("M".into(), name.into());
        }
        assert_eq!(tree.files.len(), 1);
        assert_eq!(tree.count, 5);
        let src = &tree.dirs[Path::new("src")];
        assert_eq!(src.count, 3);
        let ui = &src.dirs[Path::new("ui")];
        assert_eq!(ui.count, 2);
        assert!(ui.files.contains_key(Path::new("src/ui/mod.rs")));
    }
    #[test]
    fn save_preserves_windows_encoding_and_later_edits() -> Result<()> {
        let d = tempfile::tempdir()?;
        let f = d.path().join("windows.txt");
        let root = normalise(d.path())?;
        fs::write(&f, "\u{feff}one\r\ntwo\r\n")?;
        let mut doc = Document::open(f.clone(), std::slice::from_ref(&root))?;
        assert_eq!(doc.text(), "one\ntwo\n");
        doc.edit(|s| s.push_str("three\n"));
        let mut task = doc.clone();
        doc.edit(|s| s.push_str("four\n"));
        task.save()?;
        doc.acknowledge(task);
        assert!(doc.dirty());
        assert_eq!(fs::read_to_string(&f)?, "\u{feff}one\r\ntwo\r\nthree\r\n");
        doc.save()?;
        assert!(!doc.dirty());
        assert_eq!(
            fs::read_to_string(&f)?,
            "\u{feff}one\r\ntwo\r\nthree\r\nfour\r\n"
        );
        fs::write(&f, "one\ntwo\r\n")?;
        let mut mixed = Document::open(f.clone(), std::slice::from_ref(&root))?;
        mixed.edit(|s| s.push_str("three"));
        mixed.save()?;
        assert_eq!(fs::read_to_string(&f)?, "one\ntwo\r\nthree");
        // A Windows text-mode write turns CRLF into CR CR LF.
        fs::write(&f, "one\r\r\ntwo\r\r\n")?;
        let mut doubled = Document::open(f.clone(), std::slice::from_ref(&root))?;
        doubled.edit(|s| s.push_str("three"));
        doubled.save()?;
        assert_eq!(fs::read_to_string(&f)?, "one\r\r\ntwo\r\r\nthree");
        Ok(())
    }
    #[test]
    fn encoded_limit_and_hard_links_preserve_unsaved_edits() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = normalise(d.path())?;
        let roots = std::slice::from_ref(&root);
        let path = root.join("document");
        let text = format!("\u{feff}{}\r\n", "a".repeat(DOCUMENT_LIMIT as usize - 6));
        fs::write(&path, &text)?;
        let mut doc = Document::open(path.clone(), roots)?;
        doc.edit(|s| s.push('é'));
        assert!(doc.save().is_err() && doc.dirty());
        assert_eq!(fs::read_to_string(&path)?, text);
        doc.edit(|s| {
            s.pop();
            s.push('b');
        });
        doc.save()?;
        assert_eq!(path.metadata()?.len(), DOCUMENT_LIMIT);
        let mut doc = Document::open(path.clone(), roots)?;
        let alias = root.join("alias");
        fs::hard_link(&path, &alias)?;
        doc.edit(|s| s.clear());
        assert!(doc.save().is_err() && doc.dirty());
        assert_eq!(fs::read(&path)?, fs::read(alias)?);
        assert_eq!(path.metadata()?.len(), DOCUMENT_LIMIT);
        Ok(())
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn save_retains_attached_metadata() -> Result<()> {
        let d = tempfile::tempdir()?;
        let path = d.path().join("file");
        fs::write(&path, "old")?;
        #[cfg(target_os = "macos")]
        let attr = |args: &[&str]| {
            std::process::Command::new("/usr/bin/xattr")
                .args(args)
                .arg(&path)
                .output()
        };
        #[cfg(target_os = "macos")]
        assert!(attr(&["-w", "dev.initd.test", "kept"])?.status.success());
        #[cfg(windows)]
        let stream = path.with_file_name("file:initd-test");
        #[cfg(windows)]
        fs::write(&stream, "kept")?;
        let mut doc = Document::open(path.clone(), &[normalise(d.path())?])?;
        doc.edit(|s| s.push('!'));
        doc.save()?;
        assert_eq!(fs::read_to_string(&path)?, "old!");
        #[cfg(target_os = "macos")]
        assert_eq!(attr(&["-p", "dev.initd.test"])?.stdout, b"kept\n");
        #[cfg(windows)]
        assert_eq!(fs::read_to_string(stream)?, "kept");
        Ok(())
    }

    // Finder calls this attribute Locked.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_locked_file_keeps_its_text_and_the_unsaved_edits() -> Result<()> {
        use std::os::unix::ffi::OsStrExt;
        let d = tempfile::tempdir()?;
        let root = normalise(d.path())?;
        let path = root.join("file");
        fs::write(&path, "old")?;
        let mut doc = Document::open(path.clone(), &[root])?;
        doc.edit(|s| s.push('!'));
        let name = std::ffi::CString::new(path.as_os_str().as_bytes())?;
        // SAFETY: the path is a valid C string for both calls.
        let lock = |flags| unsafe { libc::chflags(name.as_ptr(), flags) };
        assert_eq!(lock(libc::UF_IMMUTABLE), 0);
        let saved = doc.save();
        assert_eq!(lock(0), 0);
        assert!(saved.is_err() && doc.dirty());
        assert_eq!(fs::read_to_string(&path)?, "old");
        doc.save()?;
        assert_eq!(fs::read_to_string(&path)?, "old!");
        Ok(())
    }

    #[test]
    fn stale_editor_cannot_overwrite_agent_changes() -> Result<()> {
        let d = tempfile::tempdir()?;
        let f = d.path().join("f");
        fs::write(&f, "a")?;
        let mut doc = Document::open(f.clone(), &[normalise(d.path())?])?;
        doc.edit(|s| *s = "edit".into());
        fs::write(&f, "b")?;
        assert!(doc.save().is_err());
        assert_eq!(fs::read_to_string(f)?, "b");
        Ok(())
    }
    #[test]
    fn clone_target_must_be_one_repository() {
        for n in [
            "owner/..",
            "../repository",
            "x/-config",
            "owner/y/z",
            "owner/x;command",
        ] {
            assert!(
                !Remote {
                    name: n.into(),
                    private: false
                }
                .valid()
            )
        }
    }
}
