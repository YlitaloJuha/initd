//! What one reply changed on disk. Every repository is read before the provider can change it
//! and again when the turn ends. Contents go into Git objects in initd's own data, byte for
//! byte as they are on disk. The person's repository only lists its files and lends objects.
use super::{ENTRIES, commit::stamp, history, process, trees, walk};
use crate::model::Changes;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs::{self, Metadata},
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::{Mutex, atomic::AtomicBool, mpsc},
    thread,
    time::{Duration, SystemTime},
};

#[cfg(all(test, unix))]
mod tests;
mod undo;
pub(crate) use undo::{Outcome, restore};

/// How long a turn waits before it starts without this, and how long its end can take.
const START: u64 = 2;
const END: u64 = 10;
/// A test shares the machine with hundreds of others, so only the one about the limit meets it.
#[cfg(test)]
pub(crate) const HURRY: &str = "hurry";
fn limit(seconds: u64, _store: &Path) -> Duration {
    #[cfg(test)]
    let seconds = match _store.join(HURRY).exists() {
        true => seconds,
        false => 120,
    };
    Duration::from_secs(seconds)
}
const MB: u64 = 1024 * 1024;
const FILE_LIMIT: u64 = 10 * MB;
/// What one repository may add at a time, and what everything together may take.
const COPY_LIMIT: u64 = 200 * MB;
const STORE_LIMIT: u64 = 1024 * MB;
const KEEP: Duration = Duration::from_secs(30 * 24 * 60 * 60);

const LARGE: &str = "It is larger than 10 MB, so initd kept no copy.";
const FILTERED: &str = "A Git filter such as LFS handles it, so initd kept no copy.";
const MANY: &str = "There was more than 200 MB to copy, so initd kept no copy.";
const UNREADABLE: &str = "initd cannot read it.";
const KEYS: &str = "A file with this name usually holds keys or passwords, so initd kept no copy.";
const SAME: &str = "It has the content of a file for keys or passwords, so initd kept no copy.";

/// Whether a file with this name usually holds keys or passwords. `scripts/check-secrets.py`
/// has a shorter list.
fn holds_keys(path: &str) -> bool {
    let path = path.to_lowercase();
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", &path));
    let ends = |ends: &[&str]| ends.iter().any(|end| name.ends_with(end));
    // `.env-prod` but not `.environment`.
    let starts = |start: &str| {
        let rest = name.strip_prefix(start);
        rest.is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
    };
    let mut words = name.rsplit(|c: char| !c.is_alphanumeric()).peekable();
    words.next_if(|word| ["env", "tfvars", "json", "toml", "yaml", "yml"].contains(word));
    let sample = [
        "example", "sample", "template", "dist", "defaults", "schema",
    ];
    let sample = words.next().is_some_and(|word| sample.contains(&word));
    let texts = ["locales", "locale", "i18n", "l10n", "lang", "translations"];
    let text = folder.split('/').any(|folder| texts.contains(&folder));
    let plain = name.replace(['-', '_'], "");
    let account = ["serviceaccount", "clientsecret"];
    let account = account.iter().any(|start| plain.starts_with(start));
    match name {
        ".netrc" | ".pgpass" | ".git-credentials" | ".npmrc" | ".pypirc" | ".htpasswd" => true,
        "id_rsa" | "id_dsa" | "id_ecdsa" | "id_ed25519" | "id_ecdsa_sk" | "id_ed25519_sk" => true,
        "credentials" => folder.rsplit('/').next() == Some(".aws"),
        ".envrc" | "kubeconfig" | "local.settings.json" => true,
        _ if starts(".env") || starts(".dev.vars") || ends(&[".env", ".tfvars"]) => !sample,
        _ if name.starts_with("credentials") || starts("secrets") => {
            ends(&[".json", ".toml", ".yaml", ".yml"]) && !sample && !text
        }
        _ if account || plain.contains("firebaseadminsdk") => ends(&[".json"]),
        _ => ends(&[
            ".pem",
            ".p12",
            ".pfx",
            ".p8",
            ".key",
            ".ppk",
            ".jks",
            ".keystore",
            ".kdbx",
            ".ovpn",
            ".tfstate",
            ".tfstate.backup",
            ".mobileprovision",
        ]),
    }
}

/// Keynote's files end with `.key` too. They are ZIP files, which no key is.
fn slides(file: &Path) -> bool {
    let mut start = [0; 4];
    let read = fs::File::open(file).and_then(|mut file| file.read_exact(&mut start));
    read.is_ok() && start == *b"PK\x03\x04"
}

/// The same for a file on disk, by its path in the project.
pub(crate) fn holds_keys_on_disk(file: &Path, name: &Path) -> bool {
    holds_keys(&slashes(name)) && !slides(file)
}

/// Length and hash of what files for keys hold, with the hash of each line. This stays in memory.
type Keys = HashMap<(u64, String), Lines>;
type Lines = HashSet<[u8; 32]>;

