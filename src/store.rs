mod journal;
mod legacy;
#[cfg(windows)]
mod privacy;
pub(crate) mod skills;
use crate::{
    model::{Provider, Route, Schedule, Session},
    news::News,
};
use anyhow::{Context, Result, ensure};
use fs2::FileExt;
use journal::{append_log, log_path, push_row, read_log};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{BufReader, Write},
    path::{Path, PathBuf},
    sync::mpsc,
};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum Scheme {
    System,
    Light,
    #[default]
    Dark,
}

/// When the system's notifications tell of something.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum Notify {
    #[default]
    Never,
    /// While the user works in another app.
    Away,
    /// Also of other chats while initd is in front.
    Others,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemePair {
    pub name: String,
    pub light: [u8; 3],
    pub dark: [u8; 3],
    pub accent: [u8; 3],
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub scheme: Scheme,
    pub theme: usize,
    pub glow: u8,
    pub width: u16,
    pub reduce_motion: bool,
    pub chat_size: u8,
    pub code_size: u8,
    pub thumbnails: bool,
    pub agents: bool,
    pub keep_details: bool,
    pub reply_suggestions: bool,
    pub alerts: bool,
    /// When the system's notifications tell of a chat that finished, and of
    /// one that asks something. None is a profile from before the choice.
    #[serde(default)]
    pub notify_done: Option<Notify>,
    #[serde(default)]
    pub notify_asks: Option<Notify>,
    /// Whether they name the chat, which can show on the locked screen.
    pub notify_names: bool,
    pub notify_sound: bool,
    pub keep_awake: bool,
    /// Percent of the standard interface size, independent of display DPI.
    #[serde(rename = "interface_scale", alias = "scale")]
    pub scale: u8,
    /// Wheel and trackpad scrolling, in percent of the system's own speed.
    pub scroll: u16,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            scheme: Scheme::Dark,
            theme: 0,
            glow: 100,
            width: 840,
            reduce_motion: false,
            chat_size: 15,
            code_size: 13,
            thumbnails: true,
            agents: true,
            keep_details: true,
            reply_suggestions: false,
            alerts: true,
            notify_done: Some(Notify::Away),
            notify_asks: Some(Notify::Away),
            notify_names: false,
            notify_sound: true,
            keep_awake: true,
            scale: 100,
            scroll: 100,
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionTemplate {
    pub name: String,
    pub color: Option<[u8; 3]>,
    pub folders: Vec<PathBuf>,
    /// Source roots only. A template never reuses a generated checkout.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub worktrees: Vec<PathBuf>,
}

/// A command that the person typed for a project folder.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct ProjectCommand {
    pub folder: PathBuf,
    pub command: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub new_worktrees: NewWorktrees,
}

/// Whether a command sets up the worktrees made from its folder.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum NewWorktrees {
    #[default]
    Ignore,
    Ask,
    /// The person agreed to this very text. A change of the text asks again.
    Always,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum SearchEngine {
    #[default]
    System,
    Google,
    DuckDuckGo,
    Bing,
    Yahoo,
    Ecosia,
    Brave,
}

