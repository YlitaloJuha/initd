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
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Debug, Default)]
pub enum Scheme {
    System,
    Light,
    #[default]
    Dark,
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

#[derive(Serialize, Deserialize)]
pub struct Desk {
    #[serde(default)]
    pub search_engine: SearchEngine,
    #[serde(default)]
    pub session_cookies: bool,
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
        let mut order = self.skills.order(s);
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
    history_index: HashMap<String, Cursor>,
    #[serde(default)]
    usage_index: HashMap<String, Cursor>,
}

fn log_path(dir: &Path, id: &str) -> Result<PathBuf> {
    let uuid = uuid::Uuid::parse_str(id).context("Invalid session ID")?;
    ensure!(uuid.to_string() == id, "Invalid session ID");
    Ok(dir.join("history").join(format!("{id}.jsonl")))
}

fn read_log<T: serde::de::DeserializeOwned>(
    path: &Path,
    rows: &mut Vec<T>,
    cursor: Cursor,
) -> Result<()> {
    ensure!(rows.is_empty(), "Multiple history sources for one session");
    let f = File::open(path)?;
    ensure!(
        f.metadata()?.len() >= cursor.bytes,
        "Truncated session history"
    );
    let mut reader = BufReader::new(f.take(cursor.bytes));
    let mut buf = Vec::new();
    loop {
        buf.clear();
        if reader.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        ensure!(buf.last() == Some(&b'\n'), "Incomplete history entry");
        rows.push(serde_json::from_slice(&buf)?);
    }
    ensure!(rows.len() == cursor.rows, "Unexpected history length");
    Ok(())
}

fn append_log<T: Serialize>(path: &Path, rows: &[T], committed: Cursor) -> Result<Cursor> {
    let mut f = File::options()
        .create(committed.bytes == 0)
        .truncate(false)
        .write(true)
        .open(path)?;
    let len = f.metadata()?.len();
    ensure!(len >= committed.bytes, "Session history was truncated");
    // An interrupted save may leave an uncommitted tail. Never overwrite
    // bytes referenced by the last atomically published sessions.json.
    if len != committed.bytes {
        f.set_len(committed.bytes)?;
    }
    f.seek(SeekFrom::Start(committed.bytes))?;
    let mut writer = BufWriter::new(f);
    for line in &rows[committed.rows..] {
        serde_json::to_writer(&mut writer, line)?;
        writer.write_all(b"\n")?;
    }
    writer.flush()?;
    writer.get_ref().sync_data()?;
    Ok(Cursor {
        rows: rows.len(),
        bytes: writer.stream_position()?,
    })
}

pub struct Store {
    pub dir: PathBuf,
    pub media: PathBuf,
    history_index: HashMap<String, Cursor>,
    usage_index: HashMap<String, Cursor>,
    writer: IndexWriter,
    #[cfg(target_os = "macos")]
    pending: Option<std::thread::JoinHandle<Result<IndexWriter>>>,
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
            .map(|s| (&s.title, &s.folders, &s.draft, &s.history, &s.queue))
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
                #[cfg(target_os = "macos")]
                pending: None,
                _lock: lock,
            },
            desk,
        ))
    }
    // Keep large results out of the session index and the eagerly loaded
    // JSONL. Publish each file before appending a reference to it. A failed
    // checkpoint can retry without losing the text or rewriting the file.
    fn save_details(&self, work: &mut crate::model::Work, keep: bool) -> Result<()> {
        if !keep {
            work.details.clear();
            work.summary.clear();
            work.todos.clear();
            return Ok(());
        }
        for detail in &mut work.details {
            if detail.output.len() <= 8192 {
                continue;
            }
            let key = uuid::Uuid::new_v4().to_string();
            let path = log_path(&self.dir, &key)?.with_extension("tool.txt");
            let mut tmp = tempfile::NamedTempFile::new_in(self.dir.join("history"))?;
            tmp.write_all(detail.output.as_bytes())?;
            tmp.as_file().sync_all()?;
            tmp.persist_noclobber(path)?;
            detail.output_file = Some(key);
            detail.output = String::new();
        }
        Ok(())
    }

    pub fn tool_output(dir: &Path, key: &str) -> Result<String> {
        // Never interpret a transcript field as a user-supplied path.
        let path = log_path(dir, key)?.with_extension("tool.txt");
        ensure!(
            path.symlink_metadata()?.is_file(),
            "Invalid tool output file"
        );
        Ok(fs::read_to_string(path)?)
    }

    #[cfg(all(test, target_os = "macos"))]
    pub fn hold_publication(
        &mut self,
    ) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
        let (ready, entered) = std::sync::mpsc::channel();
        let (resume, wait) = std::sync::mpsc::channel();
        self.writer.gate = Some((ready, wait));
        (entered, resume)
    }

    // Only the small index is detached. New rows and sidecars still use the
    // synchronous path so an uncommitted cursor never becomes visible.
    #[cfg(target_os = "macos")]
    pub fn start_autosave(&mut self, desk: &Desk) -> Result<bool> {
        ensure!(self.pending.is_none(), "Autosave already in progress");
        if desk.sessions.iter().any(|s| {
            s.history.len() != self.history_index.get(&s.id).map_or(0, |c| c.rows)
                || s.ledger.records.len() != self.usage_index.get(&s.id).map_or(0, |c| c.rows)
        }) {
            return Ok(false);
        }
        let bytes = serde_json::to_vec(&Snapshot {
            desk,
            history_index: self.history_index.clone(),
            usage_index: self.usage_index.clone(),
        })?;
        let dir = self.dir.clone();
        let mut writer = std::mem::take(&mut self.writer);
        self.pending = Some(
            std::thread::Builder::new()
                .name("initd-autosave".into())
                .spawn(move || {
                    writer.publish(&dir, |file| Ok(file.write_all(&bytes)?))?;
                    Ok(writer)
                })?,
        );
        Ok(true)
    }

    #[cfg(target_os = "macos")]
    pub fn autosave_busy(&self) -> bool {
        self.pending.as_ref().is_some_and(|job| !job.is_finished())
    }

    #[cfg(target_os = "macos")]
    pub fn finish_autosave(&mut self) -> Result<()> {
        if let Some(job) = self.pending.take() {
            self.writer = job
                .join()
                .map_err(|_| anyhow::anyhow!("Autosave worker panicked"))??;
        }
        Ok(())
    }

    pub fn save(&mut self, desk: &mut Desk) -> Result<()> {
        #[cfg(target_os = "macos")]
        self.finish_autosave()?;
        let mut snapshot = Snapshot {
            desk,
            history_index: self.history_index.clone(),
            usage_index: self.usage_index.clone(),
        };
        for s in &mut snapshot.desk.sessions {
            let stats = self.usage_index.get(&s.id).copied().unwrap_or_default();
            ensure!(
                s.ledger.records.len() >= stats.rows,
                "Usage changed unexpectedly"
            );
            if s.ledger.records.len() > stats.rows {
                let path = log_path(&self.dir, &s.id)?.with_extension("usage.jsonl");
                let next = append_log(&path, &s.ledger.records, stats)?;
                snapshot.usage_index.insert(s.id.clone(), next);
            }
            let committed = self.history_index.get(&s.id).copied().unwrap_or_default();
            ensure!(
                s.history.len() >= committed.rows,
                "History changed unexpectedly"
            );
            if s.history.len() == committed.rows {
                continue;
            }
            for entry in &mut s.history[committed.rows..] {
                if let Some(work) = &mut entry.work {
                    self.save_details(work, snapshot.desk.appearance.keep_details)?;
                }
            }
            let next = append_log(&log_path(&self.dir, &s.id)?, &s.history, committed)?;
            snapshot.history_index.insert(s.id.clone(), next);
        }
        self.writer.publish(&self.dir, |file| {
            let mut writer = BufWriter::new(file);
            serde_json::to_writer(&mut writer, &snapshot)?;
            writer.flush()?;
            Ok(())
        })?;
        self.history_index = snapshot.history_index;
        self.usage_index = snapshot.usage_index;
        Ok(())
    }
}