fn content(file: &Path) -> Option<((u64, String), Lines)> {
    let bytes = fs::read(file).ok()?;
    let hash = <sha2::Sha256 as sha2::Digest>::digest;
    let lines = bytes.split(|b| *b == b'\n');
    let lines = lines.filter(|line| !line.trim_ascii().is_empty());
    let lines = lines.map(|line| hash(line).into()).collect();
    Some(((bytes.len() as u64, format!("{:x}", hash(&bytes))), lines))
}

/// A file as it was on disk.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Saved {
    oid: String,
    mode: u32,
    /// Tells a file that was renamed from one that came from elsewhere.
    #[serde(skip)]
    #[cfg(unix)]
    inode: u64,
}
impl Saved {
    /// The part of the mode that Git knows.
    fn kind(&self) -> &'static str {
        match self.mode {
            m if m & 0o170000 == 0o120000 => "120000",
            m if m & 0o100 != 0 => "100755",
            _ => "100644",
        }
    }
    fn same(&self, other: &Self) -> bool {
        self.oid == other.oid && self.kind() == other.kind()
    }
}

#[cfg(unix)]
fn mode(meta: &Metadata) -> u32 {
    std::os::unix::fs::MetadataExt::mode(meta)
}
#[cfg(not(unix))]
fn mode(meta: &Metadata) -> u32 {
    if meta.is_symlink() {
        0o120000
    } else {
        0o100644
    }
}