/// Ads and trackers in the built-in browser.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Debug)]
pub struct Blocking {
    pub on: bool,
    /// The sites where nothing is blocked.
    #[serde(default)]
    pub allowed: std::collections::BTreeSet<String>,
}
impl Default for Blocking {
    fn default() -> Self {
        Self {
            on: true,
            allowed: Default::default(),
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Desk {
    #[serde(default)]
    pub search_engine: SearchEngine,
    #[serde(default)]
    pub session_cookies: bool,
    /// Agents may read pages from this computer without a question.
    #[serde(default)]
    pub local_pages: bool,
    #[serde(default)]
    pub blocking: Blocking,
    #[serde(default)]
    pub appearance: Appearance,
    #[serde(default)]
    pub themes: Vec<ThemePair>,
    #[serde(default)]
    pub default_route: Option<Route>,
    #[serde(default)]
    pub defaults: [Option<crate::model::Profile>; 2],
    #[serde(default)]
    pub session_templates: Vec<SessionTemplate>,
    #[serde(default)]
    pub commands: Vec<ProjectCommand>,
    pub sessions: Vec<Session>,
    pub active: usize,
    #[serde(default)]
    pub open_tabs: Vec<usize>,
    pub schedules: Vec<Schedule>,
    pub news: News,
    #[serde(default)]
    pub macros: [std::collections::BTreeMap<String, String>; 2],
    #[serde(default)]
    pub skills: skills::Skills,
    #[serde(default)]
    pub favorite_models: [std::collections::BTreeSet<String>; 2],
    #[serde(default)]
    pub freehand_models: [std::collections::BTreeSet<String>; 2],
    #[serde(default)]
    pub prices: crate::usage::prices::Prices,
    /// What the person said about the Git hosts that initd does not know.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<crate::workspace::host::Saved>,
}
impl Default for Desk {
    fn default() -> Self {
        Self {
            session_templates: vec![],
            commands: vec![],
            sessions: vec![Session::new(vec![], Route::Single(Provider::Claude))],
            appearance: Appearance::default(),
            search_engine: SearchEngine::default(),
            session_cookies: false,
            local_pages: false,
            blocking: Blocking::default(),
            themes: vec![],
            default_route: None,
            defaults: Default::default(),
            active: 0,
            open_tabs: vec![0],
            schedules: vec![],
            news: News::default(),
            macros: Default::default(),
            skills: Default::default(),
            favorite_models: Default::default(),
            freehand_models: Default::default(),
            prices: Default::default(),
            hosts: vec![],
        }
    }
}
impl Desk {
    pub fn show_session(&mut self, index: usize) {
        self.active = index;
        if !self.open_tabs.contains(&index) {
            self.open_tabs.push(index);
        }
    }

    pub fn folders_locked(&self, index: usize) -> bool {
        let s = &self.sessions[index];
        !s.history.is_empty()
            || !s.queue.is_empty()
            || s.interrupted
            || s.background.contains(&true)
            || s.threads
                .iter()
                .chain(&s.freehand_threads)
                .any(|t| t.id.is_some())
            || self.schedules.iter().any(|a| a.session == s.id)
    }
    pub fn session(&self) -> &Session {
        &self.sessions[self.active]
    }
    pub fn session_mut(&mut self) -> &mut Session {
        &mut self.sessions[self.active]
    }

    // Snapshot once for preview, queue and automation. The empty ID is the
    // provider's CLI default, separate from any explicitly selected model.
    pub fn chat_order(&self, s: &Session) -> crate::model::Order {
        self.order_on(s, s.order.route)
    }

    /// The same for a prompt to another provider than the one of the chat.
    pub fn order_on(&self, s: &Session, route: Route) -> crate::model::Order {
        let mut order = self.skills.order(s);
        order.route = route;
        for p in crate::model::BOTH {
            let i = p as usize;
            let profile = &mut order.profiles[i];
            profile.freehand_meter.clear();
            profile.freehand = self.freehand_models[i].contains(&profile.model);
            if profile.freehand && order.route == Route::Single(p) {
                profile.freehand_meter = s.freehand_meter(p);
            }
        }
        order
    }

    pub fn new_session(&mut self, same: bool) {
        let s = self.session();
        let dirs = if same { s.folders.clone() } else { vec![] };
        let mut next = Session::new(dirs, self.default_route.unwrap_or(s.order.route));
        for p in crate::model::BOTH {
            let i = p as usize;
            let profile = &mut next.order.profiles[i];
            if let Some(saved) = &self.defaults[i] {
                profile.model.clone_from(&saved.model);
                profile.effort.clone_from(&saved.effort);
                profile.fast = saved.fast;
                if saved.safe_default(p) {
                    profile.mode.clone_from(&saved.mode);
                }
            } else {
                profile.model.clone_from(&s.order.profiles[i].model);
                profile.effort.clone_from(&s.order.profiles[i].effort);
            }
        }
        self.sessions.push(next);
        self.active = self.sessions.len() - 1;
    }
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
struct Cursor {
    rows: usize,
    bytes: u64,
}

#[derive(Default, Serialize, Deserialize)]
struct Snapshot<T> {
    #[serde(flatten)]
    desk: T,
    #[serde(default)]
    history_index: Cursors,
    #[serde(default)]
    usage_index: Cursors,
}

/// Everything one save writes, so that a thread can do it without the desk.
#[derive(Default)]
struct Batch {
    /// Large tool results and their files. A row names them, so they go first.
    results: Vec<(PathBuf, String)>,
    /// New rows of a log, and where the last published index says it ends.
    logs: Vec<(PathBuf, Vec<u8>, u64)>,
    index: Vec<u8>,
}

impl Batch {
    fn append(&mut self, path: PathBuf, rows: Vec<u8>, count: usize, last: Cursor) -> Cursor {
        let bytes = last.bytes + rows.len() as u64;
        self.logs.push((path, rows, last.bytes));
        Cursor {
            rows: last.rows + count,
            bytes,
        }
    }

    fn write(self, dir: &Path, writer: &mut IndexWriter) -> Result<()> {
        for (path, text) in self.results {
            journal::write_result(dir, &path, &text)?;
        }
        for (path, rows, committed) in self.logs {
            append_log(&path, &rows, committed)?;
        }
        writer.publish(dir, &self.index)
    }
}

/// Where the logs of each session end.
type Cursors = HashMap<String, Cursor>;

/// A save under way on its own thread, and where the logs end once it is done.
struct Saving {
    done: mpsc::Receiver<(IndexWriter, Result<()>)>,
    next: [Cursors; 2],
}

pub struct Store {
    pub dir: PathBuf,
    pub media: PathBuf,
    history_index: Cursors,
    usage_index: Cursors,
    writer: IndexWriter,
    saving: Option<Saving>,
    pub(crate) code_usage: crate::intelligence::lifetime::Ledger,
    _lock: ProfileLock,
}

// A child between fork and exec can hold an inherited descriptor. Explicitly
// unlock on every exit path, including a failed index read before Store exists.
struct ProfileLock(File);

impl ProfileLock {
    fn acquire(dir: &Path) -> Result<Self> {
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join("session.lock"))?;
        lock.try_lock_exclusive().context("initd is already open")?;
        Ok(Self(lock))
    }
}

impl Drop for ProfileLock {
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.0);
    }
}

impl Store {
    pub fn path() -> Result<PathBuf> {
        let base = directories::ProjectDirs::from("dev", "initd", "initd-rust")
            .context("No application data folder")?;
        Ok(base.data_local_dir().to_owned())
    }
    pub fn open(dir: PathBuf) -> Result<(Self, Desk)> {
        Self::open_index(dir, false)
    }

