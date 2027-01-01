//! Saved-file code intelligence. The UI owns each session's index. All consumers
//! query the same immutable snapshot, with no repository writes or source cache.
mod activity;
pub(crate) mod lifetime;
mod parse;
mod query;
#[cfg(test)]
mod tests;
#[cfg(any(windows, target_os = "macos"))]
mod tool;

pub(crate) use activity::{Activity, HISTORY, Lookup};
pub(crate) use query::{Mode, Results};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime},
};
#[cfg(any(windows, target_os = "macos"))]
pub(crate) use tool::{Grant, Sharing, tools};

const MAX_FILE: u64 = 1024 * 1024;
const MAX_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ITEMS: usize = 500_000;
const MAX_FILES: usize = 8_000;

pub(crate) fn supported(path: &Path) -> bool {
    parse::language(path).is_some()
}

fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 160
        && s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '$'))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Definition(&'static str),
    Reference,
    Call,
}

struct Item {
    name: Arc<str>,
    role: Role,
    owner: Option<Arc<str>>,
    line: usize,
    end: usize,
    test: bool,
}

struct Parsed {
    digest: [u8; 32],
    items: Vec<Item>,
    partial: bool,
}

struct Source {
    path: PathBuf,
    folder: usize,
    modified: Option<SystemTime>,
    size: u64,
    parsed: Arc<Parsed>,
}

#[derive(Default, Clone)]
pub(crate) struct FolderStats {
    pub files: usize,
    pub definitions: usize,
}

#[derive(Default)]
pub(crate) struct Index {
    pub folder_stats: Vec<FolderStats>,
    files: Vec<Source>,
    // Coordinates in files and Parsed::items. Only one reverse lookup per name.
    by_name: BTreeMap<Arc<str>, Vec<(usize, usize)>>,
    pub definitions: usize,
    pub partial: usize,
    pub limited: bool,
    pub parsed: usize,
    pub elapsed: Duration,
    pub folders: Vec<PathBuf>,
}

fn read_source(
    path: &Path,
    relative: &Path,
    folder: usize,
    previous: Option<&Source>,
    quick: bool,
) -> Option<(Source, bool)> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE || crate::model::normalise(path).ok()? != path {
        return None;
    }
    let modified = meta.modified().ok();
    let source = |parsed| Source {
        path: path.to_owned(),
        folder,
        modified,
        size: meta.len(),
        parsed,
    };
    if quick
        && modified.is_some()
        && let Some(old) = previous.filter(|old| old.modified == modified && old.size == meta.len())
    {
        return Some((source(old.parsed.clone()), false));
    }
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 != meta.len()
        || bytes.contains(&0)
        || std::str::from_utf8(&bytes).is_err()
    {
        return None;
    }
    let digest: [u8; 32] = Sha256::digest(&bytes).into();
    if let Some(old) = previous.filter(|old| old.parsed.digest == digest) {
        return Some((source(old.parsed.clone()), false));
    }
    let (items, partial) = parse::extract(relative, &bytes)?;
    Some((
        source(Arc::new(Parsed {
            digest,
            items,
            partial,
        })),
        true,
    ))
}

impl Index {
    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    #[cfg(test)]
    fn scan(
        folders: &[PathBuf],
        previous: Option<&Self>,
        quick: bool,
        stop: &AtomicBool,
    ) -> Option<Self> {
        Self::counted(folders, previous, quick, stop, &AtomicUsize::default())
    }

    /// `done` is the number of files so far, for those who watch.
    fn counted(
        folders: &[PathBuf],
        previous: Option<&Self>,
        quick: bool,
        stop: &AtomicBool,
        done: &AtomicUsize,
    ) -> Option<Self> {
        let start = Instant::now();
        let old: HashMap<_, _> = previous
            .into_iter()
            .flat_map(|idx| &idx.files)
            .map(|s| (s.path.as_path(), s))
            .collect();
        let mut index = Index {
            folders: folders.to_vec(),
            folder_stats: vec![FolderStats::default(); folders.len()],
            ..Self::default()
        };
        let mut bytes = 0;
        let mut items = 0;
        let mut visited = 0;
        'folders: for (folder, root) in folders.iter().enumerate() {
            if crate::model::normalise(root).as_deref().ok() != Some(root) || !root.is_dir() {
                index.partial += 1;
                continue;
            }
            // Rules of plain folders count too, but without this flag the
            // walker also applies rules from outside the repository.
            let in_repo = root.ancestors().any(|dir| dir.join(".git").exists());
            let walker = ignore::WalkBuilder::new(root)
                .require_git(in_repo)
                .follow_links(false)
                .max_depth(Some(40))
                .sort_by_file_name(|a, b| a.cmp(b))
                .filter_entry(|e| {
                    e.depth() == 0
                        || !matches!(
                            e.file_name().to_str(),
                            Some(
                                "target"
                                    | "node_modules"
                                    | "dist"
                                    | "vendor"
                                    | "DerivedData"
                                    | "build"
                                    | "__pycache__"
                                    | "venv"
                                    | "coverage"
                            )
                        )
                })
                .build();
            for entry in walker {
                if stop.load(Ordering::Relaxed) {
                    return None;
                }
                visited += 1;
                if visited > 80_000
                    || index.files.len() >= MAX_FILES
                    || start.elapsed() > Duration::from_secs(60)
                {
                    index.limited = true;
                    break 'folders;
                }
                let Ok(entry) = entry else {
                    index.partial += 1;
                    continue;
                };
                let path = entry.path();
                if !entry.file_type().is_some_and(|t| t.is_file())
                    || !supported(path)
                    || path
                        .file_name()
                        .is_some_and(|p| p.to_string_lossy().contains(".min."))
                {
                    continue;
                }
                let Ok(relative) = path.strip_prefix(root) else {
                    continue;
                };
                let Some((source, fresh)) =
                    read_source(path, relative, folder, old.get(path).copied(), quick)
                else {
                    index.partial += 1;
                    continue;
                };
                bytes += source.size;
                items += source.parsed.items.len();
                if bytes > MAX_BYTES || items > MAX_ITEMS {
                    index.limited = true;
                    break 'folders;
                }
                index.parsed += usize::from(fresh);
                index.partial += usize::from(source.parsed.partial);
                index.files.push(source);
                done.store(index.files.len(), Ordering::Relaxed);
            }
        }
        for (f, src) in index.files.iter().enumerate() {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            let stats = &mut index.folder_stats[src.folder];
            stats.files += 1;
            for (i, item) in src.parsed.items.iter().enumerate() {
                if matches!(item.role, Role::Definition(_)) {
                    stats.definitions += 1;
                    index.definitions += 1;
                }
                index
                    .by_name
                    .entry(item.name.clone())
                    .or_default()
                    .push((f, i));
            }
        }
        index.elapsed = start.elapsed();
        Some(index)
    }
}