#[cfg(target_os = "macos")]
impl Drop for Store {
    fn drop(&mut self) {
        // Keep the profile lock until the last publication has stopped.
        let _ = self.finish_autosave();
    }
}

#[derive(Default)]
struct IndexWriter {
    #[cfg(all(test, target_os = "macos"))]
    after_backup: bool,
    #[cfg(all(test, target_os = "macos"))]
    gate: Option<(std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>)>,
    #[cfg(target_os = "macos")]
    published_index: Option<File>,
}

impl IndexWriter {
    // Reopening a freshly published index can block the macOS UI thread.
    // Reuse the descriptor only while the path still names that exact file.
    #[cfg(target_os = "macos")]
    fn backup_source(&mut self, path: &Path) -> std::io::Result<File> {
        use std::os::unix::fs::MetadataExt;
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

    #[cfg(all(test, target_os = "macos"))]
    fn wait_at_gate(&mut self) -> Result<()> {
        if let Some((ready, wait)) = self.gate.take() {
            ready.send(())?;
            wait.recv_timeout(std::time::Duration::from_secs(10))?;
        }
        Ok(())
    }

    fn publish(&mut self, dir: &Path, write: impl FnOnce(&mut File) -> Result<()>) -> Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        write(tmp.as_file_mut())?;
        tmp.as_file().sync_all()?;
        #[cfg(all(test, target_os = "macos"))]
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
        #[cfg(target_os = "macos")]
        {
            #[cfg(test)]
            self.wait_at_gate()?;
            self.published_index = Some(tmp.persist(current)?);
        }
        #[cfg(not(target_os = "macos"))]
        tmp.persist(current)?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_chats_opt_out_and_new_chats_restore_the_primary_and_model_preference() -> Result<()> {
        let mut saved = serde_json::to_value(Desk::default())?;
        saved.as_object_mut().unwrap().remove("freehand_models");
        let s = saved["sessions"][0].as_object_mut().unwrap();
        s.remove("freehand_threads");
        let mut desk: Desk = serde_json::from_value(saved)?;
        assert!(!desk.chat_order(desk.session()).freehand());
        desk.freehand_models[1].insert("sample".into());
        let s = desk.session_mut();
        s.order.set_primary(Provider::Codex);
        s.order.profiles[1].model = "sample".into();
        s.freehand_threads[1].id = Some("private".into());
        s.freehand_threads[1].usage.used = Some(42);
        s.threads[1].id = Some("ordinary".into());
        assert!(desk.folders_locked(0));
        let mut desk: Desk = serde_json::from_value(serde_json::to_value(&desk)?)?;
        let order = desk.chat_order(desk.session());
        assert_eq!(order.primary(), Provider::Codex);
        assert!(order.freehand());
        assert_eq!(
            order.profiles[1].freehand_meter,
            "At draft time, context 42 tokens."
        );
        desk.session_mut().clear_context(&order);
        assert!(desk.session().freehand_threads[1].id.is_none());
        assert_eq!(desk.session().threads[1].id.as_deref(), Some("ordinary"));
        desk.new_session(true);
        assert!(desk.chat_order(desk.session()).freehand());
        assert!(desk.session().threads[1].id.is_none());
        Ok(())
    }

    #[test]
    fn folders_are_fixed_once_any_work_belongs_to_them() -> Result<()> {
        let desk = Desk::default();
        assert!(!desk.folders_locked(0));
        let fresh = serde_json::to_value(&desk)?;
        let s = desk.session();
        let (order, id) = (s.order.clone(), s.id.clone());
        let task = crate::model::Pending::plain(order, "Check totals");
        let schedule = serde_json::from_value::<Schedule>(serde_json::json!({
            "session": id, "task": task, "hour": 9, "minute": 0, "weekdays": true,
            "enabled": false, "last_day": null, "status": ""
        }))?;
        let started: [&dyn Fn(&mut Desk); 6] = [
            &|d| d.session_mut().note("Reply", false),
            &|d| d.session_mut().queue.push_back(task.clone()),
            &|d| d.session_mut().interrupted = true,
            &|d| d.session_mut().background[1] = true,
            &|d| d.session_mut().freehand_threads[0].id = Some("thread".into()),
            &|d| d.schedules.push(schedule.clone()),
        ];
        for (i, start) in started.into_iter().enumerate() {
            let mut desk: Desk = serde_json::from_value(fresh.clone())?;
            start(&mut desk);
            assert!(desk.folders_locked(0), "{i}");
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn backup_rewinds_and_tracks_external_index_replacement() -> Result<()> {
        use std::os::fd::AsRawFd;
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let current = dir.join("sessions.json");
        let previous = dir.join("sessions.previous.json");
        let (mut store, mut desk) = Store::open(dir.into())?;
        desk.session_mut().draft.text = "first".into();
        store.save(&mut desk)?;
        let first = fs::read(&current)?;
        let fd = store.writer.published_index.as_ref().unwrap().as_raw_fd();
        let mut source = store.writer.backup_source(&current)?;
        assert_eq!(source.as_raw_fd(), fd);
        assert_eq!(source.stream_position()?, 0);
        store.writer.published_index = Some(source);
        desk.session_mut().draft.text = "other".into();
        store.save(&mut desk)?;
        assert_eq!(fs::read(&previous)?, first);
        assert_ne!(fs::read(&current)?, first);
        let replacement = dir.join("replacement");
        fs::write(&replacement, &first)?;
        fs::rename(replacement, &current)?;
        desk.session_mut().draft.text = "final".into();
        store.save(&mut desk)?;
        assert_eq!(fs::read(&previous)?, first);
        drop(store);
        let (_, reopened) = Store::open(dir.into())?;
        assert_eq!(reopened.session().draft.text, "final");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn failed_open_releases_inherited_lock_before_recovery() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let (mut store, mut desk) = Store::open(dir.into())?;
        store.save(&mut desk)?;
        store.save(&mut desk)?;
        drop(store);
        fs::write(dir.join("sessions.json"), b"{")?;
        let lock = ProfileLock::acquire(dir)?;
        // Simulate a child inheriting the descriptor before parsing fails.
        let inherited = lock.0.try_clone()?;
        assert!(Store::read_locked(dir.into(), dir.join("media"), lock, false).is_err());
        assert!(Store::export_previous(dir.into())?.is_file());
        drop(inherited);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn reopen_after_close_even_if_a_child_still_has_the_descriptor() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (store, _) = Store::open(dir.path().into())?;
        let inherited = store._lock.0.try_clone()?;
        assert!(Store::open(dir.path().into()).is_err());
        drop(store);
        let (next, _) = Store::open(dir.path().into())?;
        drop(inherited);
        assert!(Store::open(dir.path().into()).is_err());
        drop(next);
        Ok(())
    }
    #[test]
    fn usage_survives_reopen_including_failed_and_resumed_turns() -> Result<()> {
        use crate::usage::{Meter, Tokens};
        let dir = tempfile::tempdir()?;
        let (mut store, mut desk) = Store::open(dir.path().into())?;
        let ledger = &mut desk.session_mut().ledger;
        let record = |ledger: &mut crate::usage::Ledger, input, output, resumed| {
            let mut meter = Meter::default();
            meter.model = "example".into();
            meter.resumed = resumed;
            meter.codex_usage(
                ledger,
                Some(Tokens {
                    input,
                    output,
                    ..Default::default()
                }),
                None,
            );
            meter.finish(Provider::Codex, ledger, 1000, false);
        };
        record(ledger, 800, 12, false);
        Meter::default().finish(Provider::Claude, ledger, 900, true);
        store.save(&mut desk)?;
        store.save(&mut desk)?;
        drop(store);
        let (_, mut desk) = Store::open(dir.path().into())?;
        let ledger = &mut desk.session_mut().ledger;
        assert_eq!(ledger.records.len(), 2);
        assert!(ledger.records[1].failed);
        record(ledger, 910, 22, true);
        assert_eq!(ledger.records[2].charges[0].tokens.unwrap().total(), 120);
        // Opening with some of the records would lock out every later save.
        let log = log_path(dir.path(), &desk.session().id)?.with_extension("usage.jsonl");
        fs::write(&log, "{}")?;
        let error = Store::open(dir.path().into()).err().unwrap();
        assert_eq!(error.to_string(), "Truncated session history");
        Ok(())
    }
    #[test]
    fn previous_index_exports_only_committed_rows_without_repairing_in_place() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let (mut store, mut desk) = Store::open(dir.into())?;
        let log = log_path(dir, &desk.session().id)?;
        desk.session_mut().note("saved message", false);
        desk.session_mut().draft.text = "unsent draft".into();
        store.save(&mut desk)?;
        desk.session_mut().note("later message", false);
        store.save(&mut desk)?;
        assert!(Store::export_previous(dir.into()).is_err());
        drop(store);
        let index = dir.join("sessions.json");
        fs::write(&index, b"{")?;
        let before = fs::read(&log)?;
        assert!(Store::open(dir.into()).is_err());
        let exported = fs::read_to_string(Store::export_previous(dir.into())?)?;
        assert!(exported.contains("saved message") && exported.contains("unsent draft"));
        assert!(!exported.contains("later message"));
        assert_eq!(fs::read(index)?, b"{");
        assert_eq!(fs::read(&log)?, before);
        fs::remove_file(log)?;
        assert!(Store::export_previous(dir.into()).is_err());
        Ok(())
    }

    #[test]
    fn a_damaged_or_missing_index_is_never_opened_as_a_smaller_one() -> Result<()> {
        use serde_json::{Value, json};
        let dir = tempfile::tempdir()?;
        let index = dir.path().join("sessions.json");
        let (mut store, mut desk) = Store::open(dir.path().into())?;
        desk.session_mut().note("saved", false);
        let id = desk.session().id.clone();
        store.save(&mut desk)?;
        store.save(&mut desk)?;
        drop(store);
        let refusal = || format!("{:#}", Store::open(dir.path().into()).err().unwrap());
        let mut saved: Value = serde_json::from_slice(&fs::read(&index)?)?;
        saved["open_tabs"] = json!([7, 0, 0]);
        let twice = json!([saved["sessions"][0], saved["sessions"][0]]);
        for (path, value, reason) in [
            ("/active", json!(1), "Invalid session index"),
            ("/sessions", twice, "Duplicate session ID"),
            (
                "/sessions/0/id",
                json!(format!("{{{id}}}")),
                "Invalid session ID",
            ),
            (
                &format!("/history_index/{id}/rows"),
                json!(2),
                "Unexpected history length",
            ),
        ] {
            let mut damaged = saved.clone();
            *damaged.pointer_mut(path).unwrap() = value;
            fs::write(&index, serde_json::to_vec(&damaged)?)?;
            assert!(refusal().contains(reason), "{}", refusal());
        }
        fs::write(&index, serde_json::to_vec(&saved)?)?;
        let desk = Store::open(dir.path().into())?.1;
        assert_eq!(desk.session().history[0].body, "saved");
        assert_eq!(desk.open_tabs, [0]);
        fs::remove_file(index)?;
        assert!(refusal().starts_with("Session index missing"));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn an_existing_profile_folder_becomes_private() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir()?;
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755))?;
        let _open = Store::open(dir.path().into())?;
        assert_eq!(dir.path().metadata()?.permissions().mode() & 0o777, 0o700);
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn autosave_exit_before_publication_preserves_last_durable_draft() -> Result<()> {
        const CHILD: &str = "INITD_TEST_EXIT_DURING_AUTOSAVE";
        if let Some(base) = std::env::var_os(CHILD) {
            let profile_stage = std::env::var("INITD_TEST_STAGE")?;
            let profile = PathBuf::from(base).join("profile");
            fs::create_dir(&profile)?;
            let (mut store, mut desk) = Store::open(profile)?;
            desk.session_mut().draft.text = "acknowledged".into();
            store.save(&mut desk)?;
            store.writer.after_backup = profile_stage == "after";
            let (entered, _resume) = store.hold_publication();
            desk.session_mut().draft.text = "publishing".into();
            assert!(store.start_autosave(&desk)?);
            entered.recv_timeout(std::time::Duration::from_secs(5))?;
            std::process::exit(78);
        }
        for stage in ["before", "after"] {
            let base = tempfile::tempdir()?;
            let status = std::process::Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    "store::tests::autosave_exit_before_publication_preserves_last_durable_draft",
                ])
                .env(CHILD, base.path())
                .env("INITD_TEST_STAGE", stage)
                .status()?;
            assert_eq!(status.code(), Some(78));
            let profile = base.path().join("profile");
            let (mut store, mut desk) = Store::open(profile.clone())?;
            assert_eq!(desk.session().draft.text, "acknowledged");
            desk.session_mut().draft.text = "resumed".into();
            assert!(store.start_autosave(&desk)?);
            drop(store);
            let (_, desk) = Store::open(profile)?;
            assert_eq!(desk.session().draft.text, "resumed");
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn disposable_volume() -> Result<PathBuf> {
        use std::os::unix::fs::MetadataExt;
        const MIB: u64 = 1 << 20;
        let volume = PathBuf::from(std::env::var("INITD_TEST_VOLUME")?).canonicalize()?;
        assert_ne!(
            volume.metadata()?.dev(),
            volume.parent().unwrap().metadata()?.dev()
        );
        assert!(fs2::total_space(&volume)? <= 128 * MIB);
        assert!(fs2::available_space(&volume)? >= 80 * MIB);
        Ok(volume)
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires INITD_TEST_VOLUME pointing to an empty disposable 96 MiB disk image"]
    fn autosave_disk_full_preserves_both_indexes_and_retries() -> Result<()> {
        const MIB: u64 = 1 << 20;
        let volume = disposable_volume()?;
        let base = tempfile::tempdir_in(&volume)?;
        let profile = base.path().join("profile");
        fs::create_dir(&profile)?;
        let (mut store, mut desk) = Store::open(profile.clone())?;
        desk.session_mut().note("retained", false);
        store.save(&mut desk)?;
        let old = "a".repeat(4 * MIB as usize);
        desk.session_mut().draft.text = old;
        store.save(&mut desk)?;
        let indexes = || -> std::io::Result<_> {
            Ok((
                fs::read(profile.join("sessions.json"))?,
                fs::read(profile.join("sessions.previous.json"))?,
            ))
        };
        let before = indexes()?;
        let filler = base.path().join("fill");
        let size = fs2::available_space(&volume)? - 2 * MIB;
        fs::write(&filler, vec![1; size as usize])?;
        // Fail first while writing the new index, then copying the old one.
        for draft in ["b".repeat(5 * MIB as usize), "retry".into()] {
            desk.session_mut().draft.text = draft;
            assert!(store.start_autosave(&desk)?);
            let error = store.finish_autosave().unwrap_err();
            assert_eq!(
                error.downcast_ref::<std::io::Error>().map(|e| e.kind()),
                Some(std::io::ErrorKind::StorageFull),
                "{error:#}"
            );
            assert!(indexes()? == before);
        }
        fs::remove_file(filler)?;
        assert!(fs2::available_space(&volume)? > 8 * MIB);
        assert!(store.start_autosave(&desk)?);
        store.finish_autosave()?;
        drop(store);
        let (_, desk) = Store::open(profile)?;
        assert_eq!(desk.session().draft.text, "retry");
        assert_eq!(desk.session().history.len(), 1);
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires INITD_TEST_VOLUME pointing to an empty disposable 96 MiB disk image"]
    fn disk_full_at_index_replacement_recovers_a_complete_snapshot() -> Result<()> {
        let volume = disposable_volume()?;
        let base = tempfile::tempdir_in(&volume)?;
        let profile = base.path().join("profile");
        let (mut store, mut desk) = Store::open(profile.clone())?;
        desk.session_mut().note("saved row", false);
        desk.session_mut().draft.text = "before".into();
        store.save(&mut desk)?;
        let before = fs::read(profile.join("sessions.json"))?;
        store.writer.after_backup = true;
        let (entered, resume) = store.hold_publication();
        desk.session_mut().draft.text = "after".into();
        assert!(store.start_autosave(&desk)?);
        entered.recv_timeout(std::time::Duration::from_secs(5))?;
        let filler = base.path().join("fill");
        let mut file = File::create(&filler)?;
        let error =
            std::io::copy(&mut std::io::repeat(0x55).take(129 << 20), &mut file).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::StorageFull);
        drop(file);
        assert!(fs2::available_space(&volume)? < 4096);
        resume.send(())?;
        // A metadata-only rename may still succeed on a full filesystem.
        let result = store.finish_autosave();
        fs::remove_file(filler)?;
        eprintln!("Replacement on full volume: {result:?}");
        assert_eq!(fs::read(profile.join("sessions.previous.json"))?, before);
        let expected = match result {
            Ok(()) => "after",
            Err(e) => {
                assert_eq!(
                    e.downcast_ref::<tempfile::PersistError>()
                        .unwrap()
                        .error
                        .kind(),
                    std::io::ErrorKind::StorageFull
                );
                assert_eq!(fs::read(profile.join("sessions.json"))?, before);
                "before"
            }
        };
        drop(store);
        let (mut store, mut desk) = Store::open(profile.clone())?;
        assert_eq!(desk.session().draft.text, expected);
        assert_eq!(desk.session().history.len(), 1);
        desk.session_mut().draft.text = "retry".into();
        store.save(&mut desk)?;
        drop(store);
        assert_eq!(Store::open(profile)?.1.session().draft.text, "retry");
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn synchronous_save_follows_pending_autosave_and_commits_new_rows() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (mut store, mut desk) = Store::open(dir.path().into())?;
        desk.session_mut().draft.text = "pending".into();
        assert!(store.start_autosave(&desk)?);
        desk.session_mut().draft.text = "dispatch".into();
        desk.session_mut().note("new row", false);
        store.save(&mut desk)?;
        let previous: Snapshot<Desk> =
            serde_json::from_slice(&fs::read(dir.path().join("sessions.previous.json"))?)?;
        assert_eq!(previous.desk.session().draft.text, "pending");
        desk.session_mut().note("another row", false);
        assert!(!store.start_autosave(&desk)?);
        drop(store);
        let (_, desk) = Store::open(dir.path().into())?;
        assert_eq!(desk.session().draft.text, "dispatch");
        assert_eq!(desk.session().history.len(), 1);
        assert_eq!(desk.session().history[0].body, "new row");
        Ok(())
    }

    #[test]
    fn process_exit_after_log_sync_keeps_acknowledged_checkpoint() -> Result<()> {
        const CHILD: &str = "INITD_TEST_EXIT_AFTER_LOG_SYNC";
        if let Some(base) = std::env::var_os(CHILD) {
            let profile = PathBuf::from(base).join("profile");
            fs::create_dir(&profile)?;
            let (mut store, mut desk) = Store::open(profile.clone())?;
            desk.session_mut().note("saved", false);
            desk.session_mut().draft.text = "acknowledged".into();
            store.save(&mut desk)?;
            desk.session_mut().note("unpublished", false);
            let session = desk.session();
            append_log(
                &log_path(&profile, &session.id)?,
                &session.history,
                store.history_index[&session.id],
            )?;
            // Leave the profile locked and skip all destructors before index publication.
            std::process::exit(77);
        }
        let base = tempfile::tempdir()?;
        let status = std::process::Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "store::tests::process_exit_after_log_sync_keeps_acknowledged_checkpoint",
            ])
            .env(CHILD, base.path())
            .status()?;
        assert_eq!(status.code(), Some(77));
        let profile = base.path().join("profile");
        let (mut store, mut desk) = Store::open(profile.clone())?;
        assert_eq!(desk.session().draft.text, "acknowledged");
        assert_eq!(desk.session().history.len(), 1);
        assert_eq!(desk.session().history[0].body, "saved");
        desk.session_mut().note("retry", false);
        store.save(&mut desk)?;
        drop(store);
        let (_, desk) = Store::open(profile)?;
        assert_eq!(desk.session().history.len(), 2);
        assert_eq!(desk.session().history[1].body, "retry");
        Ok(())
    }

