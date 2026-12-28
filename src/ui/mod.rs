mod about;
mod agents;
mod alerts;
mod art;
mod chat;
mod chrome;
mod code;
mod palette;
mod trees;
use art::{Flick, Icon};
use motion::dots::{self, Sign};
use motion::tooltip::{self, Tip};
mod automation;
mod awake;
mod caret;
mod dialogs;
#[cfg(any(windows, target_os = "macos"))]
mod dock;
mod documents;
mod editor;
mod find;
mod hints;
mod history;
mod info;
mod loose;
mod mascot;
mod motion;
mod notices;
mod onboarding;
use hints::KeyHint;
mod paint;
mod panels;
mod plugins;
mod preferences;
mod prompt_preview;
mod provider_status;
mod providers;
mod rank;
mod rows;
mod session_labels;
mod session_tabs;
mod settings;
mod sheet;
mod skillopt;
mod stacks;
mod stats;
mod suggest;
#[cfg(any(windows, target_os = "macos"))]
mod terminal;
#[cfg(test)]
mod tests;
mod theme;
mod transcript;
#[cfg(any(windows, target_os = "macos"))]
mod webview;
pub(crate) use notices::Notices;
#[cfg(all(target_os = "macos", debug_assertions))]
pub(crate) use webview::check_webview;
#[cfg(target_os = "macos")]
pub(crate) use webview::{add_edit_menu, deliver_control_tab};

use crate::{
    engine::{Job, Prepared},
    media,
    model::{self, BOTH, Command, Draft, Entry, Pending, Provider, Route, Schedule},
    news, process,
    provider::{self, Installation},
    store::{Desk, Notify, Store},
    text,
    workspace::{self, Document, Page, Workspace},
};
use anyhow::{Context as _, Result, bail, ensure};
use eframe::egui::{
    self, Button, Color32, ComboBox, Context, Frame, Key, RichText, ScrollArea, Stroke, TextEdit,
    Ui,
};
use jiff::ZonedDateTime as Local;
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
    Trees(Reply<trees::Outcome>),
    Provider(Provider, Option<Reply<Installation>>),
    Connecting(Provider, provider::setup::Event),
    Connected(Provider, Reply<Installation>),
    Updated(Provider, Reply<String>),
    Imported(Provider, Reply<crate::usage::history::Imported>),
    Quota(Reply<Vec<crate::usage::Window>>),
    InitdVersion(Option<String>),
    Feed(Provider, Reply<Vec<news::Item>>),
    Versions(Provider, Reply<Option<news::Channels>>),
    Workspace(usize, u64, Workspace),
    GitLines(usize, u64, PathBuf, workspace::LineChanges),
    Listed(usize, u64, PathBuf, Reply<Vec<workspace::Node>>),
    Github(Reply<Page>),
    Cloned(Reply<PathBuf>),
    ImageSaved(usize, usize, Reply<PathBuf>),
    Loaded(usize, Reply<Document>, Option<crate::locations::Location>),
    Saved(usize, PathBuf, Reply<Document>),
    UpdatedDocs(usize, u64, Vec<(PathBuf, Reply<Document>)>),
    Texture(PathBuf, bool, Reply<image::RgbaImage>),
    /// Where the lines of comments are, just before they are sent.
    Looked(Vec<crate::review::Found>, Vec<String>),
    Committed(workspace::commit::Order, Reply<workspace::commit::Done>),
    Pushed(Box<workspace::push::Order>, Reply<workspace::push::Done>),
    /// Whether an earlier push is on the server now, and whether that was the last look.
    Landed(
        PathBuf,
        Box<workspace::push::Plan>,
        workspace::push::There,
        bool,
    ),
    Requested(
        PathBuf,
        Box<workspace::host::Order>,
        Reply<workspace::host::Done>,
    ),
    Restored(String, bool, Reply<workspace::turns::Outcome>),
    /// The files of a temporary folder have a place of their own, or stayed.
    Kept(PathBuf, Reply<PathBuf>),
    Plugins(Provider, plugins::Event),
    /// How the folders and files of a chat look now, and when to look again.
    Glanced(
        String,
        Vec<PathBuf>,
        Box<workspace::glance::Glance>,
        Duration,
    ),
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Files,
    Changes,
    Sessions,
    Agents,
}
#[derive(Clone, PartialEq, Eq)]
enum Dialog {
    Worktrees,
    None,
    EditSession(usize),
    #[cfg(any(windows, target_os = "macos"))]
    DiscardNote(u64),
    #[cfg(any(windows, target_os = "macos"))]
    ProjectCommands,
    /// Worktrees that a saved command can set up, and whether to stop asking.
    #[cfg(any(windows, target_os = "macos"))]
    SetUp(Vec<PathBuf>, bool),
    SessionTemplates,
    Palette,
    Code,
    Macro(Provider, String),
    PromptPreview,
    Appearance,
    Chat,
    Notifications,
    Learning,
    Plugins,
    About,
    Stack,
    Setup,
    Connect(Provider),
    Stats,
    Commit,
    Review,
    Push,
    Reply,
    Schedule,
    GitHub,
    NewFile {
        folder: PathBuf,
        name: String,
        error: String,
        focus: bool,
    },
    Help,
    Terminal(String),
    Unsafe(Provider, String),
    Closing,
    Remove(usize),
}
impl Dialog {
    /// Whether it is one of the pages in the settings window.
    fn settings(&self) -> bool {
        matches!(
            self,
            Self::Appearance
                | Self::Chat
                | Self::Notifications
                | Self::Setup
                | Self::Plugins
                | Self::Learning
                | Self::About
        )
    }
}
#[derive(Default)]
struct GithubView {
    committed: bool,
    page: Page,
    busy: bool,
    query: String,
    notice: String,
}
#[derive(Default)]
enum VersionCheck {
    #[default]
    Unchecked,
    Checking,
    Checked(Instant),
    Failed(String),
}
impl VersionCheck {
    fn fresh(&self) -> bool {
        matches!(self, Self::Checked(at) if at.elapsed() < Duration::from_secs(3600))
    }
}
struct Setup {
    info: [Installation; 2],
    environment: provider::setup::Environment,
    connections: [onboarding::Connection; 2],
    checking: [bool; 2],
    updating: [bool; 2],
    confirm_update: Option<Provider>,
    update_result: [Option<Reply<String>>; 2],
    next_poll: Instant,
    feed_busy: [bool; 2],
    versions: [VersionCheck; 2],
    updates_note: [String; 2],
    jump_to_updates: bool,
    pins_only: bool,
    desktop_only: bool,
    /// The release that is open in the list, by its address and title.
    release: Option<(String, String)>,
    /// Reads the latest versions. Tests stay offline.
    latest: fn(Provider, &Path, bool) -> Result<Option<news::Channels>>,
}
impl Setup {
    // The CLI binary can stay unchanged when the provider rejects a cached
    // login. Invalidate the affected side before dispatching any more work.
    fn sync_auth(&mut self, job: &mut Job) {
        for (info, live) in self.info.iter_mut().zip(&mut job.sides) {
            if std::mem::take(&mut live.sign_in_required) {
                info.signed_in = false;
            }
        }
    }
}
impl Default for Setup {
    fn default() -> Self {
        Self {
            info: Default::default(),
            environment: Default::default(),
            connections: Default::default(),
            checking: [false; 2],
            updating: [false; 2],
            confirm_update: None,
            update_result: Default::default(),
            next_poll: Instant::now(),
            feed_busy: [false; 2],
            versions: Default::default(),
            updates_note: Default::default(),
            jump_to_updates: false,
            pins_only: false,
            desktop_only: false,
            release: None,
            latest: if cfg!(test) {
                |_, _, _| anyhow::bail!("Tests do not ask npm")
            } else {
                news::versions
            },
        }
    }
}
// Only track successful opens in this session, never persist browsing history.
fn remember_file(files: &mut Vec<PathBuf>, path: &Path) {
    files.retain(|p| p != path);
    files.insert(0, path.to_owned());
    files.truncate(3);
}