/// One repository at one moment.
pub(crate) struct Shot {
    root: PathBuf,
    /// A repository of initd's own. Its index remembers what was read, so that only files
    /// that changed since are read again.
    cache: PathBuf,
    /// Keeps the contents that were read from being deleted during the turn.
    _used: fs::File,
    format: String,
    began: SystemTime,
    head: String,
    files: BTreeMap<String, Saved>,
    /// Files without a copy: why, and what tells whether they changed.
    left: BTreeMap<String, (&'static str, String)>,
    /// What else was there: ignored files, and folders that end with a slash.
    hidden: BTreeSet<String>,
    /// What files for keys hold here, also ignored ones, and files with the same content.
    keys: Keys,
}
impl Shot {
    fn hides(&self, name: &str) -> bool {
        let mut folders = name.match_indices('/').map(|(i, _)| &name[..=i]);
        self.hidden.contains(name) || folders.any(|folder| self.hidden.contains(folder))
    }
}

#[derive(Serialize, Deserialize)]
struct File {
    path: String,
    status: String,
    before: Option<Saved>,
    after: Option<Saved>,
    /// Why there is no copy.
    left: Option<String>,
    /// It is new here but was made before the turn, so it is not the agent's to remove.
    older: bool,
    /// Whether it was put back as it was before the reply.
    undone: bool,
}

/// What a reply changed in one repository. Both trees hold only the files that changed.
#[derive(Serialize, Deserialize)]
pub(crate) struct Repo {
    root: PathBuf,
    git: String,
    trees: [String; 2],
    files: Vec<File>,
    /// Folders that the reply or an undo made, which may go when they are empty again.
    made: BTreeSet<PathBuf>,
    /// Whether another commit was checked out afterwards.
    moved: bool,
    /// Whether a line that a file for keys had in any of the repositories is in none now.
    #[serde(default)]
    keys_changed: bool,
    /// Whether files are being put back. It stays when initd ends before that is done.
    busy: bool,
}

fn run(mut cmd: Command, input: &[u8]) -> Result<Vec<u8>> {
    let mut file = tempfile::tempfile()?;
    file.write_all(input)?;
    file.rewind()?;
    let limit = 64 * MB as usize;
    process::read_output(&mut cmd, 60, limit, file.into(), &AtomicBool::new(false))
}

/// Git for a repository of initd's own, with the person's folder as its files and none of
/// their settings.
fn command(dir: &Path, work: &Path, index: &str) -> Result<Command> {
    let mut cmd = trees::command(work)?;
    cmd.env("GIT_DIR", dir)
        .env("GIT_WORK_TREE", work)
        .env("GIT_INDEX_FILE", dir.join(index))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .args(["-c", "core.longpaths=true"]);
    Ok(cmd)
}
fn own(dir: &Path, work: &Path, index: &str, args: &[&str], input: &[u8]) -> Result<Vec<u8>> {
    let mut cmd = command(dir, work, index)?;
    cmd.args(args);
    run(cmd, input)
}

fn create(dir: &Path, format: &str, objects: &str) -> Result<()> {
    for folder in ["refs", "info", "objects/info", "objects/pack"] {
        fs::create_dir_all(dir.join(folder))?;
    }
    let config = match format {
        "sha1" => "[core]\nrepositoryformatversion = 0\n".into(),
        _ => {
            format!("[core]\nrepositoryformatversion = 1\n[extensions]\nobjectFormat = {format}\n")
        }
    };
    for (file, text) in [
        ("HEAD", "ref: refs/heads/none\n"),
        ("config", &config),
        // This file has the last word, whatever the project's .gitattributes say.
        (
            "info/attributes",
            "* -text !eol !filter !ident !working-tree-encoding\n",
        ),
        ("objects/info/alternates", objects),
    ] {
        fs::write(dir.join(file), text)?;
    }
    Ok(())
}

/// Reads files into an index and returns their object IDs.
fn read(
    cache: &Path,
    root: &Path,
    index: &str,
    args: &[&str],
    names: &[&str],
) -> Result<HashMap<String, String>> {
    let update = ["--add", "--remove", "--replace", "-z", "--stdin"];
    let args = [&["update-index"], args, &update].concat();
    own(cache, root, index, &args, names.join("\0").as_bytes())?;
    let rows = own(cache, root, index, &["ls-files", "-s", "-z"], &[])?;
    let rows = String::from_utf8(rows)?;
    let row = |row: &str| {
        let (info, name) = row.split_once('\t')?;
        Some((name.to_owned(), info.split(' ').nth(1)?.to_owned()))
    };
    Ok(rows.split_terminator('\0').filter_map(row).collect())
}

/// Reads a repository, or nothing when Git finds none here. No copy is made of what is in
/// `known`, or in a file for keys that is found here.
fn take(root: &Path, store: &Path, before: Option<&Shot>, known: &Keys) -> Result<Option<Shot>> {
    let began = SystemTime::now();
    let mut about = trees::command(root)?;
    about.args(["rev-parse", "--path-format=absolute"]);
    about.args(["--git-path", "objects", "--show-object-format"]);
    let Ok(about) = run(about, &[]) else {
        return Ok(None);
    };
    let about = String::from_utf8(about)?;
    let mut lines = about.lines();
    let (Some(objects), Some(format)) = (lines.next(), lines.next()) else {
        return Ok(None);
    };
    let id = <sha2::Sha256 as sha2::Digest>::digest(root.as_os_str().as_encoded_bytes());
    let cache = store.join(format!("{id:x}"));
    fs::create_dir_all(&cache)?;
    let used = fs::File::create(cache.join("used"))?;
    fs2::FileExt::lock_shared(&used)?;
    used.set_modified(began)?;
    let own_objects = cache.join("objects");
    fs::create_dir_all(&own_objects)?;
    let quoted = objects.replace('\\', r"\\").replace('"', "\\\"");
    let person = |args: &[&str], input: &[u8]| {
        let mut cmd = trees::command(root)?;
        // Even to list files Git writes trees when the index is sparse.
        cmd.env("GIT_OBJECT_DIRECTORY", &own_objects)
            .env("GIT_ALTERNATE_OBJECT_DIRECTORIES", format!("\"{quoted}\""))
            .args(args);
        run(cmd, input)
    };

    // Names that are not Unicode are left out in both readings.
    let list = |args: &[&str]| -> Result<BTreeSet<String>> {
        let bytes = person(
            &[&["ls-files", "-z", "--exclude-standard", "-o"], args].concat(),
            &[],
        )?;
        let names = bytes.split(|b| *b == 0).filter(|name| !name.is_empty());
        Ok(names
            .filter_map(|name| String::from_utf8(name.into()).ok())
            .collect())
    };
    let (names, ignored, head) = thread::scope(|s| {
        // A later reading only needs to know what was ignored at first.
        let ignored = s.spawn(|| match before {
            None => list(&["-i", "--directory"]),
            Some(_) => Ok(BTreeSet::new()),
        });
        let head = s.spawn(|| history::head(root));
        (list(&["-c"]), ignored.join(), head.join())
    });
    let mut names = names?;
    let ignored = ignored.ok().context("Git reader stopped")??;
    // Git also names folders that are not ignored but have only ignored files.
    let whole = |name: &&String| {
        let mut inside = ignored.range(name.to_string()..).skip(1);
        !name.ends_with('/') || !inside.next().is_some_and(|next| next.starts_with(*name))
    };
    let mut hidden: BTreeSet<String> = ignored.iter().filter(whole).cloned().collect();
    if let Some(before) = before {
        // Git can stop listing a file that is still there. A disk that ignores case also finds
        // one under the name that it had before.
        let listed: HashSet<_> = names.iter().map(|name| name.to_lowercase()).collect();
        let known = before.files.keys().chain(before.left.keys());
        names.extend(
            known
                .filter(|n| !listed.contains(&n.to_lowercase()))
                .cloned(),
        );
    }

    let mut keys = Keys::new();
    // Many files are empty.
    let mut add = |content: Option<_>| keys.extend(content.filter(|((size, _), _)| *size > 0));
    // Files for keys are often ignored. The agent can still move what is in them.
    for name in before.map_or(&hidden, |before| &before.hidden) {
        let file = root.join(name);
        let fits = |m: Metadata| m.is_file() && m.len() <= FILE_LIMIT && readable(&m);
        if holds_keys(name) && file.symlink_metadata().is_ok_and(fits) && !slides(&file) {
            add(content(&file));
        }
    }
    let mut files = BTreeMap::new();
    let mut left = BTreeMap::new();
    let mut folders = HashMap::new();
    for name in names {
        let file = root.join(&name);
        if name.ends_with('/') {
            hidden.insert(name);
            continue;
        }
        let parent = Path::new(&name).parent().unwrap_or(Path::new(""));
        if !real(root, parent, &mut folders) {
            continue;
        }
        let Ok(meta) = file.symlink_metadata() else {
            continue;
        };
        if meta.is_dir() {
            hidden.insert(name + "/");
        } else if meta.is_file() && meta.len() > FILE_LIMIT {
            left.insert(name, (LARGE, format!("{:?}", stamp(&file))));
        } else if meta.is_file() && !readable(&meta) {
            left.insert(name, (UNREADABLE, format!("{:?}", stamp(&file))));
        } else if meta.is_file() && holds_keys(&name) && !slides(&file) {
            let content = content(&file);
            let id = content.as_ref().map(|(id, _)| id);
            left.insert(name, (KEYS, format!("{} {id:?}", mode(&meta))));
            add(content);
        } else if meta.is_file() || meta.is_symlink() {
            let saved = Saved {
                oid: String::new(),
                mode: mode(&meta),
                #[cfg(unix)]
                inode: std::os::unix::fs::MetadataExt::ino(&meta),
            };
            files.insert(name, saved);
        }
    }
    // A disk that ignores case or accents finds one file under names that Git tells apart. Only
    // the name on disk counts. Otherwise the file would go together with its other name.
    let file = |name: &String| {
        #[cfg(unix)]
        {
            files[name].inode
        }
        #[cfg(not(unix))]
        {
            name.to_lowercase()
        }
    };
    let mut spellings = HashMap::<_, Vec<_>>::new();
    for name in files.keys() {
        spellings.entry(file(name)).or_default().push(name.clone());
    }
    for names in spellings.into_values().filter(|names| names.len() > 1) {
        let (real, other): (Vec<_>, Vec<_>) = names.into_iter().partition(|n| spelled(root, n));
        for name in other.iter().skip(real.is_empty().into()) {
            files.remove(name);
        }
    }

    // Other turns in this folder wait.
    let lock = fs::File::create(cache.join("lock"))?;
    fs2::FileExt::lock_exclusive(&lock)?;
    let shot = (|| -> Result<()> {
        for stale in ["index.lock", "copied.lock", "copied"] {
            let _ = fs::remove_file(cache.join(stale));
        }
        create(&cache, format, &format!("{objects}\n"))?;
        let names: Vec<_> = files.keys().map(String::as_str).collect();
        // Only IDs for now. Writing would also touch the person's objects.
        let ids = read(&cache, root, "index", &["--info-only"], &names)?;
        // Git reads a file again that is younger than the index. It compares whole seconds and
        // the size, so what is written while it reads could look like what it has read.
        if let Ok(index) = fs::File::options().write(true).open(cache.join("index")) {
            index.set_modified(began)?;
        }
        files.retain(|name, saved| {
            let id = ids.get(name);
            saved.oid = id.cloned().unwrap_or_default();
            id.is_some()
        });
        let mark = |saved: &Saved| format!("{} {}", saved.kind(), saved.oid);
        // What had no copy before the turn needs none now, unless it changed.
        for (name, was) in before.iter().flat_map(|b| &b.left) {
            if files.get(name).is_some_and(|s| mark(s) == was.1) {
                files.remove(name);
                left.insert(name.clone(), was.clone());
            }
        }
        let was = |name: &String| before.and_then(|b| Some(&b.files.get(name)?.oid));
        let fresh = files.iter().filter(|(name, s)| was(name) != Some(&s.oid));
        let ids: BTreeSet<_> = fresh.clone().map(|(_, s)| s.oid.as_str()).collect();
        let ids = ids.into_iter().collect::<Vec<_>>().join("\n");
        // What the person's repository has needs no copy.
        let mut check = trees::command(root)?;
        check.args(["cat-file", "--batch-check", "--buffer"]);
        let found = String::from_utf8(run(check, ids.as_bytes())?)?;
        let missing = found.lines().filter_map(|row| row.strip_suffix(" missing"));
        let missing: HashSet<_> = missing.collect();
        // The agent can have moved the content of a file for keys, also to where Git has it. An
        // undo that removed this could not bring that file back.
        let size = |name: &String| root.join(name).symlink_metadata().map_or(0, |m| m.len());
        let sizes: HashSet<_> = known
            .keys()
            .chain(keys.keys())
            .map(|(size, _)| *size)
            .collect();
        let same: Vec<_> = fresh
            .filter(|(_, s)| before.is_some() || missing.contains(&*s.oid))
            .filter(|(name, _)| sizes.contains(&size(name)))
            .filter_map(|(name, _)| Some((name.clone(), content(&root.join(name))?)))
            .filter(|(_, (id, _))| known.contains_key(id) || keys.contains_key(id))
            .collect();
        for (name, content) in same {
            let saved = files.remove(&name).unwrap_or_default();
            left.insert(name, (SAME, mark(&saved)));
            keys.extend([content]);
        }
        let mut copy: Vec<_> = files
            .iter()
            .filter(|(_, s)| missing.contains(&*s.oid))
            .collect();
        if copy.is_empty() {
            return Ok(());
        }
        let list = copy.iter().map(|(name, _)| name.as_str());
        let list = list.collect::<Vec<_>>().join("\0");
        let filters = person(&["check-attr", "-z", "--stdin", "filter"], list.as_bytes())?;
        let filters = String::from_utf8(filters)?;
        let filters: Vec<_> = filters.split('\0').collect();
        let filtered = filters
            .as_chunks()
            .0
            .iter()
            .filter_map(|[name, _, filter]| {
                (!matches!(*filter, "unspecified" | "unset" | "set")).then_some(*name)
            });
        let filtered: HashSet<_> = filtered.collect();
        copy.retain(|(name, _)| !filtered.contains(name.as_str()));
        // The smallest first, for as many copies as possible and the same ones each time.
        let copy = copy.into_iter().map(|(name, _)| (size(name), name.clone()));
        let mut copy: Vec<_> = copy.collect();
        let mut total = 0;
        copy.sort();
        let fit = copy.iter().take_while(|(size, _)| {
            total += size;
            total <= COPY_LIMIT
        });
        let many = copy.split_off(fit.count());
        let many = many.iter().map(|(_, name)| (name.as_str(), MANY));
        let filtered = filtered.into_iter().map(|name| (name, FILTERED));
        for (name, why) in filtered.chain(many) {
            let saved = files.remove(name).unwrap_or_default();
            left.insert(name.into(), (why, mark(&saved)));
        }
        copy.retain(|(_, name)| {
            let (folder, file) = files[name].oid.split_at(2);
            !own_objects.join(folder).join(file).exists()
        });
        let copy: Vec<_> = copy.iter().map(|(_, name)| name.as_str()).collect();
        // What is stored counts, in case a file was written again meanwhile.
        let mut ids = read(&cache, root, "copied", &[], &copy)?;
        for name in copy {
            match ids.remove(name) {
                Some(id) => files.get_mut(name).unwrap().oid = id,
                None => drop(files.remove(name)),
            }
        }
        Ok(())
    })();
    if shot.is_err() {
        // The next turn reads everything again.
        let _ = fs::remove_file(cache.join("index"));
    }
    shot?;
    Ok(Some(Shot {
        root: root.to_owned(),
        cache,
        _used: used,
        format: format.into(),
        began,
        head: head.ok().context("Git reader stopped")??,
        files,
        left,
        hidden,
        keys,
    }))
}

/// Whether a folder is reached without following a link.
fn real(root: &Path, folder: &Path, known: &mut HashMap<PathBuf, bool>) -> bool {
    let Some(parent) = folder.parent() else {
        return true;
    };
    if let Some(real) = known.get(folder) {
        return *real;
    }
    let is_dir = |m: Metadata| m.is_dir();
    let real = real(root, parent, known) && root.join(folder).symlink_metadata().is_ok_and(is_dir);
    known.insert(folder.to_owned(), real);
    real
}

/// Whether the disk has a file under exactly this name.
fn spelled(root: &Path, name: &str) -> bool {
    let mut parts = Path::new(name)
        .ancestors()
        .take_while(|p| *p != Path::new(""));
    parts.all(|part| {
        let folder = root.join(part.parent().unwrap_or(part));
        let mut entries = fs::read_dir(folder).into_iter().flatten().flatten();
        entries.any(|e| Some(&*e.file_name()) == part.file_name())
    })
}

/// One file that Git cannot open would end the whole reading.
#[cfg(unix)]
fn readable(meta: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: geteuid has no conditions and cannot fail.
    let (me, mode) = (unsafe { libc::geteuid() }, meta.mode());
    me == 0 || mode & if meta.uid() == me { 0o400 } else { 0o044 } != 0
}
#[cfg(not(unix))]
fn readable(_: &Metadata) -> bool {
    true
}

/// Does the work on a thread of its own. When that takes too long the caller goes on without
/// it. The thread still finishes, so that the next turn has less to read.
fn within<T: Send + 'static>(
    limit: Duration,
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || tx.send(work()));
    rx.recv_timeout(limit).ok()?.ok()
}