    #[test]
    fn interrupted_append_is_ignored_and_only_new_entries_are_saved() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let (mut store, mut desk) = Store::open(tmp.path().into())?;
        let log = log_path(tmp.path(), &desk.session().id)?;
        desk.session_mut().note("kept\nwith a newline", false);
        store.save(&mut desk)?;
        let original = fs::read(&log)?;
        desk.session_mut().draft.text = "unsent".into();
        store.save(&mut desk)?;
        assert_eq!(fs::read(&log)?, original);
        File::options()
            .append(true)
            .open(&log)?
            .write_all(b"{incomplete")?;
        drop(store);
        let (mut store, mut desk) = Store::open(tmp.path().into())?;
        assert_eq!(desk.session().history.len(), 1);
        assert_eq!(desk.session().draft.text, "unsent");
        desk.session_mut().note("next", true);
        desk.new_session(false);
        desk.session_mut().note("separate", false);
        store.save(&mut desk)?;
        assert!(fs::read(&log)?.starts_with(&original));
        drop(store);
        let (store, desk) = Store::open(tmp.path().into())?;
        assert_eq!(desk.sessions[0].history.len(), 2);
        assert_eq!(desk.sessions[0].history[1].body, "next");
        assert_eq!(desk.session().history[0].body, "separate");
        drop(store);
        fs::write(log, "incomplete")?;
        assert!(Store::open(tmp.path().into()).is_err());
        Ok(())
    }

    #[test]
    fn opting_out_keeps_the_step_index_and_omits_new_details() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (mut store, mut desk) = Store::open(dir.path().into())?;
        let mut reply = crate::model::Entry::output("Claude", "Answer");
        reply.work = Some(crate::model::Work {
            secs: 9,
            steps: vec![(false, "Read file".into())],
            details: vec![crate::model::StepDetail {
                input: "private".into(),
                output: "private".repeat(2000),
                ..Default::default()
            }],
            summary: "private".into(),
            todos: vec![(crate::model::Stage::Done, "private".into())],
        });
        desk.appearance.keep_details = false;
        desk.session_mut().history.push(reply);
        store.save(&mut desk)?;
        let log = log_path(dir.path(), &desk.session().id)?;
        assert!(!fs::read_to_string(log)?.contains("private"));
        assert_eq!(fs::read_dir(dir.path().join("history"))?.count(), 1);
        drop(store);
        let (_store, desk) = Store::open(dir.path().into())?;
        assert!(!desk.appearance.keep_details);
        let work = desk.session().history[0].work.as_ref().unwrap();
        assert_eq!(work.steps[0].1, "Read file");
        assert!(work.summary.is_empty() && work.details.is_empty() && work.todos.is_empty());
        Ok(())
    }

    #[test]
    fn a_retried_save_keeps_large_results_that_already_have_a_file() -> Result<()> {
        use crate::model::{Entry, StepDetail, Work};
        let dir = tempfile::tempdir()?;
        let (mut store, mut desk) = Store::open(dir.path().into())?;
        let large = "test passed\n".repeat(1000);
        let mut reply = Entry::output("Claude", "Answer");
        reply.work = Some(Work {
            details: [large.as_str(), "short"]
                .map(|output| StepDetail {
                    output: output.into(),
                    ..Default::default()
                })
                .into(),
            ..Default::default()
        });
        desk.session_mut().history.push(reply);
        // A folder in the way of the transcript stops the first save halfway.
        let log = log_path(dir.path(), &desk.session().id)?;
        fs::create_dir(&log)?;
        assert!(store.save(&mut desk).is_err());
        fs::remove_dir(&log)?;
        store.save(&mut desk)?;
        drop(store);
        let (_store, desk) = Store::open(dir.path().into())?;
        let details = &desk.session().history[0].work.as_ref().unwrap().details;
        let key = details[0].output_file.as_deref().unwrap();
        assert_eq!(Store::tool_output(dir.path(), key)?, large);
        assert_eq!(details[1].output, "short");
        // The transcript and one result.
        assert_eq!(fs::read_dir(dir.path().join("history"))?.count(), 2);
        Ok(())
    }

    #[test]
    fn inline_history_migrates_on_first_successful_save() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("sessions.json");
        let mut data = serde_json::to_value(Desk::default())?;
        data["sessions"][0]["history"] =
            serde_json::json!([crate::model::Entry::output("Codex", "legacy")]);
        fs::write(&path, serde_json::to_vec(&data)?)?;
        let (mut store, mut desk) = Store::open(tmp.path().into())?;
        assert_eq!(desk.session().history.len(), 1);
        store.save(&mut desk)?;
        assert!(!fs::read_to_string(path)?.contains("legacy"));
        drop(store);
        let (_, desk) = Store::open(tmp.path().into())?;
        assert_eq!(desk.session().history[0].body, "legacy");
        Ok(())
    }
    #[test]
    fn message_times_are_saved_and_older_history_loads_without_them() -> Result<()> {
        use crate::model::Entry;
        let tmp = tempfile::tempdir()?;
        let mut data = serde_json::to_value(Desk::default())?;
        let mut legacy = serde_json::to_value(Entry::output("Codex", "legacy"))?;
        legacy.as_object_mut().unwrap().remove("sent");
        data["sessions"][0]["history"] = serde_json::json!([legacy]);
        fs::write(tmp.path().join("sessions.json"), serde_json::to_vec(&data)?)?;
        let (mut store, mut desk) = Store::open(tmp.path().into())?;
        let mut prompt = Entry::output("You  ·  Claude", "Check the totals");
        prompt.input = true;
        prompt.sent = Some(1_797_600_000);
        let mut reply = Entry::output("Claude", "Totals match.");
        reply.sent = Some(1_797_600_012);
        desk.session_mut().history.extend([prompt, reply]);
        store.save(&mut desk)?;
        drop(store);
        let (_store, desk) = Store::open(tmp.path().into())?;
        let times: Vec<_> = desk.session().history.iter().map(|e| e.sent).collect();
        assert_eq!(times, [None, Some(1_797_600_000), Some(1_797_600_012)]);
        Ok(())
    }
    #[test]
    fn interrupted_background_tasks_are_settled_once_without_restarting() -> Result<()> {
        use Provider::{Claude, Codex};
        for busy in [vec![Claude], vec![Codex], vec![Claude, Codex]] {
            let dir = tempfile::tempdir()?;
            let (mut store, mut desk) = Store::open(dir.path().into())?;
            let s = desk.session_mut();
            for &provider in &busy {
                s.background[provider as usize] = true;
                s.threads[provider as usize].id = Some(provider.name().into());
                for status in ["running", "completed"] {
                    s.subsessions.push_back(crate::model::Subsession {
                        provider,
                        id: status.into(),
                        description: "Check totals".into(),
                        status: status.into(),
                    });
                }
            }
            store.save(&mut desk)?;
            drop(store);
            for _ in 0..2 {
                let (mut store, mut desk) = Store::open(dir.path().into())?;
                let s = desk.session();
                assert!(s.paused && !s.interrupted && !s.background.contains(&true));
                assert_eq!(s.history.len(), busy.len());
                for (note, p) in s.history.iter().zip(&busy) {
                    let expected = format!("{} background work was interrupted", p.name());
                    assert!(note.failed && note.body.starts_with(&expected));
                }
                assert_eq!(s.subsessions.len(), 2 * busy.len());
                for child in &s.subsessions {
                    let expected = if child.id == "running" {
                        "interrupted"
                    } else {
                        "completed"
                    };
                    assert_eq!(child.status, expected);
                    assert_eq!(
                        s.threads[child.provider as usize].id.as_deref(),
                        Some(child.provider.name())
                    );
                }
                store.save(&mut desk)?;
            }
        }
        Ok(())
    }
    #[test]
    fn restored_queues_are_paused_and_do_not_reuse_elevated_permissions() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let (mut store, mut desk) = Store::open(temp.path().into())?;
        let s = desk.session_mut();
        s.folders = vec!["one".into()];
        for p in crate::model::BOTH {
            s.order.route = Route::Single(p);
            s.order.profiles[p as usize].mode = p.modes().last().unwrap().0.into();
            s.push(crate::model::Pending {
                order: s.order.clone(),
                draft: crate::model::Draft {
                    text: p.name().into(),
                    ..Default::default()
                },
            })?;
        }
        store.save(&mut desk)?;
        drop(store);
        let (_, mut restored) = Store::open(temp.path().into())?;
        let s = restored.session_mut();
        assert!(s.paused && s.take_turn().is_none());
        assert!(s.order.profiles.iter().all(|p| !p.unrestricted()));
        s.paused = false;
        for p in crate::model::BOTH {
            let task = s.take_turn().unwrap();
            assert_eq!(task.draft.text, p.name());
            assert_eq!(task.order.profiles[p as usize].mode, p.modes()[0].0);
            s.finish(true);
        }
        Ok(())
    }
    #[test]
    fn new_with_same_folders_is_a_fresh_thread() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let (mut s, mut desk) = Store::open(temp.path().into())?;
        let chat = desk.session_mut();
        chat.folders = vec!["one".into(), "two".into()];
        chat.threads[0].id = Some("previous".into());
        chat.draft.text = "unsent".into();
        chat.interrupted = true;
        desk.new_session(true);
        assert!(desk.session().threads[0].id.is_none());
        assert_eq!(desk.session().folders, desk.sessions[0].folders);
        assert!(desk.session().draft.text.is_empty());
        s.save(&mut desk)?;
        assert!(Store::open(temp.path().into()).is_err());
        drop(s);
        let (_, restored) = Store::open(temp.path().into())?;
        assert_eq!(restored.sessions[0].draft.text, "unsent");
        assert!(restored.sessions[0].paused);
        Ok(())
    }
}