#[derive(Default)]
struct Explorer {
    recent_files: Vec<PathBuf>,
    code: code::View,
    #[cfg(any(windows, target_os = "macos"))]
    parked: Option<dock::Dock>,
    workspace: Workspace,
    repo: usize,
    loading: bool,
    pending: HashSet<PathBuf>,
    /// Folders whose list is from before the last refresh. It stays until the new one is there.
    relist: HashSet<PathBuf>,
    /// Folders that could not be read, until the next refresh.
    unread: HashSet<PathBuf>,
    /// Files that a reply just made or changed. The next refresh lights them up.
    touched: Vec<PathBuf>,
    flash: motion::Flash,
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
    find: Option<editor::Find>,
    trail: editor::Trail,
}
impl Explorer {
    /// The files of a folder are in another one now. What is open stays open, with its edits.
    fn follow(&mut self, from: &Path, to: &Path) {
        let there = |path: &Path| model::follow(path, from, to);
        for doc in &mut self.docs {
            doc.path = there(&doc.path);
        }
        for path in &mut self.recent_files {
            *path = there(path);
        }
        self.pages = (self.pages.drain())
            .map(|(path, pages)| (there(&path), pages))
            .collect();
        self.stale = self.stale.drain().map(|path| there(&path)).collect();
        self.trail.follow(there);
    }
    /// Close files in folders that left the session, keeping the active one if it stays.
    fn forget_folders(&mut self, gone: impl Fn(&Path) -> bool) {
        let active = self
            .active
            .and_then(|i| self.docs.get(i))
            .map(|d| d.path.clone());
        if active.as_deref().is_some_and(&gone) {
            self.find = None;
        }
        self.docs.retain(|d| !gone(&d.path));
        self.active = self
            .docs
            .iter()
            .position(|d| Some(&d.path) == active.as_ref())
            .or_else(|| self.docs.len().checked_sub(1));
        self.close_dirty = None;
        self.stale.retain(|path| !gone(path));
        self.pages.retain(|path, _| !gone(path));
        self.workspace = Workspace::default();
        self.repo = 0;
    }
}
#[derive(Default)]
struct ScheduleForm {
    error: String,
    updating: Option<usize>,
    start_paused: bool,
    saved: bool,
    selection: automation::Selection,
    source: Option<(String, Vec<PathBuf>)>,
}
#[derive(Default)]
struct MacroForm {
    text: String,
    enabled: bool,
}
pub struct App {
    trees: trees::Manager,
    #[cfg(any(windows, target_os = "macos"))]
    dock: dock::Dock,
    #[cfg(any(windows, target_os = "macos"))]
    html: Option<transcript::html::Inline>,
    store: Store,
    desk: Desk,
    tx: Sender<Message>,
    rx: Receiver<Message>,
    jobs: HashMap<usize, Job>,
    background_jobs: HashMap<(usize, Provider), Job>,
    setup: Setup,
    /// The file list started before the window, for the first scan to use.
    pub(crate) files: Option<workspace::Ahead>,
    palette: palette::Palette,
    stats: stats::View,
    commits: history::View,
    commit: Option<history::Inspection>,
    review: Option<history::Review>,
    past: Option<history::Past>,
    /// The repositories where files of a reply are being put back.
    undoing: Option<Vec<PathBuf>>,
    drafts: HashMap<PathBuf, history::Draft>,
    outbox: history::Outbox,
    pushes: HashMap<PathBuf, history::Push>,
    /// The checkout in the Push view.
    pushing: Option<PathBuf>,
    /// The tools of Git hosts. None looks for them when they are needed.
    tools: Option<workspace::host::Tools>,
    explorer: HashMap<usize, Explorer>,
    tab: Tab,
    sidebar: bool,
    github: GithubView,
    schedule: ScheduleForm,
    macro_form: MacroForm,
    learning: skillopt::Learning,
    plugins: plugins::View,
    sheet: sheet::Sheet,
    /// What the sheet shows, unless it is a plugin.
    page: Option<settings::Page>,
    info: info::Info,
    /// The temporary folder whose files are on their way out.
    keeping: Option<PathBuf>,
    session_editor: session_labels::Editor,
    dialog: Dialog,
    documents: documents::Documents,
    paint: paint::Images,
    markdown_images: editor::Images,
    stacks: stacks::Stacks,
    chat_find: Option<transcript::Find>,
    notice: String,
    /// Where the main chat's composer was drawn this frame, for the notice
    /// popover. Empty while the composer is hidden.
    composer_area: Option<egui::Rect>,
    save_at: Option<Instant>,
    tick: i64,
    awake: awake::Awake,
    /// Made before the window, so that a click cannot come too early.
    pub(crate) notices: Notices,
    ready_to_close: bool,
    show_history: HashMap<usize, usize>,
    focus_prompt: bool,
    focus_request: bool,
    /// The request the keyboard is in, by session, provider and request id.
    asking: Option<(usize, Provider, u64)>,
    /// When a request that went away gave the keyboard back.
    returned: Option<Instant>,
    /// A link chosen in a plan that waits for approval.
    plan_link: Option<transcript::Action>,
    dialog_return_focus: Option<egui::Id>,
    /// Closed session tabs, and files with their session. The last goes first.
    closed: Vec<(usize, Option<PathBuf>)>,
    /// A press of the mouse button for back, or else forward, and its place.
    side_button: Option<(bool, egui::Pos2)>,
    /// The pointer is on a tab, where a drag must not move the window.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    on_tab: bool,
    suggestions: suggest::Suggestions,
    hide_editor: bool,
    hide_chat: bool,
    checking_initd: bool,
    initd_check_failed: bool,
}
impl App {
    pub fn new(store: Store, mut desk: Desk) -> Self {
        // An older profile can have idle consent without the new opt-in switches.
        if !desk.skills.allows_sleep() {
            desk.skills.sleep_enabled = false;
            desk.skills.idle = None;
        }
        desk.show_session(desk.active);
        desk.appearance.chat_size = desk.appearance.chat_size.clamp(11, 24);
        desk.appearance.code_size = desk.appearance.code_size.clamp(10, 22);
        desk.appearance.width = desk.appearance.width.clamp(640, 1160);
        desk.appearance.glow = desk.appearance.glow.min(140);
        // Settled once. The alert has its own switch from then on.
        let notify = if desk.appearance.alerts {
            Notify::Away
        } else {
            Notify::Never
        };
        desk.appearance.notify_done.get_or_insert(notify);
        desk.appearance.notify_asks.get_or_insert(notify);
        if desk.appearance.theme != theme::JETBRAINS_GREY
            && desk.appearance.theme >= theme::PRESETS.len() + desk.themes.len()
        {
            desk.appearance.theme = 0;
        }
        let (tx, rx) = mpsc::channel();
        Self {
            trees: trees::Manager::load(&store.dir),
            #[cfg(any(windows, target_os = "macos"))]
            dock: dock::Dock::for_session(desk.active),
            #[cfg(any(windows, target_os = "macos"))]
            html: None,
            store,
            desk,
            tx,
            rx,
            jobs: HashMap::new(),
            background_jobs: HashMap::new(),
            setup: Setup::default(),
            files: None,
            palette: Default::default(),
            stats: Default::default(),
            commits: Default::default(),
            commit: None,
            review: None,
            past: None,
            undoing: None,
            drafts: Default::default(),
            outbox: Default::default(),
            pushes: Default::default(),
            pushing: None,
            tools: None,
            explorer: HashMap::new(),
            tab: Tab::Files,
            sidebar: true,
            github: GithubView {
                committed: true,
                ..Default::default()
            },
            macro_form: Default::default(),
            learning: Default::default(),
            plugins: Default::default(),
            sheet: Default::default(),
            page: None,
            keeping: None,
            info: Default::default(),
            schedule: ScheduleForm::default(),
            session_editor: Default::default(),
            dialog: Dialog::None,
            documents: Default::default(),
            paint: Default::default(),
            markdown_images: Default::default(),
            stacks: Default::default(),
            chat_find: None,
            notice: String::new(),
            composer_area: None,
            save_at: None,
            tick: 0,
            awake: Default::default(),
            notices: Default::default(),
            ready_to_close: false,
            show_history: HashMap::new(),
            focus_prompt: false,
            focus_request: false,
            asking: None,
            returned: None,
            plan_link: None,
            dialog_return_focus: None,
            closed: vec![],
            side_button: None,
            on_tab: false,
            suggestions: Default::default(),
            hide_editor: false,
            hide_chat: false,
            checking_initd: false,
            initd_check_failed: false,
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
        let due = Instant::now() + Duration::from_millis(650);
        self.save_at = Some(self.save_at.map_or(due, |t| t.min(due)));
        ctx.request_repaint_after(Duration::from_millis(700));
    }
    /// Save in the background, as soon as any earlier save has ended.
    fn save_soon(&mut self, ctx: &Context) {
        self.save_at = Some(Instant::now());
        ctx.request_repaint();
    }
    /// Start a save that is due. Edits during a save wait for it and then go
    /// together, so there is never more than one copy on its way. A slider
    /// saves once, when it is let go.
    fn save_due(&mut self, ctx: &Context) {
        if self.save_at.is_some_and(|t| Instant::now() >= t)
            && !self.store.saving()
            && !motion::slider::held(ctx)
        {
            self.start_save(ctx);
        }
    }
    fn start_save(&mut self, ctx: &Context) {
        self.save_at = None;
        let ctx = ctx.clone();
        if let Err(e) = (self.store).start(&mut self.desk, move || ctx.request_repaint()) {
            self.report_save(Err(e));
        }
    }
    /// Take in the result of a save in the background, if it has ended.
    fn poll_save(&mut self, ctx: &Context) {
        if let Some(result) = self.store.poll(&mut self.desk)
            && !self.report_save(result)
            && !self.jobs.is_empty()
        {
            // A running turn can be silent for long after it named its conversation.
            let wait = Duration::from_secs(5);
            self.save_at.get_or_insert_with(|| Instant::now() + wait);
            ctx.request_repaint_after(wait);
        }
    }
    /// Save and wait for it, before something that relies on it.
    fn save_now(&mut self) -> bool {
        self.save_at = None;
        let result = self.store.save(&mut self.desk);
        self.report_save(result)
    }
    /// The last save before the window closes, with the sites closed to agents.
    fn save_to_close(&mut self) -> bool {
        #[cfg(any(windows, target_os = "macos"))]
        if let Err(e) = crate::shared::save_again(true) {
            self.notice = format!("{e:#}");
            return false;
        }
        self.save_now()
    }
    fn report_save(&mut self, result: Result<()>) -> bool {
        match &result {
            Ok(()) => self.learning.unsaved_disable = false,
            Err(e) => self.notice = format!("Could not save session · {e:#}"),
        }
        result.is_ok()
    }
    fn inspect(&mut self, p: Provider, force: bool, ctx: &Context) {
        let i = p as usize;
        if self.setup.checking[i] || self.setup.updating[i] {
            return;
        }
        let last = &self.setup.info[i];
        let previous_path = last.exe.clone();
        let previous_stamp = last.fingerprint.clone();
        let environment = self.setup.environment.clone();
        self.setup.checking[i] = true;
        self.background(ctx, move || {
            // PATH can contain slow network shares in a VM. Do all metadata
            // work here and keep the last good catalogue until the reply.
            let exe = environment.locate(p);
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
    fn check_versions(&mut self, p: Provider, ctx: &Context) {
        let i = p as usize;
        if matches!(self.setup.versions[i], VersionCheck::Checking) {
            return;
        }
        let cache = self.store.dir.clone();
        // Only reuse an ETag when this session received its matching data.
        let cached = matches!(self.setup.versions[i], VersionCheck::Checked(_));
        self.setup.versions[i] = VersionCheck::Checking;
        let latest = self.setup.latest;
        self.background(ctx, move || {
            Message::Versions(p, latest(p, &cache, cached).map_err(|e| format!("{e:#}")))
        });
    }
    fn update_available(&self, p: Provider) -> bool {
        let i = p as usize;
        self.setup.versions[i].fresh()
            && self.desk.news.channels[i].newer(&self.setup.info[i].version)
    }
    fn feeds(&mut self, ctx: &Context) {
        for p in BOTH {
            self.inspect(p, true, ctx);
            self.check_versions(p, ctx);
            let i = p as usize;
            if self.setup.feed_busy[i] {
                continue;
            }
            self.setup.feed_busy[i] = true;
            self.setup.updates_note[i].clear();
            let cache = self.store.dir.clone();
            let conditional = self.desk.news.items.iter().any(|e| e.provider == p);
            self.background(ctx, move || {
                Message::Feed(
                    p,
                    news::fetch(p, &cache, conditional).map_err(|e| format!("{e:#}")),
                )
            });
        }
        self.desk.news.checked = jiff::Timestamp::now().as_second();
        self.changed(ctx);
    }
    fn show_editor(&mut self) {
        self.hide_editor = false;
        #[cfg(any(windows, target_os = "macos"))]
        if !self.hide_chat && !self.dock.fits(655.) {
            self.dock.toggle();
        }
    }
    /// Remembers what the reply that just ended changed, to show it in the open file list once
    /// that is read again.
    fn touch(&mut self, i: usize) {
        let files = std::mem::take(&mut self.desk.sessions[i].touched);
        let folders = &self.desk.session().folders;
        let here = |file: &PathBuf| folders.iter().any(|dir| file.starts_with(dir));
        if let Some(state) = self.explorer.get_mut(&self.desk.active) {
            // Another chat may end its turn before the list is there.
            state.touched.extend(files.into_iter().filter(here));
        }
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
        state.code.refresh(&dirs);
        state.generation += 1;
        let version = state.generation;
        state.pending.clear();
        state.unread.clear();
        state.git_lines.clear();
        if dirs.is_empty() {
            state.workspace = Workspace::default();
            state.loading = false;
            return;
        }
        let files = self.files.take();
        if let Some(ws) = files.as_ref().and_then(|(files, _)| files.try_recv().ok())
            && ws.roots == dirs
        {
            state.workspace = ws;
            return;
        }
        state.loading = true;
        self.refresh_documents(ctx, i);
        self.background(ctx, move || {
            let ws = files.and_then(|(files, go)| go.send(()).ok().and(files.recv().ok()));
            let ws = ws.filter(|ws| ws.roots == dirs);
            Message::Workspace(i, version, ws.unwrap_or_else(|| workspace::scan(dirs)))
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
        let fresh = self.folders_locked(self.desk.active);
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
        #[cfg(any(windows, target_os = "macos"))]
        self.close_inline_html(ctx);
        self.desk.show_session(i);
        #[cfg(any(windows, target_os = "macos"))]
        self.switch_side_panel(ctx);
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
                let relist = std::mem::take(&mut state.relist);
                cached = Some((std::mem::take(&mut state.workspace), relist));
            } else {
                state.workspace = Workspace::default();
            }
            state.generation += 1;
            state.loading = false;
            state.pending.clear();
            state.unread.clear();
            state.touched.clear();
            state.git_lines.clear();
        }
        let state = self.explorer.entry(i).or_default();
        if let Some((ws, relist)) = cached {
            state.workspace = ws;
            state.relist = relist;
            state.generation += 1;
            state.loading = false;
            state.pending.clear();
            state.unread.clear();
            self.refresh_documents(ctx, i);
        } else if state.workspace.roots != *dirs && !state.loading {
            self.refresh(ctx, i);
        }
        self.changed(ctx);
    }
    fn new_chat(&mut self, ctx: &Context, same: bool) {
        self.desk.new_session(same);
        self.activate(ctx, self.desk.active);
        self.show_tab(ctx, Tab::Files);
    }
    fn messages(&mut self, ctx: &Context) {
        self.check_pushes(ctx);
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Message::Trees(result) => self.tree_result(ctx, result),
                Message::Kept(from, result) => self.kept(ctx, &from, result),
                Message::Plugins(p, event) => {
                    if matches!(event, plugins::Event::SignedIn(Ok(()))) {
                        self.forget_connectors(p);
                    }
                    self.plugin_event(ctx, p, event)
                }
                Message::Glanced(id, folders, glance, pause) => {
                    self.glanced(ctx, (id, folders), *glance, pause)
                }
                Message::Committed(order, result) => self.committed(ctx, order, result),
                Message::Looked(found, failed) => self.looked(ctx, &found, &failed),
                Message::Pushed(order, result) => self.pushed(ctx, order, result),
                Message::Landed(root, plan, landed, last) => {
                    self.landed(ctx, root, plan, landed, last)
                }
                Message::Requested(root, order, result) => {
                    self.requested(ctx, root, &order, result)
                }
                Message::Restored(id, redo, result) => self.restored(ctx, &id, redo, result),
                Message::Imported(p, result) => self.stats.finish_import(p, result),
                Message::Quota(result) => self.stats.finish_quota(result),
                Message::Connecting(p, event) => self.setup.progress(p, event),
                Message::Connected(p, result) => self.finish_setup(ctx, p, result),
                Message::Provider(p, result) => {
                    let i = p as usize;
                    self.setup.checking[i] = false;
                    let Some(result) = result else { continue };
                    self.setup.connections[i] = Default::default();
                    let info = result.unwrap_or_else(|notice| Installation {
                        notice,
                        ..Default::default()
                    });
                    self.set_provider(ctx, p, info);
                }
                Message::Updated(p, res) => {
                    self.setup.updating[p as usize] = false;
                    let result = res.map(|msg| {
                        if msg.is_empty() {
                            "Update finished.".into()
                        } else {
                            msg
                        }
                    });
                    if self.dialog != Dialog::Setup {
                        self.notice = match &result {
                            Ok(_) => format!(
                                "{} updater finished. Checking the installed version…",
                                p.name()
                            ),
                            Err(_) => format!(
                                "{} update failed. See Settings → Providers for details.",
                                p.name()
                            ),
                        };
                    }
                    self.setup.update_result[p as usize] = Some(result);
                    self.inspect(p, true, ctx);
                    self.check_versions(p, ctx);
                }
                Message::InitdVersion(version) => {
                    self.checking_initd = false;
                    self.initd_check_failed = version.is_none();
                    if let Some(v) = version {
                        let state = &mut self.desk.news.app;
                        let previous = state.available();
                        state.latest = Some(v);
                        if let Some(latest) = state.available()
                            && previous.as_ref() != Some(&latest)
                            && self.notice.is_empty()
                        {
                            self.notice =
                                format!("initd {latest} is available. See Settings → About.");
                        }
                        self.changed(ctx);
                    }
                }
                Message::Versions(p, versions) => {
                    let i = p as usize;
                    self.setup.versions[i] = match versions {
                        Ok(tags) => {
                            if let Some(tags) = tags {
                                let seen = &self.desk.news.channels[i].latest;
                                if &tags.latest != seen && tags.newer(&self.setup.info[i].version) {
                                    self.desk.news.changes.insert(
                                        0,
                                        format!(
                                            "{} · Newer CLI on npm · {}",
                                            p.name(),
                                            tags.latest
                                        ),
                                    );
                                    self.desk.news.changes.truncate(12);
                                }
                                self.desk.news.channels[i] = tags;
                                self.changed(ctx);
                            }
                            VersionCheck::Checked(Instant::now())
                        }
                        Err(e) => VersionCheck::Failed(e),
                    };
                }
                Message::Feed(p, result) => {
                    let i = p as usize;
                    self.setup.feed_busy[i] = false;
                    match result {
                        Ok(items) => {
                            self.desk.news.merge(items);
                            self.changed(ctx);
                        }
                        Err(e) => self.setup.updates_note[i] = format!("{} feed · {e}", p.name()),
                    }
                }
                Message::Workspace(i, g, w) => {
                    if let Some(state) = self.explorer.get_mut(&i)
                        && state.generation == g
                    {
                        let previous = state.workspace.tabs().get(state.repo).cloned();
                        let old = std::mem::replace(&mut state.workspace, w);
                        let new = &mut state.workspace;
                        let mut paths = new.fresh(&old, motion::Flash::MOST);
                        let touched = std::mem::take(&mut state.touched);
                        paths.extend(touched.into_iter().take(motion::Flash::MOST));
                        if !paths.is_empty() {
                            state.flash = motion::Flash::new(ctx, paths);
                        }
                        state.relist.clear();
                        if old.roots == new.roots {
                            for (dir, nodes) in old.children {
                                new.children.entry(dir).or_insert_with_key(|dir| {
                                    state.relist.insert(dir.clone());
                                    nodes
                                });
                            }
                        }
                        state.loading = false;
                        state.pending.clear();
                        state.unread.clear();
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
                        state.relist.remove(&dir);
                        match result {
                            Ok(nodes) => {
                                state.workspace.children.insert(dir, nodes);
                            }
                            // Its place in the list says so.
                            Err(_) => {
                                state.workspace.children.remove(&dir);
                                state.unread.insert(dir);
                            }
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
                        Ok(dir) if self.dialog == Dialog::GitHub => {
                            self.session_editor.add_folder(dir);
                            self.dialog = Dialog::SessionTemplates;
                        }
                        Ok(dir) => self.notice = format!("Cloned to {}", dir.display()),
                        Err(e) => self.github.notice = e,
                    }
                }
                Message::ImageSaved(i, ticket, result) => {
                    let s = &mut self.desk.sessions[i];
                    if let Some(error) = self.paint.finish_write(i, ticket, result, &mut s.draft) {
                        self.notice = if self.desk.active == i {
                            error
                        } else {
                            format!("{} · {error}", s.name())
                        };
                    }
                    self.changed(ctx);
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
                                        && (!s.paused || s.armed)
                                        && s.folders.iter().any(|r| path.starts_with(r))
                                    {
                                        s.hold();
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
                        explorer.leave(ctx, i, index, jump.as_ref().map(|loc| loc.line));
                        explorer.active = Some(index);
                        remember_file(&mut explorer.recent_files, &explorer.docs[index].path);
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
                            self.show_editor();
                        }
                    }
                    Err(e) => self.notice = e,
                },
            }
        }
    }
    fn steer_now(&mut self) -> Result<()> {
        self.steer_input(None)
    }

    fn steer_input(&mut self, queued: Option<usize>) -> Result<()> {
        let i = self.desk.active;
        let s = &mut self.desk.sessions[i];
        if queued.is_none() {
            ensure!(
                !self.documents.pending(s) && !self.paint.saving(i),
                "Wait for attachments"
            );
        }
        let job = self.jobs.get(&i).context("The turn has ended.")?;
        let target = job
            .steer_input(s, queued)
            .map_err(anyhow::Error::msg)?
            .to_owned();
        let provider = job.route.provider();
        let id = uuid::Uuid::new_v4().to_string();
        // Removing the queue entry and recording the pending steering receipt
        // must be a single save. Never dispatch the same text a second time.
        let staged = s.staged;
        let item = match queued {
            Some(n) => Some((
                n,
                s.queue
                    .remove(n)
                    .context("Queued message no longer available")?,
            )),
            None => None,
        };
        let text = if let Some((_, p)) = &item {
            if s.queue.is_empty() {
                s.staged = false;
            }
            p.draft.text.clone()
        } else {
            s.draft.text.clone()
        };
        let draft = queued.is_none().then(|| std::mem::take(&mut s.draft));
        s.steering = Some((id.clone(), provider, text.clone()));
        let saved = self.save_now();
        let result = if saved {
            self.jobs[&i].steer(target, id, text)
        } else {
            Err(anyhow::anyhow!("{}", self.notice))
        };
        if result.is_err() {
            let s = &mut self.desk.sessions[i];
            if let Some((n, p)) = item {
                s.queue.insert(n, p);
            }
            if let Some(draft) = draft {
                s.draft = draft;
            }
            s.staged = staged;
            s.steering = None;
            if saved {
                self.save_now();
            }
        } else {
            self.notice.clear();
            self.focus_prompt = true;
        }
        result
    }

    fn submit(&mut self, ctx: &Context, enqueue: bool) -> Result<()> {
        let s = self.desk.session();
        ensure!(
            !self.documents.pending(s),
            "Wait for MarkItDown or turn it off."
        );
        ensure!(
            s.draft.markdown.is_empty() || !s.draft.text.trim_start().starts_with('/'),
            "Turn off MarkItDown before using a command."
        );
        let addressed = model::addressed(&s.draft.text);
        if let Some((target, question)) = addressed {
            ensure!(
                !question.is_empty(),
                "Type a question for {}.",
                target.name()
            );
            self.desk.session_mut().order.route = Route::Single(target);
        }
        let s = self.desk.session();
        let mut order = self.desk.chat_order(s);
        let shortcut_text = s.draft.text.trim().to_ascii_lowercase();
        let replace = match (shortcut_text.as_str(), order.route) {
            ("/model" | "/effort", _) => {
                egui::Popup::open_id(ctx, egui::Id::new("composer models"));
                Some("")
            }
            ("/permissions", Route::Single(_)) => {
                egui::Popup::open_id(ctx, egui::Id::new("composer permissions"));
                Some("")
            }
            ("/skills", Route::Single(p)) => Some(if p == Provider::Codex { "$" } else { "/" }),
            ("/mention", Route::Single(Provider::Codex)) => Some("@"),
            _ => None,
        };
        if let Some(replacement) = replace {
            self.desk.session_mut().draft.text = replacement.into();
            self.focus_prompt = !replacement.is_empty();
            self.notice.clear();
            self.changed(ctx);
            return Ok(());
        }
        match model::command(&s.draft.text, order.route) {
            Command::Prompt => {}
            Command::Compact => {
                ensure!(s.draft.images.is_empty(), "Remove images before compacting");
                order.compact = true;
            }
            Command::Clear => {
                ensure!(s.draft.images.is_empty(), "Remove images before clearing");
                // Enter clears locally without releasing a held queue. Ctrl+Enter
                // still inserts a clear in sequence, after the waiting prompts.
                let clear_now = !enqueue && (s.paused || s.staged);
                ensure!(
                    !clear_now || self.can_clear_held_context(),
                    "Wait for the current work to finish before clearing context."
                );
                // Earlier queued or running work may create the context to clear.
                let idle = s.queue.is_empty()
                    && !s.interrupted
                    && self.session_jobs(self.desk.active).next().is_none();
                let known = s.has_context(&order) || s.carried(&order, "").is_some();
                if (clear_now || idle) && !known {
                    self.desk.session_mut().draft = Draft::default();
                    self.focus_prompt = true;
                    self.notice = "No conversation to clear yet.".into();
                    self.changed(ctx);
                    return Ok(());
                }
                if clear_now {
                    let s = self.desk.session_mut();
                    s.draft = Draft::default();
                    s.clear_context(&order);
                    s.suggestion = None;
                    self.learning.context_cleared(&self.desk);
                    self.focus_prompt = true;
                    self.notice.clear();
                    self.save_now();
                    ctx.request_repaint();
                    return Ok(());
                }
                order.clear = true;
            }
            Command::Context => {
                self.desk.session_mut().draft.text.clear();
                egui::Popup::open_id(ctx, chat::context_id());
                chat::context_back(ctx);
                self.notice.clear();
                self.changed(ctx);
                return Ok(());
            }
            Command::Set(setting, value) => {
                let i = order.primary() as usize;
                let s = self.desk.session_mut();
                s.order.profiles[i].set(setting, &value, &self.setup.info[i].models)?;
                s.draft.text.clear();
                self.notice.clear();
                self.changed(ctx);
                return Ok(());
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
                    Command::Settings => self.dialog = Dialog::Appearance,
                    Command::Providers => self.dialog = Dialog::Setup,
                    Command::Plugins => self.dialog = Dialog::Plugins,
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
                    // As the tab's own Close: the session stays under Sessions.
                    Command::Close => self.close_tab(ctx, self.desk.active),
                    _ => {}
                }
                self.changed(ctx);
                return Ok(());
            }
        }
        let pending = Pending {
            draft: s.chat_draft(&order),
            order,
        };
        let begun = self.begin_loose()?;
        let sent = self.send(self.desk.active, pending, None, enqueue);
        if sent.is_err() && begun {
            self.drop_loose();
        }
        sent?;
        if begun {
            self.refresh(ctx, self.desk.active);
        }
        self.desk.session_mut().draft = Draft::default();
        self.focus_prompt = true;
        self.notice.clear();
        ctx.request_repaint();
        self.changed(ctx);
        Ok(())
    }

    /// Starts a finished prompt in a chat, or adds it to the queue. Messages and comments
    /// on changes both come through here, so this is the place to check them for secrets.
    /// `check` follows it and looks at the result. An error leaves everything as it was.
    fn send(
        &mut self,
        i: usize,
        pending: Pending,
        check: Option<Pending>,
        enqueue: bool,
    ) -> Result<()> {
        ensure!(
            !self.moving(i),
            "Wait until the files of this chat have moved."
        );
        let s = &self.desk.sessions[i];
        if let Some(check) = &check {
            Prepared::from(check, s, &self.setup.info)?;
        }
        if !pending.order.clear {
            Prepared::from(&pending, s, &self.setup.info)?;
            if let Some(guest) = pending.guest() {
                ensure!(
                    !pending.order.freehand() && !guest.order.freehand(),
                    "Turn off FreeHand for both providers to invite a participant."
                );
                Prepared::from(&guest, s, &self.setup.info)?;
            }
        }
        let idle = !self.jobs.contains_key(&i) && s.queue.is_empty() && !s.interrupted && !s.paused;
        if !enqueue && self.must_wait(i) {
            let queue = shortcut("Enter");
            bail!(if s.paused {
                format!(
                    "The queue is paused. Send or remove the waiting prompts first, or press {queue} to add this."
                )
            } else {
                format!("A turn is running. Press {queue} to queue this prompt.")
            });
        }
        let s = &mut self.desk.sessions[i];
        if let Some(check) = check {
            s.push_checked(pending, check, !enqueue)?;
            s.staged |= enqueue && idle;
        } else if enqueue {
            s.push(pending)?;
            // On an idle chat the prompt waits for Send now or Enter.
            s.staged |= idle;
        } else {
            // Ahead of any prompts held with Ctrl+Enter.
            s.send_now(pending)?;
        }
        Ok(())
    }
    fn compact(&mut self, ctx: &Context) -> Result<()> {
        let s = self.desk.session();
        let mut order = self.desk.chat_order(s);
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
        self.learning.running_for(p) || self.all_jobs().any(|j| j.route.providers().contains(&p))
    }

    // A session can appear more than once.
    fn running_sessions(&self) -> impl Iterator<Item = usize> {
        let background = self.background_jobs.keys().map(|(i, _)| *i);
        self.jobs.keys().copied().chain(background)
    }

    fn session_jobs(&self, index: usize) -> impl Iterator<Item = &Job> {
        self.jobs.get(&index).into_iter().chain(
            BOTH.into_iter()
                .filter_map(move |p| self.background_jobs.get(&(index, p))),
        )
    }

    /// A reply names who else worked in its folders, so the jobs of a chat that starts now and
    /// those already there learn of each other.
    fn introduce(&mut self, i: usize) {
        let jobs = self.jobs.iter().map(|(k, job)| (*k, job.route.provider()));
        let mut jobs: Vec<_> = jobs.chain(self.background_jobs.keys().copied()).collect();
        let sessions = &self.desk.sessions;
        let here = |a: &PathBuf| sessions[i].folders.iter().any(|b| trees::overlap(a, b));
        jobs.retain(|(k, _)| sessions[*k].folders.iter().any(here));
        for &(k, p) in &jobs {
            for &(other, q) in &jobs {
                let name = match other == k {
                    true if q == p => continue,
                    true => q.name().into(),
                    false => format!("“{}”", sessions[other].name()),
                };
                let front = self.jobs.get_mut(&k).filter(|j| j.route.provider() == p);
                if (k == i || other == i)
                    && let Some(job) = front.or(self.background_jobs.get_mut(&(k, p)))
                    && !job.beside.contains(&name)
                {
                    job.beside.push(name);
                }
            }
        }
    }

    // Never reset a thread still owned by a live turn or background agent.
    fn can_clear_held_context(&self) -> bool {
        let i = self.desk.active;
        let s = self.desk.session();
        (s.paused || s.staged)
            && !s.interrupted
            && !self.trees.busy
            && !s.background[s.order.primary() as usize]
            && !self.jobs.contains_key(&i)
            && !self.background_jobs.contains_key(&(i, s.order.primary()))
    }

    /// Whether Enter would leave the prompt waiting. Then only Ctrl+Enter
    /// adds it, so nothing is queued without the user choosing to.
    pub(super) fn prompt_must_wait(&self) -> bool {
        self.must_wait(self.desk.active)
    }
    fn must_wait(&self, i: usize) -> bool {
        self.jobs.contains_key(&i) || self.desk.sessions[i].must_wait()
    }
    fn prepare(&self, i: usize, pending: &Pending) -> Result<Prepared> {
        let s = &self.desk.sessions[i];
        let ex = self.explorer.get(&i);
        Ok(Prepared::from(pending, s, &self.setup.info)?
            .with_shared_folders(&self.shared_roots(i).collect::<Vec<_>>())
            .keep_changes(self.changes_dir())
            .with_code(ex.and_then(|ex| ex.code.service.as_ref())))
    }

    /// Whether a paused chat holds back automations too, not only its queue.
    fn automated(&self, i: usize) -> bool {
        let id = &self.desk.sessions[i].id;
        let mut schedules = self.desk.schedules.iter();
        schedules.any(|a| a.enabled && a.session == *id)
    }

    fn waiting_for_background(&self, i: usize) -> bool {
        let s = &self.desk.sessions[i];
        let Some(next) = s.queue.front() else {
            return false;
        };
        if self.git_work(&s.folders).is_some() || self.undoing(&s.folders) {
            return true;
        }
        let p = next.order.primary();
        let job = self.background_jobs.get(&(i, p));
        if next.draft.peer.is_some() || next.draft.check {
            return BOTH
                .iter()
                .any(|q| self.background_jobs.contains_key(&(i, *q)));
        }
        if next.draft.group.is_some() && job.is_some() {
            return true;
        }
        if next.order.clear {
            // A live process still owns the old conversation.
            return s.background[p as usize] || job.is_some();
        }
        job.is_some_and(|job| {
            !job.sides[p as usize].requests.is_empty()
                || self
                    .prepare(i, next)
                    .is_ok_and(|plan| !job.compatible(&plan))
        })
    }

    fn drain_background(&mut self, ctx: &Context, i: usize) {
        for p in BOTH {
            let Some(job) = self.background_jobs.get_mut(&(i, p)) else {
                continue;
            };
            let s = &mut self.desk.sessions[i];
            let before = (s.history.len(), s.ledger.records.len());
            let ended = job.drain(s, ctx);
            self.setup.sync_auth(job);
            let changed = std::mem::take(&mut job.checkpoint_due)
                || before != (s.history.len(), s.ledger.records.len());
            if ended {
                let paired = job.paired;
                job.paired = false;
                if !job.background() {
                    self.background_jobs.remove(&(i, p));
                }
                if paired && let Some(first) = self.jobs.get_mut(&i) {
                    first.paired = false;
                    s.interrupted = true;
                    if s.history.last().is_some_and(|e| e.failed) {
                        first.stop();
                    }
                }
            }
            if ended || changed {
                self.save_soon(ctx);
                self.touch(i);
                self.refresh(ctx, i);
            }
        }
    }

    /// Let the turn of a chat begin once its message is on disk. If that cannot be saved, the
    /// prompt goes back to the queue. Whether the turn ended here.
    fn begin(&mut self, i: usize) -> bool {
        let s = &mut self.desk.sessions[i];
        let Some(job) = self.jobs.get_mut(&i) else {
            return false;
        };
        let Some(rows) = job.held() else {
            return false;
        };
        let guest = (i, model::other(job.route.provider()));
        if self.store.saved_rows(&s.id) >= rows {
            if job.paired
                && let Some(guest) = self.background_jobs.get_mut(&guest)
            {
                guest.begin(s);
            }
            let ended = job.begin(s);
            self.introduce(i);
            return ended;
        }
        if self.store.saving() {
            return false;
        }
        if job.paired {
            self.background_jobs.remove(&guest);
        }
        job.give_back(s);
        true
    }

    fn dispatch(&mut self, ctx: &Context) {
        self.follow_sign_ins();
        self.poll_save(ctx);
        let closing =
            self.dialog == Dialog::Closing || ctx.input(|i| i.viewport().close_requested());
        for i in 0..self.desk.sessions.len() {
            self.drain_background(ctx, i);
            let ended = self.begin(i);
            let s = &mut self.desk.sessions[i];
            if let Some(j) = self.jobs.get_mut(&i) {
                let before = (s.history.len(), s.ledger.records.len());
                let ended = ended || j.drain(s, ctx);
                self.setup.sync_auth(j);
                if ended {
                    chat::reset_activity(ctx, i);
                    if let Some(mut job) = self.jobs.remove(&i) {
                        let p = job.route.provider();
                        if job.paired
                            && let Some(mut guest) =
                                self.background_jobs.remove(&(i, model::other(p)))
                        {
                            guest.paired = false;
                            s.interrupted = true;
                            if s.history.last().is_some_and(|e| e.failed) {
                                guest.stop();
                            }
                            self.jobs.insert(i, guest);
                        }
                        job.paired = false;
                        if job.background() {
                            self.background_jobs.insert((i, p), job);
                        }
                    }
                    self.save_soon(ctx);
                    self.touch(i);
                    self.refresh(ctx, i);
                } else if std::mem::take(&mut j.checkpoint_due) {
                    self.save_soon(ctx);
                } else if before != (s.history.len(), s.ledger.records.len()) {
                    self.changed(ctx);
                }
                continue;
            }
            if closing
                || self.trees.busy
                || !s.continues()
                || self.moving(i)
                || self.waiting_for_background(i)
            {
                continue;
            }
            let s = &mut self.desk.sessions[i];
            // An edit is local until saved. If the preceding turn finishes
            // meanwhile, persist a hold before dispatch can take the row.
            if chat::editing_queue(ctx, s) {
                self.changed(ctx);
                continue;
            }
            let Some(first) = s.queue.front() else {
                continue;
            };
            // A turn needs a save of its own. Leave the queue alone until the
            // one under way has ended.
            if self.store.saving() {
                continue;
            }
            if first.order.clear {
                if let Some(clear) = s.take_turn() {
                    s.clear_context(&clear.order);
                    s.finish(true);
                    self.learning.context_cleared(&self.desk);
                    self.save_soon(ctx);
                }
                continue;
            }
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
            if self
                .desk
                .schedules
                .iter()
                .any(|a| a.session == s.id && !self.trees.automation_ready(a, s))
            {
                s.paused = true;
                s.note("Queue paused. Check the automation’s Git worktree ownership and branch before resuming.",true);
                self.changed(ctx);
                continue;
            }
            let Some(pending) = s.take_turn() else {
                continue;
            };
            let mut prepared = match self.prepare(i, &pending) {
                Ok(prepared) => prepared,
                Err(e) => {
                    let s = &mut self.desk.sessions[i];
                    s.finish(false);
                    s.queue.push_front(pending);
                    s.note(e.to_string(), true);
                    self.changed(ctx);
                    continue;
                }
            };
            let room = crate::coordination::Room::default();
            let primary = pending.order.primary();
            let mut guest_plan = None;
            if let Some(guest) = pending.guest() {
                let q = guest.order.primary();
                if self.setup.updating[q as usize] || self.setup.checking[q as usize] {
                    let s = &mut self.desk.sessions[i];
                    s.finish(true);
                    s.queue.push_front(pending);
                    continue;
                }
                let mut plan = match self.prepare(i, &guest) {
                    Ok(plan) => plan,
                    Err(e) => {
                        let s = &mut self.desk.sessions[i];
                        s.finish(false);
                        s.queue.push_front(pending);
                        s.note(e.to_string(), true);
                        self.changed(ctx);
                        continue;
                    }
                };
                plan.coordinate(&room, primary, true, ctx);
                guest_plan = Some((q, plan));
            }
            if pending.draft.group.is_some() && !pending.order.freehand() {
                prepared.coordinate(&room, primary, guest_plan.is_some(), ctx);
            }
            let s = &mut self.desk.sessions[i];
            if guest_plan.is_none()
                && self.desk.appearance.reply_suggestions
                && s.queue.is_empty()
                && !self.desk.schedules.iter().any(|a| a.session == s.id)
                && !self.background_jobs.contains_key(&(i, primary))
            {
                prepared.enable_suggestions();
            }
            s.suggestion = None;
            let text = if pending.order.compact {
                "/compact".into()
            } else {
                pending.draft.text.clone()
            };
            s.history.push(Entry {
                exchanges: vec![],
                author: if let Some((q, _)) = &guest_plan {
                    format!("You  ·  {} + {}", primary.name(), q.name())
                } else {
                    format!("You  ·  {}", pending.order.route.name())
                },
                model: pending.order.profiles[pending.order.primary() as usize]
                    .model
                    .clone(),
                freehand: pending.order.freehand(),
                body: text,
                files: pending.draft.inputs(),
                macros: pending.macros(),
                questions: vec![],
                locations: vec![],
                input: true,
                work: None,
                failed: false,
                sent: Some(jiff::Timestamp::now().as_second()),
                changes: None,
            });
            // The provider gets nothing before the message is on disk. The
            // window carries on, and the chat already shows the turn.
            let job = if let Some(mut job) = self.background_jobs.remove(&(i, primary)) {
                if let Err(e) = job.follow_up(prepared, &pending) {
                    self.background_jobs.insert((i, primary), job);
                    let s = &mut self.desk.sessions[i];
                    s.finish(false);
                    s.queue.push_front(pending);
                    s.note(e.to_string(), true);
                    self.save_soon(ctx);
                    continue;
                }
                job
            } else {
                if let Some((q, plan)) = guest_plan {
                    self.background_jobs
                        .insert((i, q), Job::hold(plan, ctx.clone(), None));
                }
                Job::hold(prepared, ctx.clone(), Some(Box::new(pending)))
            };
            self.jobs.insert(i, job);
            self.start_save(ctx);
            ctx.request_repaint();
        }
    }
    fn timers(&mut self, ctx: &Context, now: &Local) {
        if self.dialog == Dialog::Closing || ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        if Instant::now() >= self.setup.next_poll {
            for p in BOTH {
                self.inspect(p, false, ctx);
            }
            self.setup.next_poll = Instant::now() + Duration::from_secs(60);
        }
        if self.tick != now.timestamp().as_second() / 60 {
            self.tick = now.timestamp().as_second() / 60;
            if self.desk.news.app.due(now.timestamp().as_second()) {
                self.check_initd(ctx);
            }
            if self.desk.news.watch
                && now.timestamp().as_second() - self.desk.news.checked >= 24 * 3600
            {
                self.feeds(ctx);
            }
            let mut fired = false;
            for (index, a) in self.desk.schedules.iter_mut().enumerate() {
                if !a.due(now.datetime()) {
                    continue;
                }
                a.last_day = Some(crate::model::schedule_day(now.date()));
                let Some(s) = self.desk.sessions.iter_mut().find(|s| s.id == a.session) else {
                    a.enabled = false;
                    continue;
                };
                let result = if self.schedule.updating == Some(index) {
                    "Skipped · updating worktrees".into()
                } else if !self.trees.automation_ready(a, s) {
                    "Skipped · check Git worktree ownership and branch".into()
                } else if s.paused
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
                    let mut task = a.task.clone();
                    task.order.scheduled = true;
                    match s.push(task) {
                        Ok(()) => "Queued".into(),
                        Err(e) => e.to_string(),
                    }
                };
                a.status = format!("{} · {result}", now.strftime("%d %b %H:%M"));
                fired = true;
            }
            if fired {
                self.save_soon(ctx);
            }
        }
        let mut wake = if self.desk.schedules.iter().any(|a| a.enabled) {
            Duration::from_secs((60 - now.timestamp().as_second().rem_euclid(60)) as u64)
        } else {
            Duration::from_secs(60)
        };
        // Go by the clock on the wall, which also moves on while the computer sleeps.
        let mut resumed = false;
        for s in self.desk.sessions.iter_mut().filter(|s| s.armed) {
            let left = s.reset.map_or(60, |at| at - now.timestamp().as_second());
            if left > 0 {
                wake = wake.min(Duration::from_secs(left as u64));
            } else {
                s.release();
                resumed = true;
            }
        }
        if resumed {
            self.changed(ctx);
        }
        ctx.request_repaint_after(
            wake.min(
                self.setup
                    .next_poll
                    .saturating_duration_since(Instant::now()),
            ),
        );
    }
    fn render(&mut self, ctx: &Context) {
        theme::apply(ctx, &self.desk.appearance, &self.desk.themes);
        if self.ready_to_close {
            return;
        }
        // Read first, as a dialog that comes by itself gives the keyboard back as well.
        let (free, focus) = (!self.covered(), ctx.memory(|m| m.focused()));
        self.messages(ctx);
        self.timers(ctx, &Local::now());
        if !self.explorer.contains_key(&self.desk.active) {
            self.refresh(ctx, self.desk.active);
        }
        for (&i, ex) in &mut self.explorer {
            if ex.code.service.is_some()
                && (!self.desk.open_tabs.contains(&i)
                    || !ex.code.matches(&self.desk.sessions[i].folders))
            {
                ex.code = code::View::default();
            }
        }
        self.follow_click(ctx);
        let before = self.activity();
        self.dispatch(ctx);
        #[cfg(any(windows, target_os = "macos"))]
        self.serve_agents(ctx);
        self.alert(ctx, &before);
        self.poll_sleep(ctx);
        let closing = ctx.input(|i| i.viewport().close_requested());
        if closing && self.session_editor.finding_busy() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.dialog = Dialog::SessionTemplates;
            return;
        }
        if closing && self.trees.busy {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.dialog != Dialog::Schedule {
                self.dialog = Dialog::Worktrees;
            }
            return;
        }
        #[cfg(any(windows, target_os = "macos"))]
        if crate::shared::unsaved() {
            if let Err(e) = crate::shared::save_again(false) {
                self.notice = format!("{e:#}");
            }
            ctx.request_repaint_after(crate::shared::RETRY);
        }
        // A close must wait for durable publication. One save covers a due
        // one too, as a second would rotate away its backup.
        if !closing {
            self.save_due(ctx);
        } else if !self.ready_to_exit()
            || self.dirty()
            || self.paint.editor.is_some()
            || !self.save_to_close()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.dialog = Dialog::Closing;
        } else {
            // The final snapshot is durable. Freeze edits through Drop so
            // another save cannot rotate the recovery copy away.
            self.ready_to_close = true;
            self.notices.quit();
            return;
        }
        let behind_dialog = (free || !self.covered()).then_some(focus);
        self.take_drop(ctx);
        self.frame(ctx);
        if let Some(focus) = behind_dialog {
            if self.covered() {
                self.dialog_return_focus = focus;
            } else if let Some(id) = self.dialog_return_focus.take() {
                // egui blocks background widgets until the pass after dismissal.
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }
        self.notice_popover(ctx);
        self.dialogs(ctx);
        if self.dialog == Dialog::None {
            self.annotation(ctx);
        }
        motion::dialog::settle(ctx, self.question());
        #[cfg(any(windows, target_os = "macos"))]
        self.finish_html(ctx);
        #[cfg(any(windows, target_os = "macos"))]
        self.dock
            .finish(ctx, Some(&self.desk.session().id), self.hides_pages(ctx));
    }
    /// Whether something is in front of the window that a web page would cover. That is also a
    /// dialog or menu on its way out. No agent acts on a page that the user cannot see.
    #[cfg(any(windows, target_os = "macos"))]
    fn hides_pages(&self, ctx: &Context) -> bool {
        self.covered() || egui::Popup::is_any_open(ctx) || motion::dialog::seen(ctx)
    }
    /// Whether a dialog or the image viewer is in front of the window.
    fn covered(&self) -> bool {
        self.dialog != Dialog::None || self.paint.editor.is_some()
    }
    /// Whether a search key belongs to the window, not to a dialog, a menu or a terminal.
    fn free(&self, ctx: &Context) -> bool {
        #[cfg(any(windows, target_os = "macos"))]
        if terminal::focused(ctx) {
            return false;
        }
        !self.covered() && !egui::Popup::is_any_open(ctx)
    }
    fn ready_to_exit(&self) -> bool {
        !self.learning.running()
            && self.jobs.is_empty()
            && self.background_jobs.is_empty()
            && self.explorer.values().all(|ex| ex.saving.is_empty())
            && !self.paint.busy()
            && !self.setup.updating.contains(&true)
            && !self.plugins.changing()
            && !self
                .setup
                .connections
                .iter()
                .any(onboarding::Connection::running)
            && !self.github.busy
            && !self.drafts.values().any(history::Draft::running)
            && !self.pushes.values().any(history::Push::running)
            && !self.pushes.values().any(history::Push::asking_host)
            && self.undoing.is_none()
            && self.keeping.is_none()
    }
    fn dirty(&self) -> bool {
        self.explorer
            .values()
            .any(|e| e.docs.iter().any(Document::dirty))
    }
}