/// Reads the repositories in these folders before a turn.
pub(crate) fn begin(folders: &[PathBuf], store: &Path) -> Option<Vec<Shot>> {
    let (folders, store) = (folders.to_vec(), store.to_owned());
    within(limit(START, &store), move || shots(&folders, &store))
}

fn shots(folders: &[PathBuf], store: &Path) -> Result<Vec<Shot>> {
    let mut roots = BTreeSet::new();
    thread::scope(|s| {
        let mut tasks = vec![];
        for folder in folders {
            // A folder can also be a part of a repository.
            let part = folder.ancestors().skip(1).any(|p| p.join(".git").exists())
                && !folders.iter().any(|f| f != folder && folder.starts_with(f));
            for entry in walk(folder, |_| false).take(ENTRIES) {
                let root = entry.file_type().is_dir()
                    && (entry.path().join(".git").exists() || part && entry.depth() == 0);
                if root && roots.len() < 64 && roots.insert(entry.path().to_owned()) {
                    tasks.push(s.spawn(move || take(entry.path(), store, None, &Keys::new())));
                }
            }
        }
        let shots = tasks.into_iter().map(|t| t.join().ok().context("Stopped")?);
        shots.filter_map(Result::transpose).collect()
    })
}

/// Reads them again after the turn and keeps what changed, with the paths of those files.
pub(crate) fn finish(before: Vec<Shot>, store: &Path) -> Option<(Changes, Vec<PathBuf>)> {
    let store = store.to_owned();
    within(limit(END, &store), move || conclude(&before, &store))?
}