    /// Export inert, human-readable content only. Never activate a stale workflow,
    /// schedule, queue or login, and never truncate the live journal to an old cursor.
    pub fn export_previous(dir: PathBuf) -> Result<PathBuf> {
        let (store, desk) = Self::open_index(dir, true)?;
        let mut file = tempfile::NamedTempFile::new_in(&store.dir)?;
        let sessions: Vec<_> = desk
            .sessions
            .iter()
            .map(|s| {
                let (draft, history) = (&s.draft, &s.history);
                (&s.title, &s.folders, draft, history, &s.queue, &s.comments)
            })
            .collect();
        serde_json::to_writer_pretty(&mut file, &sessions)?;
        file.as_file().sync_all()?;
        let path = store
            .dir
            .join(format!("recovered-{}.json", uuid::Uuid::new_v4()));
        file.persist_noclobber(&path)?;
        Ok(path)
    }

    fn open_index(dir: PathBuf, previous: bool) -> Result<(Self, Desk)> {
        #[cfg(windows)]
        privacy::protect(&dir).context("Cannot secure the private initd profile")?;
        let media = dir.join("media");
        fs::create_dir_all(&media)?;
        let media = crate::model::normalise(&media)?;
        fs::create_dir_all(dir.join("history"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        }
        let lock = ProfileLock::acquire(&dir)?;
        Self::read_locked(dir, media, lock, previous)
    }

    fn read_locked(
        dir: PathBuf,
        media: PathBuf,
        lock: ProfileLock,
        previous: bool,
    ) -> Result<(Self, Desk)> {
        let path = dir.join(if previous {
            "sessions.previous.json"
        } else {
            "sessions.json"
        });
        if previous {
            ensure!(
                path.is_file(),
                "No previous session checkpoint is available"
            );
        } else if !path.try_exists()? {
            ensure!(
                !dir.join("sessions.previous.json").try_exists()?,
                "Session index missing. Preserve this folder and recover the previous checkpoint."
            );
        }
        let Snapshot {
            mut desk,
            history_index,
            usage_index,
        }: Snapshot<Desk> = if path.try_exists()? {
            legacy::read(BufReader::new(File::open(&path)?)).with_context(|| {
                format!("Cannot read {}. The original is unchanged.", path.display())
            })?
        } else {
            Snapshot::default()
        };
        ensure!(desk.active < desk.sessions.len(), "Invalid session index");
        let mut seen = HashSet::new();
        desk.open_tabs
            .retain(|&i| i < desk.sessions.len() && seen.insert(i));
        desk.show_session(desk.active);
        let mut ids = HashSet::new();
        for s in &mut desk.sessions {
            ensure!(ids.insert(s.id.clone()), "Duplicate session ID");
            let file = log_path(&dir, &s.id)?;
            if let Some(cursor) = history_index.get(&s.id) {
                read_log(&file, &mut s.history, *cursor).with_context(|| {
                    format!("Cannot read {}. The original is unchanged.", file.display())
                })?;
            }
            if let Some(cursor) = usage_index.get(&s.id) {
                read_log(
                    &file.with_extension("usage.jsonl"),
                    &mut s.ledger.records,
                    *cursor,
                )?;
            }
            s.unconfirmed_steer();
            if s.interrupted {
                s.note(
                    "Interrupted before completion. Check the files before continuing.",
                    true,
                );
                s.finish(false);
            }
            for p in crate::model::BOTH {
                if std::mem::take(&mut s.background[p as usize]) {
                    for child in &mut s.subsessions {
                        if child.provider == p && crate::model::agent_active(&child.status) {
                            child.status = "interrupted".into();
                        }
                    }
                    s.note(format!("{} background work was interrupted. Check the files before continuing.", p.name()), true);
                    s.paused = true;
                }
            }
            // Persist queued drafts, but never silently submit old work on restart.
            if !s.queue.is_empty() {
                s.paused = true;
            }
            let mut reset = false;
            for order in
                std::iter::once(&mut s.order).chain(s.queue.iter_mut().map(|p| &mut p.order))
            {
                for p in crate::model::BOTH {
                    let profile = &mut order.profiles[p as usize];
                    if profile.unrestricted() {
                        profile.mode = p.modes()[0].0.into();
                        reset = true;
                    }
                }
            }
            if reset {
                s.note(
                    "Reset unrestricted permissions to Ask first, including queued prompts.",
                    false,
                );
            }
        }
        Ok((
            Self {
                code_usage: crate::intelligence::lifetime::Ledger::open(&dir),
                dir,
                media,
                history_index,
                usage_index,
                writer: IndexWriter::default(),
                saving: None,
                _lock: lock,
            },
            desk,
        ))
    }

    #[cfg(test)]
    pub fn hold_publication(&mut self) -> (mpsc::Receiver<()>, mpsc::Sender<()>) {
        let (ready, entered) = mpsc::channel();
        let (resume, wait) = mpsc::channel();
        self.writer.gate = Some((ready, wait));
        (entered, resume)
    }

    /// How many messages of a session are on disk.
    pub fn saved_rows(&self, id: &str) -> usize {
        self.history_index.get(id).map_or(0, |c| c.rows)
    }

    /// What a save has to write to catch up with the desk, and where the logs end after it.
    fn batch(&self, desk: &mut Desk) -> Result<(Batch, [Cursors; 2])> {
        let mut batch = Batch::default();
        let mut history_index = self.history_index.clone();
        let mut usage_index = self.usage_index.clone();
        let keep = desk.appearance.keep_details;
        for s in &mut desk.sessions {
            let last = usage_index.get(&s.id).copied().unwrap_or_default();
            ensure!(
                s.ledger.records.len() >= last.rows,
                "Usage changed unexpectedly"
            );
            let new = &s.ledger.records[last.rows..];
            if !new.is_empty() {
                let mut rows = vec![];
                for record in new {
                    push_row(&mut rows, record)?;
                }
                let path = log_path(&self.dir, &s.id)?.with_extension("usage.jsonl");
                let next = batch.append(path, rows, new.len(), last);
                usage_index.insert(s.id.clone(), next);
            }
            let last = history_index.get(&s.id).copied().unwrap_or_default();
            ensure!(s.history.len() >= last.rows, "History changed unexpectedly");
            let new = &mut s.history[last.rows..];
            if new.is_empty() {
                continue;
            }
            let mut rows = vec![];
            for entry in &mut *new {
                if let Some(work) = &mut entry.work {
                    prepare_details(work, keep);
                }
                // Large results stay out of the index and the eagerly loaded
                // log. The desk keeps them until this save is on disk.
                let mut row = entry.clone();
                for detail in row.work.iter_mut().flat_map(|work| &mut work.details) {
                    if let Some(key) = &detail.output_file {
                        let path = log_path(&self.dir, key)?.with_extension("tool.txt");
                        // Older inline histories can refer to a result only
                        // on disk. Such a reference has no bytes to publish.
                        if detail.output.is_empty() {
                            continue;
                        }
                        batch
                            .results
                            .push((path, std::mem::take(&mut detail.output)));
                    }
                }
                push_row(&mut rows, &row)?;
            }
            let next = batch.append(log_path(&self.dir, &s.id)?, rows, new.len(), last);
            history_index.insert(s.id.clone(), next);
        }
        let snapshot = Snapshot {
            desk,
            history_index,
            usage_index,
        };
        batch.index = serde_json::to_vec(&snapshot)?;
        Ok((batch, [snapshot.history_index, snapshot.usage_index]))
    }

    /// Everything up to `next` is on disk, including the large results.
    fn commit(&mut self, desk: &mut Desk, next: [Cursors; 2]) {
        for s in &mut desk.sessions {
            let end = next[0].get(&s.id).map_or(0, |c| c.rows);
            for entry in &mut s.history[self.saved_rows(&s.id)..end] {
                for detail in entry.work.iter_mut().flat_map(|work| &mut work.details) {
                    if detail.output_file.is_some() {
                        detail.output = String::new();
                    }
                }
            }
        }
        [self.history_index, self.usage_index] = next;
    }

    /// Save on another thread, which calls `wake` when it is done. Only one save runs at a
    /// time. The caller then takes in its result with `poll`.
    pub fn start(&mut self, desk: &mut Desk, wake: impl FnOnce() + Send + 'static) -> Result<()> {
        ensure!(self.saving.is_none(), "A save is already under way");
        let (batch, next) = self.batch(desk)?;
        let dir = self.dir.clone();
        let mut writer = std::mem::take(&mut self.writer);
        let (tx, done) = mpsc::channel();
        std::thread::Builder::new()
            .name("initd-save".into())
            .spawn(move || {
                let result = batch.write(&dir, &mut writer);
                let _ = tx.send((writer, result));
                wake();
            })?;
        self.saving = Some(Saving { done, next });
        Ok(())
    }

    /// Whether a save is under way, or its result is still to be taken in.
    pub fn saving(&self) -> bool {
        self.saving.is_some()
    }

    /// The result of the save in the background, once it has ended.
    pub fn poll(&mut self, desk: &mut Desk) -> Option<Result<()>> {
        let ended = match self.saving.as_ref()?.done.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return None,
            ended => ended.ok(),
        };
        let next = self.saving.take()?.next;
        Some(self.settle(desk, next, ended))
    }