/// The slowest and fastest scroll speeds offered, in percent.
pub(super) const SCROLL_SPEEDS: std::ops::RangeInclusive<u16> = 25..=300;

/// Scale wheel and trackpad scrolling before egui sees it, so the chat, the
/// editor, lists and the terminal all move at the chosen speed. Ctrl and ⌘
/// gestures zoom rather than scroll, so they keep their own speed.
pub(super) fn scroll_speed(input: &mut egui::RawInput, percent: u16) {
    let percent = percent.clamp(*SCROLL_SPEEDS.start(), *SCROLL_SPEEDS.end());
    let zooming = input.modifiers.ctrl || input.modifiers.command;
    if percent == 100 || zooming {
        return;
    }
    let factor = f32::from(percent) / 100.;
    for event in &mut input.events {
        if let egui::Event::MouseWheel { delta, .. } = event {
            *delta *= factor;
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &Context, raw_input: &mut egui::RawInput) {
        // Windows reports the button also when it goes up outside. The tests have
        // no real button.
        #[cfg(all(target_os = "macos", not(test)))]
        motion::reorder::watch(ctx, raw_input, webview::button_down);
        #[cfg(any(not(target_os = "macos"), test))]
        motion::reorder::watch(ctx, raw_input, || true);
        motion::dialog::watch(ctx, raw_input);
        scroll_speed(raw_input, self.desk.appearance.scroll);
        // Taken out here, or a press would move the caret of the text below it.
        use egui::PointerButton::{Extra1, Extra2};
        raw_input.events.retain(|event| match *event {
            egui::Event::PointerButton {
                pos,
                button: button @ (Extra1 | Extra2),
                pressed,
                ..
            } => {
                if pressed {
                    self.side_button = Some((button == Extra1, pos));
                }
                false
            }
            _ => true,
        });
    }

    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        #[cfg(any(windows, target_os = "macos"))]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(window) = _frame.window_handle() {
                self.dock.native_parent = match window.as_raw() {
                    #[cfg(windows)]
                    RawWindowHandle::Win32(win) => win.hwnd.get(),
                    #[cfg(target_os = "macos")]
                    RawWindowHandle::AppKit(mac) => mac.ns_view.as_ptr() as isize,
                    _ => 0,
                };
            }
        }
        self.render(ctx);
        #[cfg(target_os = "macos")]
        webview::window_moves(self.dock.native_parent, !self.on_tab);
        let awake = self.stay_awake();
        self.awake.set(awake);
    }
}
impl Drop for App {
    fn drop(&mut self) {
        self.learning.stop();
        self.notices.quit();
        self.plugins.finish();
        if self.ready_to_close {
            return;
        }
        let _ = self.store.save(&mut self.desk);
    }
}