fn conclude(before: &[Shot], store: &Path) -> Result<Option<(Changes, Vec<PathBuf>)>> {
    let mut changes = Changes {
        id: uuid::Uuid::new_v4().to_string(),
        ..Default::default()
    };
    let dir = store.join(&changes.id);
    // A file can move from one repository to another.
    let keys: Keys = before.iter().flat_map(|shot| shot.keys.clone()).collect();
    let result = thread::scope(|s| {
        let tasks = before.iter().enumerate().map(|(n, shot)| {
            let (dir, keys) = (dir.join(n.to_string()), &keys);
            s.spawn(move || {
                // Agents make worktrees and take them away. The other folders still count.
                let Some(after) = take(&shot.root, store, Some(shot), keys)? else {
                    return anyhow::Ok((None, Keys::new()));
                };
                Ok((compare(shot, &after, &dir)?, after.keys))
            })
        });
        let tasks: Vec<_> = tasks.collect();
        let (mut repos, mut found) = (vec![], Keys::new());
        for task in tasks {
            let (changed, keys) = task.join().ok().context("Stopped")??;
            found.extend(keys);
            if let Some((repo, added, removed)) = changed {
                changes.files += repo.files.len();
                changes.added += added;
                changes.removed += removed;
                repos.push(repo);
            }
        }
        if repos.is_empty() {
            return Ok(None);
        }
        let lines = |keys: &Keys| keys.values().flatten().copied().collect::<Lines>();
        let changed = !lines(&keys).is_subset(&lines(&found));
        repos.iter_mut().for_each(|r| r.keys_changed = changed);
        save(&dir, &repos)?;
        let paths = paths(&repos);
        Ok(Some((changes, paths)))
    });
    if result.is_err() {
        let _ = fs::remove_dir_all(&dir);
    }
    result
}