    /// Wait for the save in the background, if there is one.
    pub fn finish(&mut self, desk: &mut Desk) -> Result<()> {
        let Some(Saving { done, next }) = self.saving.take() else {
            return Ok(());
        };
        self.settle(desk, next, done.recv().ok())
    }

    fn settle(
        &mut self,
        desk: &mut Desk,
        next: [Cursors; 2],
        ended: Option<(IndexWriter, Result<()>)>,
    ) -> Result<()> {
        let (writer, result) = ended.context("The save stopped unexpectedly")?;
        self.writer = writer;
        result?;
        self.commit(desk, next);
        Ok(())
    }

    /// Save now and wait for it.
    pub fn save(&mut self, desk: &mut Desk) -> Result<()> {
        // If that one failed, this one covers all of it.
        let _ = self.finish(desk);
        let (batch, next) = self.batch(desk)?;
        batch.write(&self.dir, &mut self.writer)?;
        self.commit(desk, next);
        Ok(())
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        // Keep the profile lock until the last publication has stopped.
        if let Some(saving) = self.saving.take() {
            let _ = saving.done.recv();
        }
    }
}

/// Give each large result a file name of its own, or drop the details if they are not kept.
/// A save that failed keeps the names, so the next one does not write the files again.
fn prepare_details(work: &mut crate::model::Work, keep: bool) {
    if !keep {
        work.details.clear();
        work.summary.clear();
        work.todos.clear();
    }
    for detail in &mut work.details {
        if detail.output.len() > 8192 && detail.output_file.is_none() {
            detail.output_file = Some(uuid::Uuid::new_v4().to_string());
        }
    }
}

#[derive(Default)]
struct IndexWriter {
    #[cfg(test)]
    after_backup: bool,
    #[cfg(test)]
    gate: Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>,
    #[cfg(target_os = "macos")]
    published_index: Option<File>,
}

impl IndexWriter {
    // Reopening a freshly published index can block the macOS UI thread.
    // Reuse the descriptor only while the path still names that exact file.
    #[cfg(target_os = "macos")]
    fn backup_source(&mut self, path: &Path) -> std::io::Result<File> {
        use std::{io::Seek, os::unix::fs::MetadataExt};
        if let Some(mut file) = self.published_index.take() {
            let held = file.metadata()?;
            let current = path.metadata()?;
            if (held.dev(), held.ino()) == (current.dev(), current.ino()) {
                file.rewind()?;
                return Ok(file);
            }
        }
        File::open(path)
    }

