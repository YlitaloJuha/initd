mod agents;
mod art;
mod chat;
mod chrome;
mod palette;
use art::{Glim, Icon};
mod dialogs;
mod editor;
mod paint;
mod panels;
mod stats;
#[cfg(test)]
mod tests;
mod theme;
mod transcript;

use crate::{
    engine::{Job, Prepared},
    media,
    model::{self, BOTH, Command, Draft, Entry, Pending, Provider, Route, Schedule},
    news, process,
    provider::{self, Installation},
    store::{Desk, Store},
    workspace::{self, Document, Page, Workspace},
};
use anyhow::{Context as _, Result, ensure};
use chrono::{Datelike, Local};
use eframe::egui::{
    self, Button, Color32, ComboBox, Context, Frame, Key, RichText, ScrollArea, Stroke, TextEdit,
    Ui,
};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};
pub(crate) use theme::configure;
use theme::*;

type Reply<T> = std::result::Result<T, String>;
enum Message {
    Provider(Provider, Option<Reply<Installation>>),
    Updated(Provider, Reply<String>),
    Imported(Provider, Reply<crate::usage::history::Imported>),
    Quota(Reply<Vec<crate::usage::Window>>),
    Feed(
        Provider,
        Reply<Vec<news::Item>>,
        Reply<Option<news::Channels>>,
    ),
    Workspace(usize, u64, Workspace),
    GitLines(usize, u64, PathBuf, workspace::LineChanges),
    Listed(usize, u64, PathBuf, Reply<Vec<workspace::Node>>),
    Github(Reply<Page>),
    Cloned(Reply<PathBuf>),
    Attached(usize, Reply<PathBuf>),
    Edited(usize, usize, PathBuf, Reply<PathBuf>),
    Loaded(usize, Reply<Document>, Option<crate::locations::Location>),
    Saved(usize, PathBuf, Reply<Document>),
    UpdatedDocs(usize, u64, Vec<(PathBuf, Reply<Document>)>),
    Texture(PathBuf, bool, Reply<image::RgbaImage>),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Files,
    Changes,
    Sessions,
    Agents,
    Media,
}
#[derive(Clone, PartialEq, Eq)]
enum Dialog {
    None,
    Palette,
    Macro(Provider, String),
    Setup,
    Stats,
    Schedule,
    Updates,
    GitHub,
    Help,
    Terminal(String),
    Update(Provider),
    Unsafe(Provider, String),
    Closing,
    Remove(usize),
}
#[derive(Default)]
struct GithubView {
    committed: bool,
    page: Page,
    busy: bool,
    query: String,
    notice: String,
}
struct Setup {
    info: [Installation; 2],
    checking: [bool; 2],
    updating: [bool; 2],
    next_poll: Instant,
    feed_busy: [bool; 2],
    updates_note: [String; 2],
    pins_only: bool,
    desktop_only: bool,
}
impl Default for Setup {
    fn default() -> Self {
        Self {
            info: Default::default(),
            checking: [false; 2],
            updating: [false; 2],
            next_poll: Instant::now(),
            feed_busy: [false; 2],
            updates_note: Default::default(),
            pins_only: false,
            desktop_only: false,
        }
    }
}
#[derive(Default)]
struct Explorer {
    workspace: Workspace,
    repo: usize,
    loading: bool,
    pending: HashSet<PathBuf>,
    generation: u64,
    docs: Vec<Document>,
    active: Option<usize>,
    jump: Option<crate::locations::Location>,
    close_dirty: Option<usize>,
    stale: HashSet<PathBuf>,
    saving: HashSet<PathBuf>,
    pages: HashMap<PathBuf, editor::Pages>,
    git_lines: HashMap<PathBuf, workspace::LineChanges>,
    line: (usize, usize),
    wrap: Option<bool>,
}
#[derive(Default)]
struct ScheduleForm {
    hour: u32,
    minute: u32,
    weekdays: bool,
}
#[derive(Default)]
struct MacroForm {
    text: String,
    enabled: bool,
}
pub struct App {
    store: Store,
    desk: Desk,
    tx: Sender<Message>,
    rx: Receiver<Message>,
    jobs: HashMap<usize, Job>,
    background_jobs: HashMap<(usize, Provider), Job>,
    setup: Setup,
    palette: palette::Palette,
    stats: stats::View,
    explorer: HashMap<usize, Explorer>,
    tab: Tab,
    sidebar: bool,
    github: GithubView,
    schedule: ScheduleForm,
    macro_form: MacroForm,
    dialog: Dialog,
    paint: paint::Images,
    notice: String,
    save_at: Option<Instant>,
    tick: i64,
    ready_to_close: bool,
    show_history: HashMap<usize, usize>,
    focus_prompt: bool,
    hide_editor: bool,
    hide_chat: bool,
    expand_settings: bool,
    duet_composer: bool,
}
impl App {
    pub fn new(store: Store, desk: Desk) -> Self {
        let (tx, rx) = mpsc::channel();
        let tab = if desk.session().folders.is_empty() {
            Tab::Sessions
        } else {
            Tab::Files
        };
        Self {
            store,
            desk,
            tx,
            rx,
            jobs: HashMap::new(),
            background_jobs: HashMap::new(),
            setup: Setup::default(),
            palette: Default::default(),
            stats: Default::default(),
            explorer: HashMap::new(),
            tab,
            sidebar: true,
            github: GithubView {
                committed: true,
                ..Default::default()
            },
            macro_form: Default::default(),
            schedule: ScheduleForm {
                hour: 9,
                ..Default::default()
            },
            dialog: Dialog::None,
            paint: Default::default(),
            notice: String::new(),
            save_at: None,
            tick: 0,
            ready_to_close: false,
            show_history: HashMap::new(),
            focus_prompt: false,
            hide_editor: false,
            hide_chat: false,
            expand_settings: false,
            duet_composer: false,
        }
    }
    fn background(&self, ctx: &Context, work: impl FnOnce() -> Message + Send + 'static) {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
    }
    fn changed(&mut self, ctx: &Context) {
        self.save_at
            .get_or_insert_with(|| Instant::now() + Duration::from_millis(650));
        ctx.request_repaint_after(Duration::from_millis(700));
    }
    fn save_now(&mut self) -> bool {
        self.save_at = None;
        match self.store.save(&self.desk) {
            Ok(()) => true,
            Err(e) => {
                self.notice = format!("Could not save session · {e:#}");
                false
            }
        }
    }
    fn inspect(&mut self, p: Provider, force: bool, ctx: &Context) {
        let i = p as usize;
        if self.setup.checking[i] || self.setup.updating[i] {
            return;
        }
        let last = &self.setup.info[i];
        let previous_path = last.exe.clone();
        let previous_stamp = last.fingerprint.clone();
        self.setup.checking[i] = true;
        self.background(ctx, move || {
            // PATH can contain slow network shares in a VM. Do all metadata
            // work here and keep the last good catalogue until the reply.
            let exe = process::locate(p.cli());
            if !force
                && previous_path == exe.clone().unwrap_or_default()
                && previous_stamp == exe.as_deref().and_then(process::fingerprint)
            {
                return Message::Provider(p, None);
            }
            Message::Provider(
                p,
                Some(
                    exe.context("CLI not found")
                        .and_then(|path| provider::inspect(p, path))
                        .map_err(|e| format!("{e:#}")),
                ),
            )
        });
    }
    fn feeds(&mut self, ctx: &Context) {
        for p in BOTH {
            self.inspect(p, true, ctx);
            let i = p as usize;
            if self.setup.feed_busy[i] {
                continue;
            }
            self.setup.feed_busy[i] = true;
            self.setup.updates_note[i].clear();
            let cache = self.store.dir.clone();
            let conditional = self.desk.news.items.iter().any(|e| e.provider == p);
            let versions_cached = !self.desk.news.channels[i].latest.is_empty();
            self.background(ctx, move || {
                Message::Feed(
                    p,
                    news::fetch(p, &cache, conditional).map_err(|e| format!("{e:#}")),
                    news::versions(p, &cache, versions_cached).map_err(|e| format!("{e:#}")),
                )
            });
        }
        self.desk.news.checked = Local::now().timestamp();
        self.changed(ctx);
    }
    fn refresh(&mut self, ctx: &Context, i: usize) {
        // A background provider can finish while a different session is open
        // on the same folders. Only the visible tree needs to be rescanned.
        let current = self.desk.active;
        if i != current
            && !self.desk.sessions[i].folders.iter().any(|a| {
                self.desk.sessions[current]
                    .folders
                    .iter()
                    .any(|b| a.starts_with(b) || b.starts_with(a))
            })
        {
            return;
        }
        let i = current;
        let dirs = self.desk.sessions[i].folders.clone();
        let state = self.explorer.entry(i).or_default();
        state.generation += 1;
        let version = state.generation;
        state.pending.clear();
        state.git_lines.clear();
        if dirs.is_empty() {
            state.workspace = Workspace::default();
            state.loading = false;
            return;
        }
        state.loading = true;
        self.refresh_documents(ctx, i);
        self.background(ctx, move || {
            Message::Workspace(i, version, workspace::scan(dirs))
        });
    }
    fn refresh_documents(&self, ctx: &Context, i: usize) {
        let state = &self.explorer[&i];
        let version = state.generation;
        if !state.docs.is_empty() {
            let paths = state
                .docs
                .iter()
                .map(|d| d.path.clone())
                .collect::<Vec<_>>();
            let roots = self.desk.sessions[i].folders.clone();
            self.background(ctx, move || {
                Message::UpdatedDocs(
                    i,
                    version,
                    paths
                        .into_iter()
                        .map(|p| {
                            let result =
                                Document::open(p.clone(), &roots).map_err(|e| e.to_string());
                            (p, result)
                        })
                        .collect(),
                )
            });
        }
    }
    fn add_folders(&mut self, mut new: Vec<PathBuf>, ctx: &Context) {
        if new.is_empty() {
            return;
        }
        let s = self.desk.session();
        let fresh = !s.history.is_empty()
            || !s.queue.is_empty()
            || s.interrupted
            || self.desk.schedules.iter().any(|a| a.session == s.id);
        let mut dirs = if fresh { vec![] } else { s.folders.clone() };
        dirs.append(&mut new);
        match model::folders(&dirs) {
            Ok(valid) => {
                if fresh {
                    self.desk.new_session(false);
                }
                self.desk.session_mut().folders = valid;
                self.tab = Tab::Files;
                self.sidebar = true;
                self.focus_prompt = true;
                if fresh {
                    self.activate(ctx, self.desk.active);
                } else {
                    self.refresh(ctx, self.desk.active);
                }
                self.changed(ctx);
            }
            Err(e) => self.notice = e.to_string(),
        }
    }
    fn activate(&mut self, ctx: &Context, i: usize) {
        self.desk.active = i;
        self.focus_prompt = true;
        self.hide_editor = false;
        self.hide_chat = false;
        self.notice.clear();
        // Keep only one file index. Moving it to a new session with the same
        // folders is constant time. Open documents stay with their session.
        let dirs = &self.desk.sessions[i].folders;
        let mut cached = None;
        for (&other, state) in &mut self.explorer {
            if other == i || (state.workspace.roots.is_empty() && !state.loading) {
                continue;
            }
            if !state.loading && state.workspace.roots == *dirs {
                cached = Some(std::mem::take(&mut state.workspace));
            } else {
                state.workspace = Workspace::default();
            }
            state.generation += 1;
            state.loading = false;
            state.pending.clear();
            state.git_lines.clear();
        }
        let state = self.explorer.entry(i).or_default();
        if let Some(ws) = cached {
            state.workspace = ws;
            state.generation += 1;
            state.loading = false;
            state.pending.clear();
            self.refresh_documents(ctx, i);
        } else if state.workspace.roots != *dirs && !state.loading {
            self.refresh(ctx, i);
        }
        self.changed(ctx);
    }
    fn new_chat(&mut self, ctx: &Context, same: bool) {
        self.desk.new_session(same);
        self.activate(ctx, self.desk.active);
        self.tab = if same { Tab::Files } else { Tab::Sessions };
    }
    fn messages(&mut self, ctx: &Context) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Message::Imported(p, result) => self.stats.finish_import(p, result),
                Message::Quota(result) => self.stats.finish_quota(result),
                Message::Provider(p, result) => {
                    let i = p as usize;
                    self.setup.checking[i] = false;
                    let Some(result) = result else { continue };
                    if let Ok(info) = &result
                        && self.desk.news.record(p, &info.version, &info.models)
                    {
                        self.changed(ctx);
                    }
                    self.setup.info[i] = result.unwrap_or_else(|notice| Installation {
                        notice,
                        ..Default::default()
                    });
                }
                Message::Updated(p, res) => {
                    self.setup.updating[p as usize] = false;
                    self.notice = res.unwrap_or_else(|e| e);
                    if self.notice.is_empty() {
                        self.notice = "Update finished.".into();
                    }
                    self.inspect(p, true, ctx);
                }
                Message::Feed(p, result, versions) => {
                    let i = p as usize;
                    self.setup.feed_busy[i] = false;
                    let mut errors = Vec::new();
                    match versions {
                        Ok(Some(tags)) => {
                            let seen = &self.desk.news.channels[i].latest;
                            if &tags.latest != seen && tags.newer(&self.setup.info[i].version) {
                                self.desk.news.changes.insert(
                                    0,
                                    format!("{} · Newer CLI on npm · {}", p.name(), tags.latest),
                                );
                                self.desk.news.changes.truncate(12);
                            }
                            self.desk.news.channels[i] = tags;
                            self.changed(ctx);
                        }
                        Ok(None) => {}
                        Err(e) => errors.push(format!("{} versions · {e}", p.name())),
                    }
                    match result {
                        Ok(items) => {
                            self.desk.news.merge(items);
                            self.changed(ctx);
                        }
                        Err(e) => errors.push(format!("{} feed · {e}", p.name())),
                    }
                    self.setup.updates_note[i] = errors.join("\n");
                }
                Message::Workspace(i, g, w) => {
                    if let Some(state) = self.explorer.get_mut(&i)
                        && state.generation == g
                    {
                        let previous = state.workspace.tabs().get(state.repo).cloned();
                        state.workspace = w;
                        state.loading = false;
                        state.pending.clear();
                        let tabs = state.workspace.tabs();
                        state.repo = previous
                            .and_then(|path| tabs.iter().position(|p| *p == path))
                            .unwrap_or_else(|| state.repo.min(tabs.len().saturating_sub(1)));
                        if self.dialog == Dialog::Palette {
                            self.palette.refresh();
                        }
                    }
                }
                Message::GitLines(i, g, path, lines) => {
                    if let Some(ex) = self.explorer.get_mut(&i)
                        && ex.generation == g
                        && ex.git_lines.contains_key(&path)
                    {
                        ex.git_lines.insert(path, lines);
                    }
                }
                Message::Listed(i, g, dir, result) => {
                    if let Some(state) = self.explorer.get_mut(&i)
                        && state.generation == g
                    {
                        state.pending.remove(&dir);
                        match result {
                            Ok(nodes) => {
                                state.workspace.children.insert(dir, nodes);
                            }
                            Err(e) => self.notice = e,
                        }
                    }
                }
                Message::Github(result) => {
                    self.github.busy = false;
                    match result {
                        Ok(mut page) => {
                            self.github.page.items.append(&mut page.items);
                            self.github.page.cursor = page.cursor;
                            if self.github.page.items.is_empty() {
                                self.github.notice = "No matching repositories.".into();
                            }
                        }
                        Err(e) => self.github.notice = e,
                    }
                }
                Message::Cloned(result) => {
                    self.github.busy = false;
                    match result {
                        Ok(dir) => {
                            self.dialog = Dialog::None;
                            self.add_folders(vec![dir], ctx);
                        }
                        Err(e) => self.github.notice = e,
                    }
                }
                Message::Attached(i, result) => {
                    self.paint.busy = self.paint.busy.saturating_sub(1);
                    match result {
                        Ok(path) => {
                            let images = &mut self.desk.sessions[i].draft.images;
                            if images.len() < 8 {
                                images.push(path);
                                self.changed(ctx);
                            } else {
                                self.notice = "Maximum of eight images per prompt.".into();
                            }
                        }
                        Err(e) => self.notice = e,
                    }
                }
                Message::Edited(i, n, before, result) => {
                    self.paint.busy = self.paint.busy.saturating_sub(1);
                    match result {
                        Ok(path) => {
                            let images = &mut self.desk.sessions[i].draft.images;
                            if let Some(img) = images.get_mut(n).filter(|v| **v == before) {
                                *img = path;
                                self.changed(ctx);
                            } else if let Some(img) = images.iter_mut().find(|img| **img == before)
                            {
                                *img = path;
                                self.changed(ctx);
                            }
                        }
                        Err(e) => self.notice = e,
                    }
                }
                Message::Texture(path, full, res) => {
                    self.paint.loaded(ctx, path, full, res, &mut self.notice)
                }
                Message::Saved(i, path, result) => {
                    if let Some(ex) = self.explorer.get_mut(&i) {
                        ex.saving.remove(&path);
                        match result {
                            Ok(saved) => {
                                if let Some(doc) = ex.docs.iter_mut().find(|d| d.path == path) {
                                    doc.acknowledge(saved);
                                    ex.stale.remove(&path);
                                }
                                self.refresh(ctx, i);
                            }
                            Err(e) => {
                                let message = format!("Could not save {} · {e}", file_name(&path));
                                // Every queue sharing this file waited for the
                                // save. Let the owner resolve it before a CLI
                                // can start on the old revision.
                                for s in &mut self.desk.sessions {
                                    if !s.queue.is_empty()
                                        && !s.paused
                                        && s.folders.iter().any(|r| path.starts_with(r))
                                    {
                                        s.paused = true;
                                        s.note(format!("Queue paused · {message}"), true);
                                    }
                                }
                                self.notice = message;
                                self.changed(ctx);
                            }
                        }
                    }
                }
                Message::UpdatedDocs(i, g, docs) => {
                    if let Some(ex) = self.explorer.get_mut(&i)
                        && ex.generation == g
                    {
                        for (path, loaded) in docs {
                            if ex.saving.contains(&path) {
                                continue;
                            }
                            if let Some(doc) = ex.docs.iter_mut().find(|d| d.path == path) {
                                match loaded {
                                    Ok(updated) if !doc.dirty() => {
                                        if !doc.same_revision(&updated) {
                                            *doc = updated;
                                            ex.pages.remove(&path);
                                        }
                                        ex.stale.remove(&path);
                                    }
                                    Ok(updated) if doc.same_revision(&updated) => {
                                        ex.stale.remove(&path);
                                    }
                                    _ => {
                                        ex.stale.insert(path);
                                    }
                                }
                            }
                        }
                    }
                }
                Message::Loaded(i, res, jump) => match res {
                    Ok(doc) => {
                        if !self.desk.sessions[i]
                            .folders
                            .iter()
                            .any(|d| doc.path.starts_with(d))
                        {
                            continue;
                        }
                        let explorer = self.explorer.entry(i).or_default();
                        let index = explorer
                            .docs
                            .iter()
                            .position(|d| d.path == doc.path)
                            .unwrap_or_else(|| {
                                explorer.docs.push(doc);
                                explorer.docs.len() - 1
                            });
                        explorer.active = Some(index);
                        explorer.jump = jump;
                        if i == self.desk.active {
                            let path = &explorer.docs[index].path;
                            if let Some((n, _)) = explorer
                                .workspace
                                .tabs()
                                .iter()
                                .enumerate()
                                .filter(|(_, r)| path.starts_with(r))
                                .max_by_key(|(_, p)| p.as_os_str().len())
                            {
                                explorer.repo = n;
                            }
                            self.hide_editor = false;
                            if let Some(job) = self.jobs.get_mut(&i) {
                                job.focus_review = false;
                            }
                        }
                    }
                    Err(e) => self.notice = e,
                },
            }
        }
    }
    fn queue(&mut self, ctx: &Context) -> Result<()> {
        let s = self.desk.session();
        let mut order = s.order.clone();
        match model::command(&s.draft.text, order.route) {
            Command::Prompt => {}
            Command::Compact => {
                ensure!(s.draft.images.is_empty(), "Remove images before compacting");
                order.compact = true;
            }
            Command::Terminal(name) => {
                self.dialog = Dialog::Terminal(name);
                return Ok(());
            }
            Command::Help => {
                self.dialog = Dialog::Help;
                return Ok(());
            }
            Command::Unsupported => {
                self.notice =
                    "Unknown command. Use the provider’s terminal for interactive commands.".into();
                return Ok(());
            }
            action => {
                self.desk.session_mut().draft.text.clear();
                match action {
                    Command::Providers => self.dialog = Dialog::Setup,
                    Command::Stats | Command::Limits => {
                        self.stats.section = if action == Command::Limits {
                            stats::Section::Limits
                        } else {
                            stats::Section::Tokens
                        };
                        self.dialog = Dialog::Stats;
                    }
                    Command::New | Command::Same => self.new_chat(ctx, action == Command::Same),
                    Command::Sessions => self.show_tab(ctx, Tab::Sessions),
                    _ => {}
                }
                self.changed(ctx);
                return Ok(());
            }
        }
        let pending = Pending {
            order,
            draft: s.draft.clone(),
        };
        Prepared::from(&pending, s, &self.setup.info)?;
        self.desk.session_mut().push(pending)?;
        self.desk.session_mut().draft = Draft::default();
        self.focus_prompt = true;
        self.notice.clear();
        ctx.request_repaint();
        self.changed(ctx);
        Ok(())
    }
    fn compact(&mut self, ctx: &Context) -> Result<()> {
        let s = self.desk.session();
        let mut order = s.order.clone();
        order.compact = true;
        let pending = Pending {
            order,
            draft: Draft::default(),
        };
        Prepared::from(&pending, s, &self.setup.info)?;
        self.desk.session_mut().push(pending)?;
        self.changed(ctx);
        Ok(())
    }

    fn all_jobs(&self) -> impl Iterator<Item = &Job> {
        self.jobs.values().chain(self.background_jobs.values())
    }

    fn provider_busy(&self, p: Provider) -> bool {
        self.all_jobs().any(|j| j.route.providers().contains(&p))
    }

    fn session_jobs(&self, index: usize) -> impl Iterator<Item = &Job> {
        self.jobs.get(&index).into_iter().chain(
            BOTH.into_iter()
                .filter_map(move |p| self.background_jobs.get(&(index, p))),
        )
    }

    fn waiting_for_background(&self, i: usize) -> bool {
        let s = &self.desk.sessions[i];
        let Some(next) = s.queue.front() else {
            return false;
        };
        match next.order.route {
            Route::Duet => s.background.contains(&true),
            Route::Single(p) => self.background_jobs.get(&(i, p)).is_some_and(|job| {
                !job.sides[p as usize].requests.is_empty()
                    || Prepared::from(next, s, &self.setup.info)
                        .is_ok_and(|plan| !job.compatible(&plan))
            }),
        }
    }

    fn drain_background(&mut self, ctx: &Context, i: usize) {
        for p in BOTH {
            let Some(job) = self.background_jobs.get_mut(&(i, p)) else {
                continue;
            };
            let s = &mut self.desk.sessions[i];
            let before = (s.history.len(), s.ledger.records.len());
            let ended = job.drain(s, ctx);
            let changed = before != (s.history.len(), s.ledger.records.len());
            if ended {
                self.background_jobs.remove(&(i, p));
            }
            if ended || changed {
                self.save_now();
                self.refresh(ctx, i);
                ctx.request_repaint();
            }
        }
    }

    fn dispatch(&mut self, ctx: &Context) {
        let closing =
            self.dialog == Dialog::Closing || ctx.input(|i| i.viewport().close_requested());
        for i in 0..self.desk.sessions.len() {
            self.drain_background(ctx, i);
            let s = &mut self.desk.sessions[i];
            if let Some(j) = self.jobs.get_mut(&i) {
                let before = (s.history.len(), s.ledger.records.len());
                if j.drain(s, ctx) {
                    if let Some(job) = self.jobs.remove(&i)
                        && job.background()
                        && let Route::Single(p) = job.route
                    {
                        self.background_jobs.insert((i, p), job);
                    }
                    self.save_now();
                    self.refresh(ctx, i);
                    ctx.request_repaint();
                } else if before != (s.history.len(), s.ledger.records.len()) {
                    self.changed(ctx);
                }
                continue;
            }
            if closing || s.paused || s.interrupted || self.waiting_for_background(i) {
                continue;
            }
            let s = &mut self.desk.sessions[i];
            let Some(first) = s.queue.front() else {
                continue;
            };
            if self.explorer.values().any(|ex| {
                ex.saving
                    .iter()
                    .any(|p| s.folders.iter().any(|r| p.starts_with(r)))
            }) {
                continue;
            }
            if first
                .order
                .route
                .providers()
                .iter()
                .any(|&p| self.setup.updating[p as usize] || self.setup.checking[p as usize])
            {
                continue;
            }
            let Some(pending) = s.take_turn() else {
                continue;
            };
            let prepared = match Prepared::from(&pending, s, &self.setup.info) {
                Ok(prepared) => prepared,
                Err(e) => {
                    s.finish(false);
                    s.queue.push_front(pending);
                    s.note(e.to_string(), true);
                    self.changed(ctx);
                    continue;
                }
            };
            let text = if pending.order.compact {
                "/compact".into()
            } else {
                pending.draft.text.clone()
            };
            s.history.push(Entry {
                author: format!("You  ·  {}", pending.order.route.name()),
                body: text,
                files: pending.draft.inputs(),
                macros: pending.macros(),
                questions: vec![],
                locations: vec![],
                input: true,
                failed: false,
            });
            if !self.save_now() {
                let s = &mut self.desk.sessions[i];
                s.history.pop();
                s.queue.push_front(pending);
                s.finish(false);
                continue;
            }
            let job = if let Route::Single(p) = pending.order.route
                && let Some(mut job) = self.background_jobs.remove(&(i, p))
            {
                if let Err(e) = job.follow_up(prepared, &pending) {
                    self.background_jobs.insert((i, p), job);
                    let s = &mut self.desk.sessions[i];
                    s.finish(false);
                    s.queue.push_front(pending);
                    s.note(e.to_string(), true);
                    self.save_now();
                    continue;
                }
                job
            } else {
                Job::start(prepared, ctx.clone())
            };
            self.jobs.insert(i, job);
            ctx.request_repaint();
        }
    }
    fn timers(&mut self, ctx: &Context) {
        if self.dialog == Dialog::Closing || ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        if Instant::now() >= self.setup.next_poll {
            for p in BOTH {
                self.inspect(p, false, ctx);
            }
            self.setup.next_poll = Instant::now() + Duration::from_secs(60);
        }
        let now = Local::now();
        if self.tick != now.timestamp() / 60 {
            self.tick = now.timestamp() / 60;
            if self.desk.news.watch && now.timestamp() - self.desk.news.checked >= 24 * 3600 {
                self.feeds(ctx);
            }
            let mut fired = false;
            for a in &mut self.desk.schedules {
                if !a.due(now) {
                    continue;
                }
                a.last_day = Some(now.num_days_from_ce());
                let Some(s) = self.desk.sessions.iter_mut().find(|s| s.id == a.session) else {
                    a.enabled = false;
                    continue;
                };
                let result = if s.paused
                    || s.interrupted
                    || !s.queue.is_empty()
                    || s.background.contains(&true)
                {
                    "Skipped · session busy or paused".to_owned()
                } else if a
                    .task
                    .order
                    .route
                    .providers()
                    .iter()
                    .any(|p| a.task.order.profiles[*p as usize].unrestricted())
                {
                    "Skipped · unrestricted access".into()
                } else {
                    match s.push(a.task.clone()) {
                        Ok(()) => "Queued".into(),
                        Err(e) => e.to_string(),
                    }
                };
                a.status = format!("{} · {result}", now.format("%d %b %H:%M"));
                fired = true;
            }
            if fired {
                self.save_now();
            }
        }
        let wake = if self.desk.schedules.iter().any(|a| a.enabled) {
            Duration::from_secs((60 - now.timestamp().rem_euclid(60)) as u64)
        } else {
            Duration::from_secs(60)
        };
        ctx.request_repaint_after(
            wake.min(
                self.setup
                    .next_poll
                    .saturating_duration_since(Instant::now()),
            ),
        );
    }
    fn render(&mut self, ctx: &Context) {
        if self.ready_to_close {
            return;
        }
        self.messages(ctx);
        self.timers(ctx);
        if !self.explorer.contains_key(&self.desk.active) {
            self.refresh(ctx, self.desk.active);
        }
        self.dispatch(ctx);
        if self.save_at.is_some_and(|t| Instant::now() >= t) {
            self.save_now();
        }
        if ctx.input(|i| i.viewport().close_requested())
            && (!self.ready_to_exit()
                || self.dirty()
                || self.paint.editor.is_some()
                || !self.save_now())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.dialog = Dialog::Closing;
        }
        self.frame(ctx);
        self.dialogs(ctx);
        if self.dialog == Dialog::None {
            self.annotation(ctx);
        }
    }
    fn ready_to_exit(&self) -> bool {
        self.jobs.is_empty()
            && self.background_jobs.is_empty()
            && self.explorer.values().all(|ex| ex.saving.is_empty())
            && self.paint.busy == 0
            && !self.setup.updating.contains(&true)
            && !self.github.busy
    }
    fn dirty(&self) -> bool {
        self.explorer
            .values()
            .any(|e| e.docs.iter().any(Document::dirty))
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.render(ctx);
    }
}
impl Drop for App {
    fn drop(&mut self) {
        let _ = self.store.save(&self.desk);
    }
}