fn compare(before: &Shot, after: &Shot, dir: &Path) -> Result<Option<(Repo, usize, usize)>> {
    let names = before.files.keys().chain(after.files.keys());
    let names = names.chain(before.left.keys()).chain(after.left.keys());
    let mut files = vec![];
    for name in names.collect::<BTreeSet<_>>() {
        let (old, new) = (before.files.get(name), after.files.get(name));
        let (was, is) = (before.left.get(name), after.left.get(name));
        let status = match (
            old.is_some() || was.is_some(),
            new.is_some() || is.is_some(),
        ) {
            (true, true) => "M",
            (true, false) => "D",
            // It was ignored before, so it is not clear what the reply did to it.
            (false, _) if before.hides(name) => continue,
            (false, _) => "A",
        };
        let left = was.or(is).map(|(why, _)| (*why).to_owned());
        let same = match (old, new) {
            _ if left.is_some() => was == is,
            (Some(old), Some(new)) => old.same(new),
            _ => false,
        };
        if !same {
            let older = |new: &Saved| {
                let from = |old: &Saved| {
                    #[cfg(unix)]
                    if old.inode == new.inode {
                        return true;
                    }
                    old.oid == new.oid
                };
                created(&after.root, name).is_some_and(|at| at < before.began)
                    && !before.files.values().any(from)
            };
            files.push(File {
                older: status == "A" && new.is_some_and(older),
                undone: false,
                path: name.clone(),
                status: status.into(),
                before: old.cloned(),
                after: new.cloned(),
                left,
            });
        }
    }
    if files.is_empty() {
        return Ok(None);
    }
    let work = &after.root;
    let kept = || files.iter().filter(|f| f.left.is_none());
    let ids = kept().flat_map(|f| [&f.before, &f.after]).flatten();
    let ids: BTreeSet<_> = ids.map(|s| s.oid.as_str()).collect();
    let ids = ids.into_iter().collect::<Vec<_>>().join("\n");
    create(dir, &after.format, "")?;
    let pack = dir.join("objects/pack/pack");
    let pack = pack.to_str().context("Git needs a Unicode path")?;
    let args = ["pack-objects", "-q", "--non-empty", pack];
    own(&after.cache, work, "index", &args, ids.as_bytes())?;
    let tree = |index: &str, side: fn(&File) -> &Option<Saved>| -> Result<String> {
        let row = |f: &File| {
            let saved = side(f).as_ref()?;
            Some(format!("{} {}\t{}\0", saved.kind(), saved.oid, f.path))
        };
        let rows: String = kept().filter_map(row).collect();
        let args = ["update-index", "-z", "--index-info"];
        own(dir, work, index, &args, rows.as_bytes())?;
        let id = own(dir, work, index, &["write-tree"], &[])?;
        Ok(String::from_utf8(id)?.trim().to_owned())
    };
    let trees = [tree("before", |f| &f.before)?, tree("after", |f| &f.after)?];
    let count = ["diff-tree", "-r", "--numstat", "--no-renames"];
    let count = [&count[..], &[&trees[0], &trees[1]]].concat();
    let count = String::from_utf8(own(dir, work, "before", &count, &[])?)?;
    let sum = |column| {
        // Binary files have a dash here.
        let cell = |row: &str| row.split('\t').nth(column)?.parse::<usize>().ok();
        count.lines().filter_map(cell).sum()
    };
    let (added, removed) = (sum(0), sum(1));
    let new = files.iter().filter(|f| f.before.is_none());
    let folders = new.flat_map(|f| undo::above(Path::new(&f.path)));
    let made = folders.filter(|name| created(work, name).is_some_and(|at| at >= before.began));
    let made = made.map(Path::to_owned).collect();
    let repo = Repo {
        root: work.clone(),
        made,
        moved: before.head != after.head,
        keys_changed: false,
        busy: false,
        git: dir.file_name().unwrap().to_string_lossy().into(),
        trees,
        files,
    };
    Ok(Some((repo, added, removed)))
}