#[derive(Default)]
struct State {
    activity: Arc<Activity>,
    lifetime: lifetime::Recorder,
    index: Option<Arc<Index>>,
    busy: bool,
}
type Shared = Arc<Mutex<State>>;

/// A bounded wake-up queue coalesces refreshes. No UI or provider thread does
/// filesystem work or waits for a parser. Dropping the owner cancels the scan.
pub(crate) struct Service {
    pub folders: Vec<PathBuf>,
    state: Shared,
    refresh: mpsc::SyncSender<()>,
    stop: Arc<AtomicBool>,
    done: Arc<AtomicUsize>,
    #[cfg(any(windows, target_os = "macos"))]
    pub sharing: Option<Sharing>,
}

impl Service {
    #[cfg(test)]
    pub fn start(folders: Vec<PathBuf>, ctx: eframe::egui::Context) -> std::io::Result<Self> {
        Self::tracked(folders, ctx, Default::default())
    }

    pub fn tracked(
        folders: Vec<PathBuf>,
        ctx: eframe::egui::Context,
        lifetime: lifetime::Recorder,
    ) -> std::io::Result<Self> {
        let (refresh, rx) = mpsc::sync_channel(1);
        let service = Self {
            folders,
            state: Arc::new(Mutex::new(State {
                lifetime,
                ..Default::default()
            })),
            refresh,
            stop: Arc::default(),
            done: Arc::default(),
            #[cfg(any(windows, target_os = "macos"))]
            sharing: None,
        };
        let state = service.state.clone();
        let roots = service.folders.clone();
        let stop = service.stop.clone();
        let done = service.done.clone();
        std::thread::Builder::new()
            .name("code index".into())
            .stack_size(4 * 1024 * 1024)
            .spawn(move || {
                let mut quick = false;
                loop {
                    let previous = {
                        let mut state = state.lock().unwrap();
                        state.busy = true;
                        state.index.clone()
                    };
                    let old = previous.as_deref();
                    let Some(index) = Index::counted(&roots, old, quick, &stop, &done) else {
                        break;
                    };
                    let changed = previous.as_ref().is_none_or(|old| {
                        index.parsed > 0
                            || index.files.len() != old.files.len()
                            || index.partial != old.partial
                            || index.limited != old.limited
                    });
                    {
                        let mut state = state.lock().unwrap();
                        Arc::make_mut(&mut state.activity).scanned(&index, changed);
                        if changed {
                            state.lifetime.updated(state.activity.updated.unwrap());
                        }
                        if changed || !quick {
                            state.index = Some(Arc::new(index));
                        }
                        state.busy = false;
                    }
                    drop(previous);
                    if changed || !quick {
                        ctx.request_repaint();
                    }
                    quick = match rx.recv_timeout(Duration::from_secs(30)) {
                        Ok(()) => false,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => true,
                    };
                }
            })?;
        Ok(service)
    }

    pub fn refresh(&self) {
        let _ = self.refresh.try_send(());
    }

    /// The files read so far, while there is no index yet.
    pub fn starting(&self) -> Option<usize> {
        let first = self.state.lock().unwrap().index.is_none();
        first.then(|| self.done.load(Ordering::Relaxed))
    }

    pub fn snapshot(&self) -> (Option<Arc<Index>>, bool) {
        let state = self.state.lock().unwrap();
        (state.index.clone(), state.busy)
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub fn share(&mut self, enabled: bool) {
        self.sharing = enabled.then(|| Sharing::new(self.state.clone()));
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
