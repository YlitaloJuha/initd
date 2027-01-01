//! Settings → Plugins. Every change starts with a click here and waits for a second one, because
//! a plugin can run code on this computer. Agents have no way to this page.
use super::*;
use crate::plugins::{
    App as Account, Catalogue, Change, Details, New, Offer, Outcome, Plugin, Review, Server, does,
    told,
};
use std::{
    cell::Cell,
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
mod page;
mod question;
use question::{Item, Question};

/// Asking the CLIs again takes seconds. Until then the last answer is good enough.
const FRESH: Duration = Duration::from_secs(600);

pub(super) enum Event {
    Saved(Option<Catalogue>),
    /// With the turn of the side when it was asked.
    Installed(u64, Reply<Vec<Plugin>>),
    Catalogue(Reply<Catalogue>),
    Offers(Reply<HashMap<String, Offer>>),
    /// Something that did not keep the rest from going on.
    Trouble(String),
    Servers(Reply<Vec<Server>>),
    Details(u64, Reply<Arc<Details>>),
    Changed(Change, Reply<(Outcome, Vec<Plugin>)>),
    SignInPage(Arc<AtomicBool>, String),
    SignedIn(Arc<AtomicBool>, Reply<()>),
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Installed,
    Browse,
}

#[derive(Default)]
struct Side {
    /// Whether this visit has asked for the lists.
    opened: bool,
    loading: bool,
    /// Looking for updates, which can take a download.
    comparing: bool,
    /// The catalogue with the installed plugins marked in it. Only kept while the page is open.
    plugins: Vec<Plugin>,
    installed: Vec<Plugin>,
    known: bool,
    /// What the marketplaces have for the installed ones, by id.
    offers: HashMap<String, Offer>,
    saved: i64,
    /// When the marketplaces were asked, and when this list came.
    checked: i64,
    /// Whether asking them again has failed since.
    refused: bool,
    listed: Option<Instant>,
    servers: Vec<Server>,
    asking_servers: bool,
    /// Something changed since the servers were asked for.
    ask_servers_again: bool,
    /// Goes up with every change, so that a list from before it is not taken for a new one.
    turn: u64,
    errors: Vec<String>,
    /// The change at work and those that the same yes was for.
    changing: Option<(Change, Item)>,
    next: VecDeque<(Change, Item)>,
    /// What came of the last changes, with the names of the plugins.
    results: Vec<(String, Reply<String>)>,
    accounts: Vec<Account>,
}
impl Side {
    fn index(&self, id: &str) -> Option<usize> {
        self.plugins.iter().position(|plugin| plugin.id == id)
    }
    fn find(&self, id: &str) -> Option<&Plugin> {
        self.plugins.iter().find(|plugin| plugin.id == id)
    }

    /// Mark what is installed. The installed list knows little more than names.
    fn mark(&mut self) {
        self.plugins.retain(|plugin| !plugin.loose);
        let mut at: HashMap<&str, usize> = HashMap::new();
        for (i, plugin) in self.plugins.iter().enumerate() {
            at.insert(&plugin.id, i);
        }
        let places: Vec<_> = self
            .installed
            .iter()
            .map(|plugin| at.get(plugin.id.as_str()).copied())
            .collect();
        for plugin in &mut self.plugins {
            plugin.state = None;
        }
        for (plugin, place) in self.installed.iter().zip(places) {
            if let Some(i) = place {
                // Two plugins of Codex can have the same name, and this is the installed one.
                if plugin.remote.is_some() && plugin.remote != self.plugins[i].remote {
                    self.plugins[i] = Plugin {
                        place: self.plugins[i].place,
                        market: self.plugins[i].market.clone(),
                        ..plugin.clone()
                    };
                }
                let row = &mut self.plugins[i];
                row.state = plugin.state.clone();
                row.folder = plugin.folder.clone();
                row.live = plugin.live;
                row.version = plugin.version.clone();
            } else {
                let mut plugin = plugin.clone();
                plugin.loose = true;
                self.plugins.push(plugin);
            }
        }
    }

    /// What the marketplace has for an installed plugin, unless that was for another version.
    fn offer(&self, plugin: &Plugin) -> Option<&Offer> {
        let there = plugin.state.is_some();
        let offer = self.offers.get(&plugin.id).filter(|_| there)?;
        (offer.from == plugin.version).then_some(offer)
    }
    /// An update that is certain.
    fn update(&self, plugin: &Plugin) -> Option<&Offer> {
        let offer = self.offer(plugin)?;
        matches!(offer.new, Some(New::Version(_) | New::Files)).then_some(offer)
    }
    fn updates(&self) -> impl Iterator<Item = &Plugin> {
        self.plugins
            .iter()
            .filter(|plugin| self.update(plugin).is_some())
    }

    fn change_of(&self, id: &str) -> Option<Change> {
        let all = self.changing.iter().chain(&self.next);
        let mut own = all.filter(|(_, item)| item.read.plugin.id == id);
        own.next().map(|(change, _)| *change)
    }

    /// The server of an installed plugin that waits for a sign-in.
    fn waiting(&self, plugin: &Plugin) -> Option<&Server> {
        let mut servers = self.servers.iter();
        servers.find(|server| server.plugin.as_deref() == Some(plugin.name()))
    }
    /// Servers that wait and belong to no installed plugin.
    fn alone(&self) -> impl Iterator<Item = &Server> {
        self.servers.iter().filter(|server| {
            let own = |plugin: &Plugin| server.plugin.as_deref() == Some(plugin.name());
            !self.installed.iter().any(own)
        })
    }
}

fn builtin(plugin: &Plugin) -> bool {
    plugin.state.as_ref().is_some_and(|state| state.builtin)
}

#[derive(Clone)]
enum Look {
    /// Reading it can take a download, which nobody asked for yet.
    Unread,
    Loading,
    Ready(Arc<Details>),
    Failed(String),
}

/// The details of a plugin on their way or here.
struct Reading {
    /// What they are about. The lists can change while the user reads.
    plugin: Plugin,
    look: Look,
    /// Which answer this waits for.
    asked: u64,
    stop: Arc<AtomicBool>,
}
impl Reading {
    /// For a question that shows none.
    fn none(plugin: Plugin) -> Self {
        Self::here(plugin, Look::Ready(Default::default()))
    }
    fn here(plugin: Plugin, look: Look) -> Self {
        Self {
            plugin,
            look,
            asked: 0,
            stop: Default::default(),
        }
    }
    fn details(&self) -> Option<&Details> {
        match &self.look {
            Look::Ready(details) => Some(details),
            _ => None,
        }
    }
    fn loading(&self) -> bool {
        matches!(self.look, Look::Loading)
    }
}
impl Drop for Reading {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// The lines on the page of a plugin that open a list.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fact {
    Adds,
    Runs,
    Cost,
    Brings,
    By,
}

/// The page of one plugin, with a block for each CLI that has it.
struct Open {
    blocks: Vec<(Provider, Reading)>,
    more: Option<(Provider, Fact)>,
}

struct SignIn {
    provider: Provider,
    server: Server,
    page: Option<String>,
    stop: Arc<AtomicBool>,
}
impl SignIn {
    // The CLI can queue a reply just before Cancel. The same provider
    // and server can have a new attempt by the time the window reads it.
    fn matches(&self, p: Provider, stop: &Arc<AtomicBool>) -> bool {
        self.provider == p && Arc::ptr_eq(&self.stop, stop)
    }
}
impl Drop for SignIn {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub(super) struct View {
    sides: [Side; 2],
    tab: Tab,
    query: String,
    open: Option<Open>,
    question: Option<Question>,
    sign_in: Option<SignIn>,
    /// Counts the details that were asked for.
    asked: u64,
    /// Each of them holds a copy until its files are gone.
    working: Arc<()>,
    /// Ends the search for updates when the page closes.
    stop: Arc<AtomicBool>,
    /// Where the keyboard was before the question that a change came from.
    asker: Option<egui::Id>,
    /// Counts the changes of the lists, so that rows are only sorted when something changed.
    version: u64,
    pairs: [HashMap<usize, (usize, String)>; 2],
    paired: Option<u64>,
    rows: [Vec<usize>; 2],
    /// How many more rows than at first, for each side.
    more: [usize; 2],
    /// Whether the folded lines are open.
    builtin: bool,
    connectors: bool,
    listed: Option<(u64, Tab, String)>,
}

enum Act {
    Refresh,
    /// With what the keyboard was on.
    Open(Provider, usize, Option<egui::Id>),
    More(Option<(Provider, Fact)>),
    Ask(Question),
    Both(bool),
    Answer,
    Cancel,
    Forget(Provider),
    SignIn(Provider, Server),
    StopSignIn,
    Providers,
}

fn mark(ui: &mut Ui, p: Provider) {
    let (icon, ink) = Icon::route(Route::Single(p));
    let (r, _) = ui.allocate_exact_size(egui::vec2(16., 18.), egui::Sense::hover());
    icon.draw(ui.painter(), r.center(), 15., ink);
}

impl View {
    pub(super) fn begin_sign_in(
        &mut self,
        provider: Provider,
        server: Server,
    ) -> Option<Arc<AtomicBool>> {
        if self.sign_in.is_some() {
            return None;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.sign_in = Some(SignIn {
            provider,
            server,
            page: None,
            stop: stop.clone(),
        });
        Some(stop)
    }

    pub(super) fn changing(&self) -> bool {
        BOTH.into_iter().any(|p| self.changes(p))
    }

    /// What is being changed right now, for the bar at the bottom.
    pub(super) fn under_way(&self, p: Provider) -> Option<String> {
        let (change, item) = self.sides[p as usize].changing.as_ref()?;
        let doing = match change {
            Change::Install => "Installing",
            Change::Remove => "Removing",
            Change::TurnOn => "Turning on",
            Change::TurnOff => "Turning off",
            Change::Update => "Updating",
        };
        let name = chrome::short(item.read.plugin.title(), 24);
        Some(format!("{doing} {name}…"))
    }

    pub(super) fn changes(&self, p: Provider) -> bool {
        let side = &self.sides[p as usize];
        side.changing.is_some() || !side.next.is_empty()
    }

    /// Whether the page of a plugin is open.
    pub(super) fn opened(&self) -> bool {
        self.open.is_some()
    }

    fn leave(&mut self) {
        self.open = None;
        self.question = None;
        self.stop.store(true, Ordering::Release);
        self.stop = Default::default();
    }

    /// Before initd quits, let the details clear away the files that they fetched.
    pub(super) fn finish(&mut self) {
        self.leave();
        let end = Instant::now() + Duration::from_secs(3);
        while Arc::strong_count(&self.working) > 1 && Instant::now() < end {
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// Give the memory back. The next visit reads the saved lists again.
    pub(super) fn close(&mut self) {
        if !self.sides.iter().any(|side| side.opened) {
            return;
        }
        for side in &mut self.sides {
            side.opened = false;
            side.plugins = vec![];
            side.results.clear();
            side.accounts.clear();
        }
        self.leave();
        self.rows = Default::default();
        self.pairs = Default::default();
        self.version += 1;
    }

    /// Find the plugins that both offer, then the rows of this tab and search.
    fn list(&mut self) {
        if self.paired != Some(self.version) {
            self.paired = Some(self.version);
            self.pairs = Default::default();
            let [claude, codex] = &self.sides;
            for (a, b, why) in crate::plugins::pairs(&claude.plugins, &codex.plugins) {
                if let (Some(a), Some(b)) = (claude.index(&a), codex.index(&b)) {
                    self.pairs[0].insert(a, (b, why.clone()));
                    self.pairs[1].insert(b, (a, why));
                }
            }
        }
        let query = self.query.trim().to_lowercase();
        let wanted = (self.version, self.tab, query);
        if self.listed.as_ref() == Some(&wanted) {
            return;
        }
        if self
            .listed
            .as_ref()
            .is_none_or(|old| (old.1, &old.2) != (wanted.1, &wanted.2))
        {
            self.more = [0; 2];
        }
        let query = &wanted.2;
        let words: Vec<_> = query.split_whitespace().collect();
        self.rows = BOTH.map(|p| {
            let plugins = self.sides[p as usize].plugins.iter().enumerate();
            let mut rows: Vec<_> = plugins
                .filter(|(_, plugin)| match self.tab {
                    Tab::Installed => plugin.state.is_some(),
                    Tab::Browse => !plugin.loose && !builtin(plugin),
                })
                .filter(|(_, plugin)| words.iter().all(|word| plugin.find.contains(word)))
                .map(|(i, plugin)| {
                    let title = plugin.title().to_lowercase();
                    let rank = if query.is_empty() || title.starts_with(query.as_str()) {
                        0
                    } else if title.contains(query.as_str()) {
                        1
                    } else {
                        2
                    };
                    let place = match self.tab {
                        Tab::Installed => 0,
                        Tab::Browse => plugin.place,
                    };
                    ((builtin(plugin), rank, place, title), i)
                })
                .collect();
            rows.sort();
            rows.into_iter().map(|(_, i)| i).collect()
        });
        self.listed = Some(wanted);
    }

    /// The same plugin of the other CLI, and how that is known.
    fn pair(&self, p: Provider, i: usize) -> Option<(&Plugin, &str)> {
        let (other, why) = self.pairs[p as usize].get(&i)?;
        let plugin = self.sides[1 - p as usize].plugins.get(*other)?;
        Some((plugin, why))
    }

    /// The plugin of the other CLI with the same name, when nothing shows that it is the same.
    fn namesake(&self, p: Provider, i: usize) -> Option<&Plugin> {
        if self.pairs[p as usize].contains_key(&i) {
            return None;
        }
        let name = self.sides[p as usize].plugins.get(i)?.name();
        let mut others = self.sides[1 - p as usize].plugins.iter();
        others.find(|other| other.name().eq_ignore_ascii_case(name))
    }

    fn ready(&self, p: Provider, setup: &Setup) -> bool {
        let i = p as usize;
        !self.changes(p)
            && self.sides[i].known
            && setup.info[i].fingerprint.is_some()
            && !setup.updating[i]
            && !setup.connections[i].running()
    }
}

#[cfg(all(test, unix))]
impl View {
    /// Whether a CLI still works on a list, on details or on a change.
    pub(super) fn busy(&self) -> bool {
        let sides = &mut self.sides.iter();
        let open = self.open.iter().flat_map(|open| &open.blocks);
        let open = open.map(|(_, read)| read);
        let asked = self.question.iter().flat_map(|question| &question.items);
        self.changing()
            || self.sign_in.is_some()
            || sides.any(|side| side.loading || side.comparing || side.asking_servers)
            || open
                .chain(asked.map(|item| &item.read))
                .any(Reading::loading)
    }
    pub(super) fn working(&self) -> usize {
        Arc::strong_count(&self.working) - 1
    }
    pub(super) fn waiting_for_page(&self) -> bool {
        self.sign_in.as_ref().is_some_and(|now| now.page.is_none())
    }
    pub(super) fn search(&mut self, query: &str) {
        self.query = query.into();
    }
    pub(super) fn browse(&mut self, on: bool) {
        self.tab = if on { Tab::Browse } else { Tab::Installed };
        self.open = None;
    }
    pub(super) fn count(&self, p: Provider) -> usize {
        self.sides[p as usize].plugins.len()
    }
    pub(super) fn asking(&self) -> bool {
        self.question.is_some()
    }
}

const MOVED: &str = "The marketplace changed it just now. Check it again first.";

fn done(change: Change) -> &'static str {
    match change {
        Change::Install => "Installed.",
        Change::Remove => "Removed.",
        Change::TurnOn => "Turned on.",
        Change::TurnOff => "Turned off.",
        Change::Update => "Updated.",
    }
}

impl App {
    /// The page keeps its toolbar in place, so it scrolls by itself.
    pub(super) fn plugins_body(&mut self, ui: &mut Ui, ctx: &Context, area: egui::Rect) {
        for p in BOTH {
            self.load_plugins(p, false, ctx);
        }
        let mut act = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            self.plugins.page(ui, &self.setup, &mut act);
        });
        self.plugins_act(act, ctx);
    }

    /// The page of one plugin, over the settings.
    pub(super) fn plugin_page(&mut self, ui: &mut Ui, ctx: &Context, bounds: egui::Rect) {
        let mut act = None;
        let name = self.plugins.open.as_ref().and_then(|open| {
            let (_, read) = open.blocks.first()?;
            Some(read.plugin.title().to_owned())
        });
        let (view, setup) = (&self.plugins, &self.setup);
        let done = self
            .sheet
            .show(ui, bounds, &name.unwrap_or_default(), |ui| {
                view.details(ui, setup, &mut act);
            });
        if done {
            self.close_plugin(ctx);
        } else {
            self.plugins_act(act, ctx);
        }
    }

    pub(super) fn close_plugin(&mut self, ctx: &Context) {
        self.plugins.open = None;
        self.plugins.question = None;
        self.sheet.close(ctx);
    }

    fn plugins_act(&mut self, act: Option<Act>, ctx: &Context) {
        let view = &mut self.plugins;
        match act {
            None => {}
            Some(Act::Refresh) => {
                for p in BOTH {
                    self.load_plugins(p, true, ctx);
                }
            }
            Some(Act::Open(p, i, back)) => self.open_plugin(p, i, back, ctx),
            Some(Act::More(more)) => {
                if let Some(open) = &mut view.open {
                    open.more = more;
                }
            }
            Some(Act::Ask(question)) => self.ask_plugin(question, ctx),
            Some(Act::Both(on)) => self.ask_both(on, ctx),
            Some(Act::Cancel) => {
                if let Some(question) = view.question.take() {
                    question.closed(ctx);
                }
            }
            Some(Act::Answer) => self.change_plugins(ctx),
            Some(Act::Forget(p)) => {
                view.sides[p as usize].results.clear();
                view.sides[p as usize].accounts.clear();
            }
            Some(Act::SignIn(p, server)) => self.sign_in_to(p, server, ctx),
            Some(Act::StopSignIn) => view.sign_in = None,
            Some(Act::Providers) => self.dialog = Dialog::Setup,
        }
    }

    fn plugin_work(
        &self,
        ctx: &Context,
        p: Provider,
        work: impl FnOnce(&Installation) -> Event + Send + 'static,
    ) {
        let info = self.setup.info[p as usize].clone();
        self.background(ctx, move || Message::Plugins(p, work(&info)));
    }

    /// Show the saved list at once, then what is installed, then the new list and the updates.
    /// `again` also lets the CLI ask its marketplaces.
    pub(super) fn load_plugins(&mut self, p: Provider, again: bool, ctx: &Context) {
        let info = &self.setup.info[p as usize];
        let side = &mut self.plugins.sides[p as usize];
        if side.loading || info.fingerprint.is_none() || side.opened && !again {
            return;
        }
        let fresh = side.listed.is_some_and(|at| at.elapsed() < FRESH) && !again;
        let empty = side.plugins.is_empty();
        side.opened = true;
        side.loading = true;
        side.comparing = true;
        side.refused &= !again;
        side.errors.clear();
        // Something to show before the first answer.
        side.mark();
        self.plugins.version += 1;
        let dir = self.store.dir.clone();
        let (tx, info, repaint) = (self.tx.clone(), info.clone(), ctx.clone());
        let (turn, known) = (side.turn, side.offers.clone());
        let (stop, working) = (self.plugins.stop.clone(), self.plugins.working.clone());
        thread::spawn(move || {
            let send = |event| {
                let _ = tx.send(Message::Plugins(p, event));
                repaint.request_repaint();
            };
            let here = crate::plugins::installed(p, &info).map_err(|e| told(&e));
            let ids: Vec<_> = here.iter().flatten().map(|p| p.id.clone()).collect();
            // Only these have something to compare with.
            let own = |list: &Catalogue| -> Vec<Plugin> {
                let all = list.plugins.iter();
                all.filter(|p| ids.contains(&p.id)).cloned().collect()
            };
            let installed = here.clone().unwrap_or_default();
            let mut offered = vec![];
            let mut found = false;
            let mut listed = here.is_ok();
            if empty {
                let saved = crate::plugins::saved(&dir, p);
                if let Some(list) = &saved {
                    offered = own(list);
                    found = true;
                }
                send(Event::Saved(saved));
            }
            send(Event::Installed(turn, here));
            let mut refreshed = false;
            if again {
                match crate::plugins::refresh(p, &info) {
                    Ok(()) => refreshed = true,
                    Err(e) => send(Event::Trouble(told(&e))),
                }
            }
            send(Event::Catalogue(if fresh && found {
                Err(String::new())
            } else {
                let list = crate::plugins::catalogue(p, &info, &dir, refreshed);
                match &list {
                    Ok(list) => offered = own(list),
                    Err(_) => listed &= found,
                }
                list.map_err(|e| told(&e))
            }));
            let offers = if listed {
                let offers = crate::plugins::offers(p, &installed, &offered, &known, &stop);
                offers.map_err(|e| told(&e))
            } else {
                Err(String::new())
            };
            drop(working);
            send(Event::Offers(offers));
        });
        self.load_servers(p, ctx);
    }

    pub(super) fn load_servers(&mut self, p: Provider, ctx: &Context) {
        let side = &mut self.plugins.sides[p as usize];
        if std::mem::replace(&mut side.asking_servers, true) {
            side.ask_servers_again = true;
            return;
        }
        self.plugin_work(ctx, p, move |info| {
            Event::Servers(crate::plugins::servers(p, info).map_err(|e| told(&e)))
        });
    }

    /// Open the page of a plugin, with the same plugin of the other CLI on it.
    fn open_plugin(&mut self, p: Provider, i: usize, back: Option<egui::Id>, ctx: &Context) {
        let view = &mut self.plugins;
        let Some(plugin) = view.sides[p as usize].plugins.get(i).cloned() else {
            return;
        };
        let other = view.pair(p, i).map(|(other, _)| other.clone());
        view.question = None;
        let mut blocks = vec![(p, self.read_plugin(p, plugin, None, ctx))];
        if let Some(other) = other {
            let p = BOTH[1 - p as usize];
            let read = if other.state.is_some() {
                self.read_plugin(p, other, None, ctx)
            } else {
                Reading::here(other, Look::Unread)
            };
            blocks.push((p, read));
            blocks.sort_by_key(|(p, _)| *p as usize);
        }
        self.plugins.open = Some(Open { blocks, more: None });
        self.sheet.open(ctx, back);
    }

    /// Ask for the details of a plugin, or for what is new in it since the installed one.
    fn read_plugin(
        &mut self,
        p: Provider,
        plugin: Plugin,
        installed: Option<Plugin>,
        ctx: &Context,
    ) -> Reading {
        let view = &mut self.plugins;
        view.asked += 1;
        let asked = view.asked;
        let stop = Arc::<AtomicBool>::default();
        let (ended, working, about) = (stop.clone(), view.working.clone(), plugin.clone());
        self.plugin_work(ctx, p, move |info| {
            let result = match &installed {
                Some(installed) => crate::plugins::news(p, info, installed, &about, &ended),
                None => crate::plugins::details(p, info, &about, &ended),
            };
            drop(working);
            Event::Details(asked, result.map(Arc::new).map_err(|e| told(&e)))
        });
        Reading {
            plugin,
            look: Look::Loading,
            asked,
            stop,
        }
    }

    /// Show a question. It reads what it has to say while it is there.
    fn ask_plugin(&mut self, mut question: Question, ctx: &Context) {
        // Only what adds something to this computer has more to say.
        let change = question.change;
        if matches!(change, Change::Install | Change::TurnOn | Change::Update) {
            for item in &mut question.items {
                let plugin = item.read.plugin.clone();
                let open = self.plugins.open.as_ref();
                let read = open.iter().flat_map(|open| &open.blocks).find(|(p, read)| {
                    let here = !matches!(read.look, Look::Loading | Look::Unread);
                    change != Change::Update && *p == item.provider && read.plugin == plugin && here
                });
                let read = read.map(|(_, read)| read);
                item.read = match read {
                    Some(read) => Reading::here(plugin, read.look.clone()),
                    None => {
                        let side = &self.plugins.sides[item.provider as usize];
                        let installed = (change == Change::Update)
                            .then(|| side.find(&plugin.id).cloned())
                            .flatten();
                        self.read_plugin(item.provider, plugin, installed, ctx)
                    }
                };
            }
        }
        self.plugins.question = Some(question);
        motion::dialog::turned(ctx);
    }

    /// Add the same plugin of the other CLI to the question, or take it out again.
    fn ask_both(&mut self, on: bool, ctx: &Context) {
        let Some(question) = &self.plugins.question else {
            return;
        };
        let Some((id, _)) = &question.other else {
            return;
        };
        let p = BOTH[1 - question.items[0].provider as usize];
        let plugin = self.plugins.sides[p as usize].find(id).cloned();
        let item = plugin
            .filter(|_| on)
            .map(|plugin| Item::new(p, self.read_plugin(p, plugin, None, ctx)));
        if let Some(question) = &mut self.plugins.question {
            question.items.truncate(1);
            question.items.extend(item);
            question.again();
        }
    }

    /// Read the details again if the lists now say something else about the open plugin, and take
    /// away a question that is about something else now.
    fn look_again(&mut self, p: Provider, ctx: &Context) {
        let view = &mut self.plugins;
        let side = &mut view.sides[p as usize];
        let offered = |plugin: &Plugin| {
            let version = plugin.version.clone();
            let (source, remote) = (plugin.source.clone(), plugin.remote.clone());
            let sets = (plugin.along.clone(), plugin.inline.clone());
            (source, remote, sets, version)
        };
        let on = |plugin: &Plugin| plugin.state.as_ref().map(|state| state.enabled);
        if let Some(question) = &view.question {
            let change = question.change;
            let (mut stale, mut moved) = (false, None);
            for item in question.items.iter().filter(|item| item.provider == p) {
                let seen = &item.read.plugin;
                let now = side.find(&seen.id);
                match change {
                    Change::Install => {
                        stale |= now.is_none_or(|now| now.state.is_some());
                        if now.is_some_and(|now| offered(now) != offered(seen)) {
                            moved = Some(seen.title().to_owned());
                        }
                    }
                    Change::Update => {
                        let offer = now.and_then(|now| side.offer(now));
                        stale |= offer.is_none_or(|offer| offer.new.is_none());
                        if offer.is_some_and(|offer| offered(&offer.plugin) != offered(seen)) {
                            moved = Some(seen.title().to_owned());
                        }
                    }
                    _ => {
                        stale |=
                            now.is_none_or(|now| on(now) != on(seen) || now.remote != seen.remote);
                    }
                }
            }
            if stale || moved.is_some() {
                view.question = None;
            }
            if let (false, Some(title)) = (stale, moved) {
                side.results.push((title, Err(MOVED.into())));
            }
        }
        let Some(open) = &mut view.open else {
            return;
        };
        let Some(at) = open.blocks.iter().position(|(own, _)| *own == p) else {
            return;
        };
        let read = &mut open.blocks[at].1;
        let seen = &read.plugin;
        let Some(now) = side.find(&seen.id) else {
            // While the lists load there may be none.
            if side.known && !side.loading {
                open.blocks.remove(at);
                if open.blocks.is_empty() {
                    self.close_plugin(ctx);
                }
            }
            return;
        };
        let changed = offered(now) != offered(seen) || now.state.is_some() != seen.state.is_some();
        read.plugin.state.clone_from(&now.state);
        if changed {
            let now = now.clone();
            let read = if matches!(read.look, Look::Unread) && now.state.is_none() {
                Reading::here(now, Look::Unread)
            } else {
                self.read_plugin(p, now, None, ctx)
            };
            if let Some(open) = &mut self.plugins.open {
                open.blocks[at].1 = read;
            }
        }
    }

    pub(super) fn change_plugins(&mut self, ctx: &Context) {
        let ready = BOTH.map(|p| self.plugins.ready(p, &self.setup));
        let Some(question) = self.plugins.question.take() else {
            return;
        };
        question.closed(ctx);
        self.plugins.asker = question.back;
        let mut asked = [false; 2];
        for item in question.items {
            let i = item.provider as usize;
            if !ready[i] {
                continue;
            }
            let side = &mut self.plugins.sides[i];
            if !std::mem::replace(&mut asked[i], true) {
                side.results.clear();
                side.accounts.clear();
            }
            side.next.push_back((question.change, item));
        }
        for p in BOTH {
            self.next_change(p, ctx);
        }
    }

    fn next_change(&mut self, p: Provider, ctx: &Context) {
        let side = &mut self.plugins.sides[p as usize];
        if side.changing.is_some() {
            return;
        }
        let Some((change, item)) = side.next.pop_front() else {
            return;
        };
        let details = item.read.details();
        let review = Review {
            plugin: item.read.plugin.clone(),
            from: item.from.clone(),
            marks: details.map_or(vec![], |details| details.marks.clone()),
        };
        let accept = item.command.as_ref().map(|(_, hash)| hash.clone());
        side.changing = Some((change, item));
        side.turn += 1;
        self.plugin_work(ctx, p, move |info| {
            let result = crate::plugins::change(p, info, &review, change, accept.as_deref());
            Event::Changed(change, result.map_err(|e| told(&e)))
        });
    }

    fn sign_in_to(&mut self, p: Provider, server: Server, ctx: &Context) {
        let name = server.name.clone();
        let Some(stop) = self.plugins.begin_sign_in(p, server) else {
            return;
        };
        let (tx, repaint) = (self.tx.clone(), ctx.clone());
        self.plugin_work(ctx, p, move |info| {
            let result = crate::plugins::sign_in(p, info, &name, &stop, |page| {
                if !stop.load(Ordering::Acquire) {
                    let _ = tx.send(Message::Plugins(p, Event::SignInPage(stop.clone(), page)));
                    repaint.request_repaint();
                }
            });
            Event::SignedIn(stop, result.map_err(|e| told(&e)))
        });
    }

    /// What came of a change, in words. A command that waits for a yes gives none.
    fn plugin_result(
        &mut self,
        p: Provider,
        change: Change,
        item: &Item,
        result: Reply<(Outcome, Vec<Plugin>)>,
        shown: bool,
    ) -> Option<Reply<String>> {
        let view = &mut self.plugins;
        let side = &mut view.sides[p as usize];
        let (outcome, plugins) = match result {
            Ok(done) => done,
            Err(error) => return Some(Err(error)),
        };
        side.installed = plugins;
        if side.opened {
            side.mark();
        }
        match outcome {
            Outcome::Moved(plugin) => {
                if change == Change::Install
                    && let Some(i) = side.index(&plugin.id)
                {
                    side.plugins[i] = *plugin;
                    side.mark();
                } else {
                    // It shows as an update again once it was compared.
                    side.offers.remove(&plugin.id);
                }
                Some(Err(MOVED.into()))
            }
            Outcome::Done { note, apps, also } => {
                side.accounts.extend(apps);
                let id = &item.read.plugin.id;
                let now = side.installed.iter().find(|p| p.id == *id);
                if change == Change::Update
                    && let (Some(offer), Some(now)) = (side.offers.get_mut(id), now)
                    && [New::Version(now.version.clone()), New::Files]
                        .iter()
                        .any(|new| offer.new.as_ref() == Some(new))
                {
                    // It is what the marketplace had, so there is nothing newer.
                    (offer.from, offer.new) = (now.version.clone(), None);
                }
                let done = done(change);
                let mut text = if change == Change::Update && !note.is_empty() {
                    note
                } else if note.is_empty() {
                    done.into()
                } else {
                    format!("{done} {note}")
                };
                if !also.is_empty() {
                    text += &format!(" Also on now: {}.", also.join(", "));
                }
                // As the question named them, also when the details were not known.
                let along = &item.read.plugin.along;
                let mut named: Vec<_> = match change {
                    Change::Install => along.all().collect(),
                    _ => along.needs.iter().collect(),
                };
                named.extend(item.read.details().iter().flat_map(|d| &d.needs));
                let mut new = also;
                new.retain(|id| !named.contains(&id));
                Some(if new.is_empty() {
                    Ok(text)
                } else {
                    // Not a failure, but nobody said yes to these.
                    Err(format!(
                        "{text} The question did not name {}. Check it or turn it off.",
                        new.join(", ")
                    ))
                })
            }
            Outcome::Command { command, hash } => {
                if !shown || view.question.is_some() || !side.next.is_empty() {
                    return Some(Err("The marketplace wants to run a command first. Try this plugin by itself to see it.".into()));
                }
                let read = Reading::here(item.read.plugin.clone(), item.read.look.clone());
                let item = Item {
                    command: Some((command, hash)),
                    from: item.from.clone(),
                    ..Item::new(p, read)
                };
                let mut question = Question::new(change, vec![item]);
                question.back = view.asker;
                view.question = Some(question);
                None
            }
        }
    }

    pub(super) fn plugin_event(&mut self, ctx: &Context, p: Provider, event: Event) {
        let shown = self.dialog == Dialog::Plugins;
        let view = &mut self.plugins;
        let side = &mut view.sides[p as usize];
        let fail = |side: &mut Side, error: String| {
            if !error.is_empty() && !side.errors.contains(&error) {
                side.errors.push(error);
            }
        };
        match event {
            Event::Saved(list) => {
                if let Some(list) = list
                    && side.opened
                {
                    side.saved = list.saved;
                    side.checked = list.checked;
                    side.plugins = list.plugins;
                    side.mark();
                }
            }
            // A change came in between, and its own answer is newer.
            Event::Installed(turn, _) if turn != side.turn => return,
            Event::Installed(_, Ok(plugins)) => {
                side.installed = plugins;
                side.known = true;
                if side.opened {
                    side.mark();
                }
            }
            Event::Installed(_, Err(error)) => fail(side, error),
            Event::Trouble(error) => {
                side.refused = true;
                fail(side, error);
            }
            Event::Catalogue(result) => {
                side.loading = false;
                match result {
                    Ok(list) => {
                        side.listed = Some(Instant::now());
                        side.saved = list.saved;
                        side.checked = list.checked;
                        if side.opened {
                            side.plugins = list.plugins;
                            side.mark();
                        }
                    }
                    Err(error) => {
                        side.refused |= !error.is_empty();
                        fail(side, error);
                    }
                }
            }
            Event::Offers(result) => {
                side.comparing = false;
                // Without a list to compare with, what was found before still counts.
                if let Ok(offers) = result {
                    side.offers = offers;
                }
            }
            Event::Servers(result) => {
                side.asking_servers = false;
                match result {
                    Ok(servers) => side.servers = servers,
                    Err(error) => fail(side, error),
                }
                if std::mem::take(&mut side.ask_servers_again) {
                    self.load_servers(p, ctx);
                }
                return;
            }
            Event::Details(asked, result) => {
                let look = match result {
                    Ok(details) => Look::Ready(details),
                    Err(error) => Look::Failed(error),
                };
                let mut open = view.open.iter_mut().flat_map(|open| &mut open.blocks);
                if let Some((_, read)) = open.find(|(_, read)| read.asked == asked) {
                    read.look = look;
                } else if let Some(question) = &mut view.question
                    && let Some(item) = question.items.iter_mut().find(|i| i.read.asked == asked)
                {
                    item.read.look = look;
                    question.again();
                }
                return;
            }
            Event::Changed(change, result) => {
                let Some((_, item)) = side.changing.take() else {
                    return;
                };
                side.turn += 1;
                let moved = matches!(result, Ok((Outcome::Moved(_), _)));
                let result = self.plugin_result(p, change, &item, result, shown);
                let failed = matches!(result, Some(Err(_)));
                if let Some(result) = result {
                    let title = item.read.plugin.title().to_owned();
                    if !shown {
                        let (Ok(text) | Err(text)) = &result;
                        let text = format!("{title} · {} · {text}", p.name());
                        self.tell(text, result.is_ok());
                    }
                    // The row already shows what went as expected.
                    if result != Ok(done(change).into()) {
                        self.plugins.sides[p as usize].results.push((title, result));
                    }
                }
                self.plugins.version += 1;
                self.look_again(p, ctx);
                let gone = |open: &Open| open.blocks.iter().all(|(_, r)| r.plugin.state.is_none());
                if change == Change::Remove && self.plugins.open.as_ref().is_some_and(gone) {
                    self.close_plugin(ctx);
                }
                self.next_change(p, ctx);
                if self.plugins.changes(p) {
                    return;
                }
                if moved && change == Change::Update {
                    self.load_plugins(p, true, ctx);
                }
                self.load_servers(p, ctx);
                if failed {
                    // It can have changed something before it failed.
                    let turn = self.plugins.sides[p as usize].turn;
                    self.plugin_work(ctx, p, move |info| {
                        let list = crate::plugins::installed(p, info);
                        Event::Installed(turn, list.map_err(|e| told(&e)))
                    });
                }
                if !moved {
                    // Commands and skills in the composer come from the plugins too.
                    self.inspect(p, true, ctx);
                }
                return;
            }
            Event::SignInPage(stop, page) => {
                if let Some(now) = &mut view.sign_in
                    && now.matches(p, &stop)
                {
                    ctx.open_url(egui::OpenUrl::new_tab(&page));
                    now.page = Some(page);
                }
                return;
            }
            Event::SignedIn(stop, result) => {
                let Some(now) = view.sign_in.take_if(|now| now.matches(p, &stop)) else {
                    return;
                };
                let name = now.server.label();
                match result {
                    Ok(()) => {
                        side.servers.retain(|server| server != &now.server);
                        self.forget_connectors(p);
                        if !shown {
                            self.notice = format!("Signed in to {name}.");
                        }
                        self.load_servers(p, ctx);
                    }
                    Err(error) => {
                        let error = format!("Could not sign in to {name}. {error}");
                        if shown {
                            fail(side, error);
                        } else {
                            self.notice = error;
                        }
                    }
                }
                return;
            }
        }
        view.version += 1;
        self.look_again(p, ctx);
    }
}

/// Made-up plugins for the previews, so that these show no paths or names of this computer.
#[cfg(all(test, unix))]
pub(super) mod demo {
    use super::{question::Item, *};
    use crate::plugins::{Part, Source, State};

    fn plugin(id: &str, title: &str, version: &str, about: &str, by: &str) -> Plugin {
        let site = title.to_lowercase().replace(' ', "-");
        Plugin {
            id: id.into(),
            title: title.into(),
            about: about.into(),
            publisher: by.into(),
            website: format!("https://github.com/{}/{site}", by.to_lowercase()),
            version: version.into(),
            find: format!("{title} {about} {by}").to_lowercase(),
            ..Default::default()
        }
    }
    fn from(mut plugin: Plugin, commit: &str) -> Plugin {
        plugin.source = Source::Git {
            url: plugin.website.clone(),
            path: String::new(),
            commit: commit.into(),
        };
        plugin
    }
    fn on(mut plugin: Plugin, enabled: bool) -> Plugin {
        plugin.state = Some(State {
            enabled,
            ..Default::default()
        });
        plugin
    }
    fn part(kind: &str, names: &[&str]) -> Part {
        Part {
            kind: kind.into(),
            count: names.len(),
            names: names.iter().map(|name| (*name).into()).collect(),
        }
    }
    fn notes(news: bool) -> Details {
        let skills = ["write-note", "find-notes", "weekly-summary"];
        let mut details = Details {
            about: "Keep notes in one place and find them again from any chat.".into(),
            parts: vec![
                part("Skills", &skills[..if news { 3 } else { 2 }]),
                part("Hooks", &["Stop"]),
                part("MCP servers", &["notes"]),
            ],
            permissions: vec!["Hook Stop: node scripts/save.mjs".into()],
            cost: Some((
                "~120 tokens".into(),
                vec![("write-note".into(), "~640".into())],
            )),
            ..Default::default()
        };
        if news {
            let line = |kind: &str, what: &str| (kind.into(), what.into());
            details.news = Some(vec![
                line("New skills", "weekly-summary"),
                line("New hooks", "SessionStart"),
                line("Runs", "Hook SessionStart: node scripts/sync.mjs"),
            ]);
        }
        details
    }
    fn database() -> Details {
        Details {
            parts: vec![
                part("Skills", &["read-schema", "write-query"]),
                part("MCP servers", &["database"]),
            ],
            permissions: vec!["Tool mcp__database__read_schema".into()],
            ..Default::default()
        }
    }

    pub fn fill(view: &mut View) {
        let commit = "4be19c07d2f85a6b3e90417cd8526fa1b7e3c490";
        let claude = "claude-plugins-official";
        let id = |name: &str| format!("{name}@{claude}");
        let rows = [
            (
                "notes",
                "Notes",
                "1.4.0",
                "Keep notes in one place and find them again from any chat",
                "Example",
            ),
            (
                "calendar",
                "Calendar",
                "2.0.1",
                "Plan a day and move meetings around",
                "Daybook",
            ),
            (
                "change-review",
                "Change Review",
                "1.2.3",
                "Checks a change before you commit it",
                "Example",
            ),
            (
                "clangd-lsp",
                "C++ support",
                "1.0.0",
                "Code intelligence for C and C++ through clangd",
                "Anthropic",
            ),
            (
                "browser-tests",
                "Browser Tests",
                "",
                "Runs a page in a browser and reports what broke",
                "Webcheck",
            ),
            (
                "database",
                "Database",
                "",
                "Reads a schema and writes the queries for it",
                "Tables",
            ),
            (
                "design",
                "Design",
                "",
                "Turns a design file into components",
                "Layerline",
            ),
            (
                "errors",
                "Error Reports",
                "",
                "Looks up an error report and the change behind it",
                "Tracewell",
            ),
            (
                "docs-writer",
                "Docs Writer",
                "",
                "Drafts release notes and manuals from a change",
                "Example",
            ),
            (
                "issues",
                "Issues",
                "",
                "Reads, files and updates issues",
                "Backlog",
            ),
            (
                "search",
                "Code Search",
                "",
                "Finds code by what it does, across repositories",
                "Findwell",
            ),
            (
                "security-check",
                "Security Check",
                "",
                "Looks for risky patterns while you edit",
                "Example",
            ),
            (
                "slides",
                "Slides",
                "",
                "Makes slide decks from notes",
                "Deckhand",
            ),
            (
                "translate",
                "Translate",
                "",
                "Translates the texts of an app and keeps the keys",
                "Lingo",
            ),
        ];
        let side = &mut view.sides[0];
        side.plugins = rows
            .iter()
            .enumerate()
            .map(|(i, (name, title, version, about, by))| {
                let row = from(plugin(&id(name), title, version, about, by), commit);
                let row = Plugin {
                    place: i as u32,
                    ..row
                };
                if i < 4 { on(row, i != 3) } else { row }
            })
            .collect();
        for (n, title) in [
            "AGENTS.md",
            "Plugin authoring",
            "Plugin feature flags",
            "Plugin telemetry",
            "Privacy",
            "Security default",
            "Word lists",
            "Steady feature flags",
            "You should know",
        ]
        .iter()
        .enumerate()
        {
            let mut row = on(
                plugin(&format!("cc-plugin-{n}@builtin"), title, "", "", ""),
                n != 8,
            );
            row.website.clear();
            if let Some(state) = &mut row.state {
                state.builtin = true;
            }
            row.loose = true;
            side.plugins.push(row);
        }
        side.offers = side.plugins[..3]
            .iter()
            .map(|p| {
                let new =
                    p.id.starts_with("notes")
                        .then(|| New::Version("1.5.0".into()));
                let version = if new.is_some() { "1.5.0" } else { &p.version };
                let plugin = Plugin {
                    version: version.into(),
                    state: None,
                    ..p.clone()
                };
                (
                    p.id.clone(),
                    Offer {
                        from: p.version.clone(),
                        new,
                        plugin,
                    },
                )
            })
            .collect();
        side.servers = ["plugin:calendar:calendar", "claude.ai Mail"]
            .map(|name| Server {
                name: name.into(),
                plugin: name.starts_with("plugin").then(|| "calendar".into()),
            })
            .into();
        let codex = |name: &str, title: &str, version: &str, about: &str, by: &str| Plugin {
            source: Source::Remote,
            ..plugin(&format!("{name}@openai-curated"), title, version, about, by)
        };
        let side = &mut view.sides[1];
        side.plugins = vec![
            on(
                codex(
                    "notes",
                    "Notes",
                    "1.5.0",
                    "Keep notes in one place",
                    "Example",
                ),
                true,
            ),
            on(
                codex("mail", "Mail", "3.1.0", "Read and draft mail", "Postbox"),
                true,
            ),
            on(
                codex("slides", "Slides", "0.9.2", "Make slide decks", "Deckhand"),
                false,
            ),
            codex(
                "database",
                "Database",
                "",
                "Reads a schema and writes the queries for it",
                "Tables",
            ),
            codex(
                "design",
                "Design",
                "",
                "Turns a design file into components",
                "Layerline",
            ),
            codex(
                "meetings",
                "Meetings",
                "",
                "Summaries and next steps from a meeting",
                "Daybook",
            ),
            codex(
                "spreadsheets",
                "Spreadsheets",
                "",
                "Reads and edits spreadsheets",
                "Gridline",
            ),
            codex(
                "travel",
                "Travel",
                "",
                "Finds trains and flights",
                "Wayfare",
            ),
        ];
        for side in &mut view.sides {
            side.installed = side
                .plugins
                .iter()
                .filter(|p| p.state.is_some())
                .cloned()
                .collect();
            (side.opened, side.known) = (true, true);
            side.checked = jiff::Timestamp::now().as_second() - 130;
            side.saved = side.checked;
        }
        view.version += 1;
    }

    pub fn open(view: &mut View) {
        let codex = Details {
            parts: vec![part("Skills", &["notes"]), part("MCP servers", &["notes"])],
            ..Default::default()
        };
        let read = |i: usize, details: Details| {
            Reading::here(
                view.sides[i].plugins[0].clone(),
                Look::Ready(details.into()),
            )
        };
        view.open = Some(Open {
            blocks: vec![
                (Provider::Claude, read(0, notes(false))),
                (Provider::Codex, read(1, codex)),
            ],
            more: None,
        });
    }
    pub fn more(view: &mut View) {
        if let Some(open) = &mut view.open {
            open.more = Some((Provider::Claude, Fact::Adds));
        }
    }
    pub fn update(view: &mut View) {
        let side = &view.sides[0];
        let mut question = Question::update(Provider::Claude, side, &[&side.plugins[0]]);
        for item in &mut question.items {
            item.read.look = Look::Ready(notes(true).into());
        }
        view.question = Some(question);
    }
    pub fn install(view: &mut View) {
        let row = view.sides[0]
            .plugins
            .iter()
            .find(|p| p.name() == "database")
            .unwrap();
        let read = Reading::here(row.clone(), Look::Ready(database().into()));
        let mut question = Question::new(Change::Install, vec![Item::new(Provider::Claude, read)]);
        let why = "Both say their website is github.com/tables/database, which nobody checks";
        question.other = Some(("database@openai-curated".into(), why.into()));
        view.question = Some(question);
    }
    pub fn answered(view: &mut View) {
        view.question = None;
    }
}