/// When a file or folder was made, where the disk knows.
fn created(root: &Path, name: impl AsRef<Path>) -> Option<SystemTime> {
    root.join(name).symlink_metadata().ok()?.created().ok()
}

fn save(dir: &Path, repos: &[Repo]) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(&mut file, repos)?;
    file.as_file().sync_all()?;
    file.persist(dir.join("changes.json"))?;
    Ok(())
}

fn folder(store: &Path, id: &str) -> Result<PathBuf> {
    ensure!(uuid::Uuid::parse_str(id).is_ok(), "Invalid reply");
    Ok(store.join(id))
}

pub(crate) fn open(store: &Path, id: &str) -> Result<Vec<Repo>> {
    let Ok(bytes) = fs::read(folder(store, id)?.join("changes.json")) else {
        bail!("initd deleted its copies for this reply, so its changes cannot be shown any more.")
    };
    Ok(serde_json::from_slice(&bytes)?)
}

/// ExFAT, FAT and many network disks give every file the same mode. After a move there it
/// would look as if somebody had changed them all.
#[cfg(unix)]
fn only_mode(root: &Path) -> Result<Option<u32>> {
    use std::os::unix::fs::PermissionsExt;
    let probe = tempfile::NamedTempFile::new_in(root)?;
    let given = |wanted| -> Result<u32> {
        // Such a disk may refuse this, or accept it and do nothing.
        let _ = (probe.as_file()).set_permissions(fs::Permissions::from_mode(wanted));
        Ok(mode(&probe.path().symlink_metadata()?))
    };
    let one = given(0o600)?;
    Ok((one == given(0o755)?).then_some(one))
}

/// The files of a reply are in another folder now, exactly as they were.
pub(crate) fn relocate(store: &Path, id: &str, from: &Path, to: &Path) -> Result<()> {
    let _busy = PUT_BACK.lock();
    let mut repos = open(store, id)?;
    let mut changed = false;
    for repo in &mut repos {
        let root = crate::model::follow(&repo.root, from, to);
        if root == repo.root {
            continue;
        }
        changed = true;
        repo.root = root;
        #[cfg(unix)]
        if let Ok(Some(mode)) = only_mode(&repo.root) {
            let files = repo.files.iter_mut();
            let sides = files.flat_map(|file| [&mut file.before, &mut file.after]);
            for saved in sides.flatten().filter(|saved| saved.kind() != "120000") {
                saved.mode = mode;
            }
        }
    }
    if changed {
        save(&folder(store, id)?, &repos)?;
    }
    Ok(())
}