    #[cfg(test)]
    fn wait_at_gate(&mut self) -> Result<()> {
        if let Some((ready, wait)) = self.gate.take() {
            ready.send(())?;
            wait.recv_timeout(std::time::Duration::from_secs(120))?;
        }
        Ok(())
    }

    fn publish(&mut self, dir: &Path, index: &[u8]) -> Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        tmp.write_all(index)?;
        tmp.as_file().sync_all()?;
        #[cfg(test)]
        if !self.after_backup {
            self.wait_at_gate()?;
        }
        let current = dir.join("sessions.json");
        // Log writes only append beyond the last published cursor. Keeping the
        // old index therefore retains a consistent prefix without copying logs.
        if current.try_exists()? {
            let mut backup = tempfile::NamedTempFile::new_in(dir)?;
            #[cfg(target_os = "macos")]
            std::io::copy(&mut self.backup_source(&current)?, &mut backup)?;
            #[cfg(not(target_os = "macos"))]
            std::io::copy(&mut File::open(&current)?, &mut backup)?;
            backup.as_file().sync_all()?;
            backup.persist(dir.join("sessions.previous.json"))?;
        }
        #[cfg(test)]
        self.wait_at_gate()?;
        let _published = tmp.persist(current)?;
        #[cfg(target_os = "macos")]
        {
            self.published_index = Some(_published);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