/// Every file with its repository, in the order they are listed.
fn all(repos: &[Repo]) -> impl Iterator<Item = (&Repo, &File)> {
    repos
        .iter()
        .flat_map(|r| r.files.iter().map(move |f| (r, f)))
}

/// Status and name of each file. With several repositories the name begins with the folder.
pub(crate) fn rows(repos: &[Repo]) -> Vec<(String, String)> {
    let name = |r: &Repo| r.root.file_name().unwrap_or_default().to_owned();
    let folder = |r: &Repo| match repos.iter().filter(|o| name(o) == name(r)).count() {
        _ if repos.len() == 1 => PathBuf::new(),
        1 => name(r).into(),
        _ => r.root.clone(),
    };
    all(repos)
        .map(|(r, f)| (f.status.clone(), folder(r).join(&f.path)))
        .map(|(status, path)| (status, slashes(&path)))
        .collect()
}

/// Where every file is, or was.
pub(crate) fn paths(repos: &[Repo]) -> Vec<PathBuf> {
    all(repos).map(|(r, f)| r.root.join(&f.path)).collect()
}
pub(crate) fn path(repos: &[Repo], n: usize) -> PathBuf {
    let (repo, file) = all(repos).nth(n).unwrap();
    repo.root.join(&file.path)
}
/// The repository of a file, and the path in it with slashes.
pub(crate) fn file(repos: &[Repo], n: usize) -> (&Path, String) {
    let (repo, file) = all(repos).nth(n).unwrap();
    (&repo.root, slashes(Path::new(&file.path)))
}
/// A backslash is part of the name everywhere but on Windows.
fn slashes(path: &Path) -> String {
    let path = path.to_string_lossy();
    if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.into_owned()
    }
}

/// The files that can be undone, or with `redo` those that were.
pub(crate) fn open_ends(repos: &[Repo], redo: bool) -> BTreeSet<usize> {
    let files = all(repos).enumerate();
    let files = files.filter(|(_, (_, f))| f.undone == redo && f.left.is_none() && !f.older);
    files.map(|(n, _)| n).collect()
}
/// Whether a line that a file for keys had before the reply is not in such a file any more.
pub(crate) fn keys_changed(repos: &[Repo]) -> bool {
    repos.iter().any(|r| r.keys_changed)
}
pub(crate) fn moved(repos: &[Repo]) -> bool {
    repos.iter().any(|r| r.moved)
}
/// Whether an undo was cut short, or is still at work.
pub(crate) fn busy(repos: &[Repo]) -> bool {
    repos.iter().any(|r| r.busy)
}
pub(crate) fn roots(repos: &[Repo]) -> Vec<PathBuf> {
    repos.iter().map(|r| r.root.clone()).collect()
}

/// The lines to show for one of the files.
pub(crate) fn lines(
    store: &Path,
    id: &str,
    repos: &[Repo],
    n: usize,
) -> Result<Vec<super::patch::Row>> {
    let (repo, file) = all(repos).nth(n).context("No longer listed")?;
    if let Some(why) = &file.left {
        return Ok(vec![super::patch::Row::note(why)]);
    }
    super::patch::between(&folder(store, id)?.join(&repo.git), &repo.trees, &file.path)
}

/// An undo needs its copies until it is done, and the way back after that.
static PUT_BACK: Mutex<()> = Mutex::new(());

/// Deletes copies that are a month old, and the oldest once all take over a gigabyte.
/// What a repository was read into starts anew when it has grown large.
pub(crate) fn prune(store: &Path) {
    let _busy = PUT_BACK.lock();
    let mut kept = vec![];
    for entry in fs::read_dir(store).into_iter().flatten().flatten() {
        let files = walkdir::WalkDir::new(entry.path()).into_iter().flatten();
        let files = files.filter_map(|e| e.metadata().ok());
        let (used, size) = files.fold((SystemTime::UNIX_EPOCH, 0), |(used, size), m| {
            (used.max(m.modified().unwrap_or(used)), size + m.len())
        });
        kept.push((used, size, entry.path()));
    }
    kept.sort_by(|a, b| b.cmp(a));
    let mut total = 0;
    for (used, size, path) in kept {
        total += size;
        let old = used.elapsed().is_ok_and(|age| age > KEEP);
        let lock = fs::File::open(path.join("used")).ok();
        let large = size > 2 * COPY_LIMIT && lock.is_some();
        let free = |lock| fs2::FileExt::try_lock_exclusive(lock).is_ok();
        let free = lock.as_ref().is_none_or(free);
        if free && (total > STORE_LIMIT || old || large) {
            let _ = fs::remove_dir_all(path);
        }
    }
}
