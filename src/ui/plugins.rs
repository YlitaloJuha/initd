//! Settings → Plugins. Every change starts with a click here and waits for a second one, because
//! a plugin can run code on this computer. Agents have no way to this page.
use super::*;
use crate::plugins::{
    App as Account, Catalogue, Change, Details, Outcome, Plugin, Review, Server, told,
};
use egui::{FontId, Rect, Sense, UiBuilder, vec2};
use std::{
    cell::Cell,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const ROW: f32 = 50.;
/// Asking the CLIs again takes seconds. Until then the last answer is good enough.
const FRESH: Duration = Duration::from_secs(600);
/// A question takes no answer at first, so that a double-click or a click meant for something
/// else on the page does not give one.
const PAUSE: f64 = 0.8;

pub(super) enum Event {
    Saved(Option<Catalogue>),
    /// With the turn of the side when it was asked.
    Installed(u64, Reply<Vec<Plugin>>),
    Catalogue(Reply<Catalogue>),
    Servers(Reply<Vec<Server>>),
    Details(u64, Reply<Details>),
    Changed(String, Change, Reply<(Outcome, Vec<Plugin>)>),
    SignInPage(String),
    SignedIn(Reply<()>),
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
    /// The catalogue with the installed plugins marked in it. Only kept while the page is open.
    plugins: Vec<Plugin>,
    installed: Vec<Plugin>,
    known: bool,
    saved: i64,
    checked: Option<Instant>,
    servers: Vec<Server>,
    asking_servers: bool,
    /// Something changed since the servers were asked for.
    ask_servers_again: bool,
    /// Goes up with every change, so that a list from before it is not taken for a new one.
    turn: u64,
    errors: Vec<String>,
    changing: Option<(String, Change)>,
    /// The other plugins that the last question named.
    named: Vec<String>,
    result: Option<(String, Reply<String>)>,
    accounts: Vec<Account>,
}
impl Side {
    fn index(&self, id: &str) -> Option<usize> {
        self.plugins.iter().position(|plugin| plugin.id == id)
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
                self.plugins[i].state = plugin.state.clone();
                self.plugins[i].folder = plugin.folder.clone();
                if !plugin.version.is_empty() {
                    self.plugins[i].version = plugin.version.clone();
                }
            } else {
                let mut plugin = plugin.clone();
                plugin.loose = true;
                self.plugins.push(plugin);
            }
        }
    }
}

/// One plugin of Claude, of Codex or the same one of both.
pub(super) type Pair = [Option<usize>; 2];

enum Look {
    Loading,
    Ready(Box<Details>),
    Failed(String),
}

struct Question {
    change: Change,
    sides: [bool; 2],
    /// What the marketplace wants to run, and the hash that accepts it.
    command: Option<(String, String)>,
    /// When it came on screen, and whether all of it was.
    shown: Cell<Option<f64>>,
    read: Cell<bool>,
}
impl Question {
    fn new(change: Change, sides: [bool; 2]) -> Self {
        Self {
            change,
            sides,
            command: None,
            shown: Cell::new(None),
            read: Cell::new(false),
        }
    }
}

/// The plugin whose details are shown.
struct Open {
    ids: [Option<String>; 2],
    /// What the details are about. The lists can change while the user reads.
    seen: [Option<Plugin>; 2],
    looks: [Option<Look>; 2],
    /// Which answer each side waits for.
    asked: [u64; 2],
    question: Option<Question>,
    stop: Arc<AtomicBool>,
}
impl Open {
    fn details(&self, p: Provider) -> Option<&Details> {
        match &self.looks[p as usize] {
            Some(Look::Ready(details)) => Some(details),
            _ => None,
        }
    }
    fn loading(&self, p: Provider) -> bool {
        matches!(self.looks[p as usize], Some(Look::Loading))
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

struct SignIn {
    provider: Provider,
    server: Server,
    page: Option<String>,
    stop: Arc<AtomicBool>,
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
    only: Option<Provider>,
    query: String,
    open: Option<Open>,
    sign_in: Option<SignIn>,
    /// Counts the details that were asked for.
    asked: u64,
    /// Each of them holds a copy until its files are gone.
    working: Arc<()>,
    /// The last notice of this page, which a second one joins.
    told: String,
    /// Counts the changes of the lists, so that rows are only sorted when something changed.
    version: u64,
    pairs: [HashMap<usize, (usize, String)>; 2],
    paired: Option<u64>,
    rows: Vec<Pair>,
    listed: Option<(u64, Tab, Option<Provider>, String)>,
}

enum Act {
    Refresh,
    Show(Pair),
    Back,
    Ask(Question),
    Answer,
    Cancel,
    SignIn(Provider, Server),
    StopSignIn,
    Providers,
}

fn mark(ui: &mut Ui, p: Provider) {
    let (icon, ink) = Icon::route(Route::Single(p));
    let (r, _) = ui.allocate_exact_size(vec2(18., 18.), Sense::hover());
    icon.draw(ui.painter(), r.center(), 16., ink);
}

impl View {
    pub(super) fn changing(&self) -> bool {
        self.sides.iter().any(|side| side.changing.is_some())
    }

    pub(super) fn changes(&self, p: Provider) -> bool {
        self.sides[p as usize].changing.is_some()
    }

    /// Before initd quits, let the details clear away the files that they fetched.
    pub(super) fn finish(&mut self) {
        self.open = None;
        let end = Instant::now() + Duration::from_secs(3);
        while Arc::strong_count(&self.working) > 1 && Instant::now() < end {
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// Whether a CLI still works on a list, on details or on a change.
    #[cfg(all(test, unix))]
    pub(super) fn busy(&self) -> bool {
        self.changing()
            || self.sign_in.is_some()
            || self
                .sides
                .iter()
                .any(|side| side.loading || side.asking_servers)
            || self.open.as_ref().is_some_and(|open| {
                let mut looks = open.looks.iter().flatten();
                looks.any(|look| matches!(look, Look::Loading))
            })
    }
    #[cfg(all(test, unix))]
    pub(super) fn working(&self) -> usize {
        Arc::strong_count(&self.working) - 1
    }
    #[cfg(all(test, unix))]
    pub(super) fn waiting_for_page(&self) -> bool {
        self.sign_in.as_ref().is_some_and(|now| now.page.is_none())
    }
    #[cfg(all(test, unix))]
    pub(super) fn search(&mut self, query: &str) {
        self.query = query.into();
    }
    #[cfg(all(test, unix))]
    pub(super) fn browse(&mut self) {
        self.tab = Tab::Browse;
    }
    #[cfg(all(test, unix))]
    pub(super) fn leave(&mut self) {
        self.open = None;
        self.tab = Tab::Installed;
    }
    #[cfg(all(test, unix))]
    pub(super) fn ask_to_install(&mut self) {
        self.open.as_mut().unwrap().question = Some(Question::new(Change::Install, [true; 2]));
    }
    #[cfg(all(test, unix))]
    pub(super) fn count(&self, p: Provider) -> usize {
        self.sides[p as usize].plugins.len()
    }

    /// Give the memory back. The next visit reads the saved lists again.
    pub(super) fn close(&mut self) {
        if !self.sides.iter().any(|side| side.opened) {
            return;
        }
        for side in &mut self.sides {
            side.opened = false;
            side.plugins = vec![];
        }
        self.open = None;
        self.rows = vec![];
        self.pairs = Default::default();
        self.version += 1;
    }

    fn plugins(&self, pair: Pair) -> [Option<&Plugin>; 2] {
        BOTH.map(|p| self.sides[p as usize].plugins.get(pair[p as usize]?))
    }

    /// Find the plugins that both offer, then the rows of this tab, filter and search.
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
        let wanted = (self.version, self.tab, self.only, query);
        if self.listed.as_ref() == Some(&wanted) {
            return;
        }
        let query = &wanted.3;
        let words: Vec<_> = query.split_whitespace().collect();
        let mut rows = vec![];
        for p in BOTH {
            if self.only.is_some_and(|only| only != p) {
                continue;
            }
            let i = p as usize;
            for n in 0..self.sides[i].plugins.len() {
                let mut pair = [None, None];
                pair[i] = Some(n);
                if let Some((other, _)) = self.pairs[i].get(&n) {
                    if self.only.is_none() && p == Provider::Codex {
                        continue; // Already there with Claude.
                    }
                    pair[1 - i] = Some(*other);
                }
                let mut found = self.plugins(pair);
                if self.tab == Tab::Installed {
                    if self.only.is_some() {
                        found[1 - i] = None;
                    }
                    if !found.iter().flatten().any(|plugin| plugin.state.is_some()) {
                        continue;
                    }
                }
                let found: Vec<_> = found.into_iter().flatten().collect();
                if !found
                    .iter()
                    .any(|plugin| words.iter().all(|word| plugin.find.contains(word)))
                {
                    continue;
                }
                let title = title_of(self.plugins(pair)).to_lowercase();
                let rank = if query.is_empty() || title.starts_with(query.as_str()) {
                    0
                } else if title.contains(query.as_str()) {
                    1
                } else {
                    2
                };
                let place = found.iter().map(|plugin| plugin.place).min();
                let builtin = found
                    .iter()
                    .any(|plugin| plugin.state.as_ref().is_some_and(|s| s.builtin));
                let order = match self.tab {
                    Tab::Installed => (rank, builtin, 0, title),
                    Tab::Browse => (rank, builtin, place.unwrap_or_default(), title),
                };
                rows.push((order, pair));
            }
        }
        rows.sort();
        self.rows = rows.into_iter().map(|(_, pair)| pair).collect();
        self.listed = Some(wanted);
    }

    fn why(&self, pair: Pair) -> Option<&str> {
        let (_, why) = self.pairs[0].get(&pair[0]?)?;
        pair[1].map(|_| why.as_str())
    }

    fn states(&self, pair: Pair) -> String {
        let plugins = self.plugins(pair);
        let both = plugins.iter().flatten().count() == 2;
        let mut parts = vec![];
        for (p, plugin) in BOTH.into_iter().zip(plugins) {
            if let Some(state) = plugin.and_then(|plugin| plugin.state.as_ref()) {
                parts.push(match (both, state.enabled) {
                    (false, true) => "On".to_owned(),
                    (false, false) => "Off".to_owned(),
                    (true, true) => format!("{} on", p.name()),
                    (true, false) => format!("{} off", p.name()),
                });
            }
        }
        parts.join(" · ")
    }

    fn row(&self, ui: &mut Ui, pair: Pair) -> bool {
        let c = colors();
        let plugins = self.plugins(pair);
        let name = title_of(plugins);
        let states = self.states(pair);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
        resp.widget_info(|| {
            let both = if self.why(pair).is_some() {
                " · In both"
            } else {
                ""
            };
            let states = if states.is_empty() {
                String::new()
            } else {
                format!(" · {states}")
            };
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                resp.enabled(),
                format!("{name}{both}{states}"),
            )
        });
        choice_background(ui, r, &resp, false, Color32::TRANSPARENT);
        let p = ui.painter();
        let mut x = r.left() + 18.;
        for (provider, plugin) in BOTH.into_iter().zip(plugins) {
            if plugin.is_some() {
                let (icon, ink) = Icon::route(Route::Single(provider));
                icon.draw(p, egui::pos2(x, r.top() + 16.), 15., ink);
                x += 20.;
            }
        }
        let small = FontId::proportional(12.);
        let mut right = r.right() - 12.;
        if !states.is_empty() {
            let text = p.layout_no_wrap(states, small.clone(), c.muted);
            right -= text.size().x;
            p.galley(
                egui::pos2(right, r.top() + 16. - text.size().y / 2.),
                text,
                c.muted,
            );
            right -= 12.;
        }
        if self.why(pair).is_some() {
            let text = p.layout_no_wrap("In both".into(), small.clone(), c.accent);
            right -= text.size().x;
            p.galley(
                egui::pos2(right, r.top() + 16. - text.size().y / 2.),
                text,
                c.accent,
            );
            right -= 12.;
        }
        let left = r.left() + 54.;
        let line = |top: f32, right: f32| {
            Rect::from_min_max(
                egui::pos2(left, r.top() + top),
                egui::pos2(right, r.top() + top + 18.),
            )
        };
        chrome::line(p, line(7., right), name, FontId::new(14., bold()), c.fg);
        let about = plugins
            .into_iter()
            .flatten()
            .map(|plugin| match plugin.about.as_str() {
                "" if plugin.state.as_ref().is_some_and(|s| s.builtin) => "Comes with the CLI",
                "" => plugin.marketplace(),
                about => about,
            })
            .next()
            .unwrap_or_default();
        chrome::line(p, line(26., r.right() - 12.), about, small, c.muted);
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    }

    fn overview(&mut self, ui: &mut Ui, setup: &Setup, act: &mut Option<Act>) {
        ui.horizontal_wrapped(|ui| {
            chrome::segments(
                ui,
                &mut self.tab,
                &[(Tab::Installed, "Installed"), (Tab::Browse, "Browse")],
            );
            chrome::segments(
                ui,
                &mut self.only,
                &[
                    (None, "All"),
                    (Some(Provider::Claude), "Claude"),
                    (Some(Provider::Codex), "Codex"),
                ],
            );
            if self.sides.iter().any(|side| side.loading) {
                dots::named(ui, Sign::Load, "Loading the plugins");
            } else if Icon::Refresh
                .button(ui, 28., false, "Refresh the plugins")
                .clicked()
            {
                *act = Some(Act::Refresh);
            }
        });
        ui.add_space(4.);
        let field = ui.add(
            TextEdit::singleline(&mut self.query)
                .id_salt("search plugins")
                .hint_text("Search plugins")
                .char_limit(200)
                .desired_width(f32::INFINITY),
        );
        art::field_name(&field, "Search plugins");
        ui.add_space(2.);
        ui.label(label("Changes apply to Claude Code and Codex everywhere on this computer, not only in initd. A running chat may need a restart to see them."));
        for p in BOTH {
            if self.only.is_some_and(|only| only != p) {
                continue;
            }
            let i = p as usize;
            let side = &self.sides[i];
            if setup.info[i].fingerprint.is_none() {
                ui.horizontal(|ui| {
                    if setup.checking[i] {
                        dots::show(ui, Sign::Load);
                    }
                    ui.colored_label(
                        colors().warn,
                        if setup.checking[i] {
                            format!("Checking {}…", p.name())
                        } else {
                            format!("{} is not set up.", p.name())
                        },
                    );
                    if !setup.checking[i] && ui.button("Open Providers").clicked() {
                        *act = Some(Act::Providers);
                    }
                });
                continue;
            }
            for error in &side.errors {
                ui.colored_label(colors().warn, format!("{} · {error}", p.name()));
            }
            if side.loading && self.tab == Tab::Browse {
                ui.label(label(match model::local_time(side.saved) {
                    Some(when) if side.saved > 0 => format!(
                        "{} · List from {}. Looking for changes…",
                        p.name(),
                        when.strftime("%d %b %H:%M")
                    ),
                    _ => format!(
                        "{} · Loading the list. The first time can take minutes…",
                        p.name()
                    ),
                }));
            }
        }
        if self.tab == Tab::Installed {
            self.waiting_servers(ui, act);
        }
        ui.add_space(4.);
        self.list();
        if self.rows.is_empty() {
            let loading = self.sides.iter().any(|side| side.loading);
            ui.label(label(if loading {
                "Loading…"
            } else if !self.query.trim().is_empty() {
                "No plugin matches."
            } else {
                "No plugins here."
            }));
            return;
        }
        ui.spacing_mut().item_spacing.y = 2.;
        let mut chosen = None;
        ScrollArea::vertical()
            .id_salt(("plugins", self.tab == Tab::Browse, self.only, &self.query))
            .auto_shrink([false, false])
            .show_rows(ui, ROW, self.rows.len(), |ui, range| {
                for &pair in &self.rows[range] {
                    if self.row(ui, pair) {
                        chosen = Some(pair);
                    }
                }
            });
        if let Some(pair) = chosen {
            *act = Some(Act::Show(pair));
        }
    }

    fn waiting_servers(&self, ui: &mut Ui, act: &mut Option<Act>) {
        let shown = |p: Provider| self.only.is_none_or(|only| only == p);
        let all = || {
            BOTH.into_iter().filter(|p| shown(*p)).flat_map(|p| {
                let servers = self.sides[p as usize].servers.iter();
                servers.map(move |server| (p, server))
            })
        };
        let connectors = all().filter(|(_, server)| server.connector()).count();
        if all().next().is_none() {
            return;
        }
        section(ui, "Sign-in needed");
        ScrollArea::vertical()
            .id_salt("servers to sign in to")
            .max_height(118.)
            .show(ui, |ui| {
                for (p, server) in all().filter(|(_, server)| !server.connector()) {
                    self.server(ui, p, server, act);
                }
                if connectors > 0 {
                    ui.horizontal(|ui| {
                        mark(ui, Provider::Claude);
                        ui.label(model::count(connectors, "connector"));
                        ui.hyperlink_to("Manage on claude.ai", CONNECTORS);
                    });
                }
            });
    }

    fn server(&self, ui: &mut Ui, p: Provider, server: &Server, act: &mut Option<Act>) {
        ui.horizontal(|ui| {
            mark(ui, p);
            ui.label(server.label());
            if let Some(plugin) = &server.plugin
                && plugin != server.label()
            {
                ui.label(label(format!("from {plugin}")));
            }
            let waiting = self
                .sign_in
                .as_ref()
                .is_some_and(|now| now.provider == p && now.server == *server);
            if waiting {
                ui.label(label("Signing in…"));
            } else if ui
                .add_enabled(self.sign_in.is_none(), Button::new("Sign in"))
                .clicked()
            {
                *act = Some(Act::SignIn(p, server.clone()));
            }
        });
    }

    fn signing_in(&self, ui: &mut Ui, ctx: &Context, act: &mut Option<Act>) {
        let Some(now) = &self.sign_in else { return };
        inset().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let host = now
                .page
                .as_deref()
                .and_then(|page| Some(url::Url::parse(page).ok()?.host_str()?.to_owned()));
            match host {
                Some(host) => {
                    ui.label(format!(
                        "Finish signing in to {} at {host} in your browser.",
                        now.server.label()
                    ));
                }
                None => {
                    let text = format!("Asking {} for the sign-in page…", now.provider.name());
                    dots::line(ui, Sign::Load, text);
                }
            }
            ui.horizontal(|ui| {
                if let Some(page) = &now.page
                    && ui.button("Open the page again").clicked()
                {
                    ctx.open_url(egui::OpenUrl::new_tab(page));
                }
                if ui.button("Cancel").clicked() {
                    *act = Some(Act::StopSignIn);
                }
            });
        });
        ui.add_space(6.);
    }

    /// The plugin of the other CLI with the same name, when nothing shows that it is the same.
    fn namesake(&self, pair: Pair) -> Option<(Provider, usize)> {
        let (p, name) = match self.plugins(pair) {
            [Some(plugin), None] => (Provider::Codex, plugin.name()),
            [None, Some(plugin)] => (Provider::Claude, plugin.name()),
            _ => return None,
        };
        let mut others = self.sides[p as usize].plugins.iter();
        let i = others.position(|other| other.name().eq_ignore_ascii_case(name))?;
        Some((p, i))
    }

    fn page(&self, ui: &mut Ui, ctx: &Context, setup: &Setup, act: &mut Option<Act>) {
        let Some(open) = &self.open else { return };
        let pair = BOTH.map(|p| self.sides[p as usize].index(open.ids[p as usize].as_deref()?));
        let plugins = self.plugins(pair);
        if ui.button("← All plugins").clicked() {
            *act = Some(Act::Back);
        }
        if plugins == [None, None] {
            ui.add_space(6.);
            ui.label("This plugin is no longer in the lists.");
            return;
        }
        let ready = BOTH.map(|p| self.ready(p, setup));
        let room = ui.available_height();
        if let Some(question) = &open.question {
            egui::TopBottomPanel::bottom("plugin question")
                .frame(Frame::new().inner_margin(egui::Margin::symmetric(0, 10)))
                .show_separator_line(false)
                .show_inside(ui, |ui| {
                    let (beside, why) = (self.beside(open), self.why(pair));
                    ask(ui, question, plugins, &beside, why, room, ready, act)
                });
        }
        ScrollArea::vertical()
            .id_salt("plugin details")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui| {
                    ui.label(title(title_of(plugins)).size(20.));
                    if self.why(pair).is_some() {
                        ui.colored_label(colors().accent, "In both");
                    }
                });
                let about = open
                    .looks
                    .iter()
                    .flatten()
                    .filter_map(|look| match look {
                        Look::Ready(details) => Some(details.about.as_str()),
                        _ => None,
                    })
                    .chain(plugins.into_iter().flatten().map(|p| p.about.as_str()))
                    .find(|about| !about.is_empty());
                if let Some(about) = about {
                    ui.add(egui::Label::new(about).wrap());
                }
                let new = |plugin: &Plugin| plugin.state.is_none() && plugin.refused.is_empty();
                let both = plugins.iter().all(|plugin| plugin.is_some_and(new));
                if let Some(why) = self.why(pair) {
                    ui.label(label(if both {
                        format!("{why} {COMPARE}")
                    } else {
                        why.to_owned()
                    }));
                }
                if both
                    && open.question.is_none()
                    && ui
                        .add_enabled(
                            ready == [true; 2] && BOTH.iter().all(|p| !open.loading(*p)),
                            primary("Install for both…"),
                        )
                        .clicked()
                {
                    *act = Some(Act::Ask(Question::new(Change::Install, [true; 2])));
                }
                for (p, plugin) in BOTH.into_iter().zip(plugins) {
                    if let Some(plugin) = plugin {
                        ui.add_space(8.);
                        card().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.push_id(p, |ui| self.side(ui, ctx, p, plugin, open, ready, act));
                        });
                    }
                }
                if let Some((p, i)) = self.namesake(pair) {
                    let other = &self.sides[p as usize].plugins[i];
                    ui.add_space(8.);
                    ui.horizontal_wrapped(|ui| {
                        let by = if other.publisher.is_empty() {
                            other.source.describe()
                        } else {
                            other.publisher.clone()
                        };
                        ui.label(label(format!(
                            "{} has a plugin with the same name ({by}). initd can’t tell whether it is the same one.",
                            p.name()
                        )));
                        if ui.button("View").clicked() {
                            let mut pair = [None, None];
                            pair[p as usize] = Some(i);
                            if let Some((other, _)) = self.pairs[p as usize].get(&i) {
                                pair[1 - p as usize] = Some(*other);
                            }
                            *act = Some(Act::Show(pair));
                        }
                    });
                }
            });
    }

    fn ready(&self, p: Provider, setup: &Setup) -> bool {
        let i = p as usize;
        self.sides[i].changing.is_none()
            && self.sides[i].known
            && setup.info[i].fingerprint.is_some()
            && !setup.updating[i]
            && !setup.connections[i].running()
    }

    /// For each side, the other plugins that a yes also installs or turns on, and what is not
    /// known about it.
    fn beside(&self, open: &Open) -> [Beside; 2] {
        BOTH.map(|p| {
            let installed = &self.sides[p as usize].installed;
            let on = |id: &String| {
                let mut installed = installed.iter().filter(|plugin| plugin.id == *id);
                installed.any(|plugin| plugin.state.as_ref().is_some_and(|s| s.enabled))
            };
            let (needs, unknown): (Vec<&String>, _) =
                match (open.details(p), &open.seen[p as usize]) {
                    (Some(details), _) => {
                        let note = Some(details.note.clone()).filter(|note| !note.is_empty());
                        let unknown = note.into_iter().chain(details.gaps.iter().cloned());
                        (details.needs.iter().collect(), unknown.collect())
                    }
                    // The marketplace may still have named some.
                    (None, Some(plugin)) => {
                        let gaps = plugin.along.gaps(plugin.name());
                        let unknown =
                            std::iter::once("What it adds is not known.".into()).chain(gaps);
                        let needs = match plugin.state {
                            None => plugin.along.all().collect(),
                            Some(_) => plugin.along.needs.iter().collect(),
                        };
                        (needs, unknown.collect())
                    }
                    (None, None) => Default::default(),
                };
            Beside {
                needs: needs.into_iter().filter(|id| !on(id)).cloned().collect(),
                unknown,
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn side(
        &self,
        ui: &mut Ui,
        ctx: &Context,
        p: Provider,
        plugin: &Plugin,
        open: &Open,
        ready: [bool; 2],
        act: &mut Option<Act>,
    ) {
        let i = p as usize;
        let side = &self.sides[i];
        ui.spacing_mut().item_spacing.y = 4.;
        let changing = side
            .changing
            .as_ref()
            .filter(|(id, _)| *id == plugin.id)
            .map(|(_, change)| *change);
        ui.horizontal_wrapped(|ui| {
            mark(ui, p);
            ui.label(title(p.name()));
            match (changing, &plugin.state) {
                (Some(change), _) => {
                    dots::show(ui, Sign::Work);
                    ui.label(match change {
                        Change::Install => "Installing…",
                        Change::Remove => "Removing…",
                        Change::TurnOn => "Turning on…",
                        Change::TurnOff => "Turning off…",
                    });
                }
                (None, Some(state)) if state.enabled => {
                    ui.colored_label(colors().good, "Installed · On");
                }
                (None, Some(_)) => {
                    ui.label(label("Installed · Off"));
                }
                (None, None) => {
                    ui.label(label("Not installed"));
                }
            }
        });
        if let Some((id, result)) = &side.result
            && *id == plugin.id
        {
            match result {
                Ok(text) => ui.colored_label(colors().good, text),
                Err(text) => ui.colored_label(colors().warn, text),
            };
            for (name, page) in &side.accounts {
                ui.horizontal(|ui| {
                    ui.label(format!("{name} needs an account."));
                    if ui.button("Sign in").on_hover_text(page).clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(page));
                    }
                });
            }
        }
        let details = open.details(p);
        // Codex names a server only in the details, and Claude the plugin of a server.
        let servers = side.servers.iter().filter(|server| {
            server.plugin.as_deref() == Some(plugin.name())
                || p == Provider::Codex
                    && details.is_some_and(|details| {
                        let mut parts = details.parts.iter();
                        parts.any(|part| {
                            part.kind == "MCP servers" && part.names.contains(&server.name)
                        })
                    })
        });
        if plugin.state.is_some() {
            for server in servers {
                self.server(ui, p, server, act);
            }
        }
        section(ui, "What it adds");
        match &open.looks[i] {
            None => {}
            Some(Look::Loading) => {
                ui.horizontal(|ui| {
                    dots::show(ui, Sign::Load);
                    let source = plugin.source.repository();
                    ui.label(label(match source {
                        Some(source) if p == Provider::Claude && plugin.state.is_none() => {
                            format!("Reading its files from {source}. Nothing runs.")
                        }
                        _ => format!("Asking {}…", p.name()),
                    }));
                });
            }
            Some(Look::Failed(error)) => {
                ui.colored_label(colors().warn, error);
            }
            Some(Look::Ready(details)) => adds(ui, p, details),
        }
        section(ui, "Where it comes from");
        let builtin = plugin.state.as_ref().is_some_and(|state| state.builtin);
        let source = if builtin {
            format!("Comes with {}", p.name())
        } else {
            plugin.source.describe()
        };
        for (name, value) in [
            ("Publisher", plugin.publisher.as_str()),
            ("Source", &source),
            // A title can copy another one, and this name cannot.
            ("Full name", if builtin { "" } else { &plugin.id }),
            ("Version", &plugin.version),
        ] {
            if !value.is_empty() {
                fact(ui, name, value);
            }
        }
        let own = [("Website", plugin.website.clone())];
        let links = match details {
            Some(details) if !details.links.is_empty() => details.links.as_slice(),
            _ if plugin.website.is_empty() => &[],
            _ => &own,
        };
        if !links.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for (name, page) in links {
                    ui.hyperlink_to(*name, page).on_hover_text(page);
                }
            });
        }
        ui.add_space(4.);
        if let Some(fixed) = plugin.state.as_ref().and_then(|state| state.fixed) {
            ui.label(label(fixed));
            return;
        }
        if plugin.state.is_none() && !plugin.refused.is_empty() {
            ui.colored_label(colors().warn, &plugin.refused);
            return;
        }
        if open.question.is_some() || changing.is_some() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let actions: &[(Change, &str)] = match &plugin.state {
                None => &[(Change::Install, "Install…")],
                Some(state) => match (state.enabled, state.builtin) {
                    (true, true) => &[(Change::TurnOff, "Turn off…")],
                    (false, true) => &[(Change::TurnOn, "Turn on…")],
                    (true, false) => &[(Change::TurnOff, "Turn off…"), (Change::Remove, "Remove…")],
                    (false, false) => &[(Change::TurnOn, "Turn on…"), (Change::Remove, "Remove…")],
                },
            };
            for &(change, name) in actions {
                // What it adds comes first, also when that takes a moment.
                let adds = matches!(change, Change::Install | Change::TurnOn);
                let ready = ready[i] && !(adds && open.loading(p));
                if ui.add_enabled(ready, Button::new(name)).clicked() {
                    let mut sides = [false; 2];
                    sides[i] = true;
                    *act = Some(Act::Ask(Question::new(change, sides)));
                }
            }
        });
    }
}

const COMPARE: &str = "Compare the two publishers before you install both.";
const MOVED: &str =
    "The marketplace changed this plugin just now. Look at it again before you install it.";
const CONNECTORS: &str = "https://claude.ai/settings/connectors";

fn title_of(plugins: [Option<&Plugin>; 2]) -> &str {
    let mut all = plugins.into_iter().flatten();
    let named = plugins.iter().flatten().find(|p| !p.title.is_empty());
    named
        .map(|plugin| plugin.title())
        .or_else(|| all.next().map(Plugin::name))
        .unwrap_or_default()
}

fn list_of(ids: &[String]) -> String {
    let verb = if ids.len() == 1 { "is" } else { "are" };
    format!("{} {verb}", ids.join(", "))
}

fn fact(ui: &mut Ui, name: &str, value: &str) {
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(112., 18.), Sense::hover());
        chrome::line(
            ui.painter(),
            r,
            name,
            FontId::proportional(12.),
            colors().muted,
        );
        ui.add(egui::Label::new(RichText::new(value).size(13.)).wrap());
    });
}

fn adds(ui: &mut Ui, p: Provider, details: &Details) {
    if details.note.is_empty() {
        let mut nothing = details.gaps.is_empty();
        for part in details.parts.iter().filter(|part| part.count > 0) {
            nothing = false;
            let mut names = part.names.iter().take(40).cloned().collect::<Vec<_>>();
            if part.count > names.len() {
                names.push(format!("{} more", part.count - names.len()));
            }
            fact(
                ui,
                &format!("{} ({})", part.kind, part.count),
                &names.join(", "),
            );
        }
        if nothing {
            ui.label(label("It names no skills, hooks or servers."));
        }
    } else {
        ui.label(label(&details.note));
    }
    if !details.needs.is_empty() {
        fact(ui, "Other plugins", &details.needs.join(", "));
        ui.label(label("These are installed and turned on along with it."));
    }
    for gap in &details.gaps {
        ui.colored_label(colors().warn, gap);
    }
    if let Some((always, uses)) = &details.cost {
        fact(
            ui,
            "Token cost",
            &format!("{always} in every session, as an estimate"),
        );
        if !uses.is_empty() {
            ui.collapsing("Tokens when a part is used", |ui| {
                for (name, tokens) in uses {
                    ui.label(label(format!("{name} · {tokens}")));
                }
            });
        }
    } else if p == Provider::Codex {
        ui.label(label("Codex does not say how many tokens it uses."));
    }
    if !details.permissions.is_empty() {
        let name = format!("What it runs or may do ({})", details.permissions.len());
        ui.collapsing(name, |ui| {
            for line in details.permissions.iter().take(60) {
                ui.add(egui::Label::new(RichText::new(line).monospace().size(12.)).wrap());
            }
            if details.permissions.len() > 60 {
                ui.label(label(format!("{} more", details.permissions.len() - 60)));
            }
        });
    }
}

#[derive(Default)]
struct Beside {
    needs: Vec<String>,
    unknown: Vec<String>,
}

#[allow(clippy::too_many_arguments)]
fn ask(
    ui: &mut Ui,
    question: &Question,
    plugins: [Option<&Plugin>; 2],
    beside: &[Beside; 2],
    why: Option<&str>,
    room: f32,
    ready: [bool; 2],
    act: &mut Option<Act>,
) {
    let name = title_of(plugins);
    let chosen: Vec<_> = BOTH
        .into_iter()
        .zip(plugins)
        .filter(|(p, _)| question.sides[*p as usize])
        .filter_map(|(p, plugin)| Some((p, plugin?)))
        .collect();
    let place = match chosen[..] {
        [(p, _)] => p.name(),
        _ => "both",
    };
    let runs = question.command.is_some();
    let (heading, text, button) = match question.change {
        _ if runs => (
            format!("Run a command to install {name}?"),
            "The marketplace installs this plugin with the command below. It runs on this computer as you.",
            "Run and install",
        ),
        Change::Install => (
            format!("Install {name} for {place}?"),
            "Its hooks and servers can run code on this computer as you. Only install a plugin from a publisher you trust.",
            if chosen.len() == 2 {
                "Install both"
            } else {
                "Install"
            },
        ),
        Change::Remove => (
            format!("Remove {name} from {place}?"),
            "The files of the plugin and the data it saved are deleted.",
            "Remove",
        ),
        Change::TurnOn => (
            format!("Turn on {name} in {place}?"),
            "Its hooks and servers can run code on this computer again.",
            "Turn on",
        ),
        Change::TurnOff => (
            format!("Turn off {name} in {place}?"),
            "It stays installed, but new chats do not load it.",
            "Turn off",
        ),
    };
    let now = ui.input(|i| i.time);
    let shown = question.shown.get().unwrap_or(now);
    question.shown.set(Some(shown));
    let wait = shown + PAUSE - now;
    if wait > 0. {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(wait));
    }
    inset()
        .stroke(Stroke::new(1_f32, colors().warn))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.strong(heading);
            ui.label(text);
            if let Some(why) = why.filter(|_| chosen.len() == 2) {
                ui.label(format!("{why} {COMPARE}"));
            }
            let facts = ScrollArea::vertical()
                .id_salt(("plugin question", runs))
                .max_height((room * 0.35).clamp(70., 240.))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if let Some((command, _)) = &question.command {
                        ui.add(
                            egui::Label::new(RichText::new(command).monospace().size(12.))
                                .selectable(true)
                                .wrap(),
                        );
                    }
                    for (p, plugin) in &chosen {
                        if question.change == Change::Install && !runs {
                            let by = match plugin.publisher.as_str() {
                                "" => "Publisher not stated",
                                by => by,
                            };
                            let from =
                                format!("{} · {by} · {}", plugin.id, plugin.source.describe());
                            fact(ui, p.name(), &from);
                        }
                        if !matches!(question.change, Change::Install | Change::TurnOn) {
                            continue;
                        }
                        let Beside { needs, unknown } = &beside[*p as usize];
                        if !needs.is_empty() {
                            ui.colored_label(
                                colors().warn,
                                format!(
                                    "This also installs or turns on {}, which can run code too.",
                                    needs.join(", ")
                                ),
                            );
                        }
                        if !runs {
                            for text in unknown {
                                ui.colored_label(colors().warn, text);
                            }
                        }
                    }
                });
            // A long command must not hide its end below the edge.
            let end = facts.state.offset.y + facts.inner_rect.height();
            if end >= facts.content_size.y - 2. {
                question.read.set(true);
            }
            if !question.read.get() {
                ui.colored_label(colors().warn, "Scroll to the end of this to go on.");
            }
            ui.label(label(format!(
                "This also applies outside initd, wherever you use {}.",
                match chosen[..] {
                    [(p, _)] => p.name(),
                    _ => "them",
                }
            )));
            let ready =
                chosen.iter().all(|(p, _)| ready[*p as usize]) && question.read.get() && wait <= 0.;
            let mut yes = |ui: &mut Ui| {
                let button = if question.change == Change::Remove {
                    danger(button)
                } else {
                    primary(button)
                };
                if ui.add_enabled(ready, button).clicked() {
                    *act = Some(Act::Answer);
                }
            };
            let mut no = false;
            ui.horizontal(|ui| {
                if runs {
                    // This comes right after the first yes, so its own is somewhere else.
                    no = ui.button("Cancel").clicked();
                    let right = egui::Layout::right_to_left(egui::Align::Center);
                    ui.with_layout(right, yes);
                } else {
                    yes(ui);
                    no = ui.button("Cancel").clicked();
                }
            });
            if no {
                *act = Some(Act::Cancel);
            }
        });
}

impl App {
    pub(super) fn plugins_page(&mut self, ui: &mut Ui, ctx: &Context) {
        for p in BOTH {
            self.load_plugins(p, false, ctx);
        }
        let mut act = None;
        self.plugins.signing_in(ui, ctx, &mut act);
        if self.plugins.open.is_some() {
            self.plugins.list();
            self.plugins.page(ui, ctx, &self.setup, &mut act);
        } else {
            self.plugins.overview(ui, &self.setup, &mut act);
        }
        match act {
            None => {}
            Some(Act::Refresh) => {
                for p in BOTH {
                    self.load_plugins(p, true, ctx);
                }
            }
            Some(Act::Show(pair)) => self.show_plugin(pair, ctx),
            Some(Act::Back) => self.plugins.open = None,
            Some(Act::Ask(question)) => {
                if let Some(open) = &mut self.plugins.open {
                    open.question = Some(question);
                }
            }
            Some(Act::Cancel) => {
                if let Some(open) = &mut self.plugins.open {
                    open.question = None;
                }
            }
            Some(Act::Answer) => self.change_plugin(ctx),
            Some(Act::SignIn(p, server)) => self.sign_in_to(p, server, ctx),
            Some(Act::StopSignIn) => self.plugins.sign_in = None,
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

    /// Show the saved list at once, then what is installed, then the new list.
    pub(super) fn load_plugins(&mut self, p: Provider, again: bool, ctx: &Context) {
        let info = &self.setup.info[p as usize];
        let side = &mut self.plugins.sides[p as usize];
        if side.loading || info.fingerprint.is_none() || side.opened && !again {
            return;
        }
        let fresh = side.checked.is_some_and(|at| at.elapsed() < FRESH) && !again;
        let empty = side.plugins.is_empty();
        side.opened = true;
        side.loading = true;
        side.errors.clear();
        // Something to show before the first answer.
        side.mark();
        self.plugins.version += 1;
        let dir = self.store.dir.clone();
        let (tx, info, repaint) = (self.tx.clone(), info.clone(), ctx.clone());
        let turn = side.turn;
        thread::spawn(move || {
            let send = |event| {
                let _ = tx.send(Message::Plugins(p, event));
                repaint.request_repaint();
            };
            let saved = empty.then(|| crate::plugins::saved(&dir, p)).flatten();
            let known = fresh && saved.is_some();
            send(Event::Saved(saved));
            send(Event::Installed(
                turn,
                crate::plugins::installed(p, &info).map_err(|e| told(&e)),
            ));
            send(Event::Catalogue(if known {
                Err(String::new())
            } else {
                crate::plugins::catalogue(p, &info, &dir).map_err(|e| told(&e))
            }));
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

    pub(super) fn show_plugin(&mut self, pair: Pair, ctx: &Context) {
        let plugins = self.plugins.plugins(pair).map(Option::<&Plugin>::cloned);
        self.plugins.open = Some(Open {
            ids: plugins.each_ref().map(|p| Some(p.as_ref()?.id.clone())),
            seen: plugins,
            looks: [None, None],
            asked: [0; 2],
            question: None,
            stop: Default::default(),
        });
        for p in BOTH {
            self.look_at(p, ctx);
        }
    }

    /// Read what the open plugin adds, from what the lists say about it now.
    fn look_at(&mut self, p: Provider, ctx: &Context) {
        let i = p as usize;
        let side = &self.plugins.sides[i];
        let Some(open) = &mut self.plugins.open else {
            return;
        };
        let id = open.ids[i].as_deref();
        let Some(plugin) = id.and_then(|id| Some(side.plugins[side.index(id)?].clone())) else {
            return;
        };
        self.plugins.asked += 1;
        let asked = self.plugins.asked;
        open.asked[i] = asked;
        open.looks[i] = Some(Look::Loading);
        open.seen[i] = Some(plugin.clone());
        // An answer to what was there before is not an answer to this. A question about the other
        // side stays.
        if open
            .question
            .as_ref()
            .is_some_and(|question| question.sides[i])
        {
            open.question = None;
        }
        let (stop, working) = (open.stop.clone(), self.plugins.working.clone());
        self.plugin_work(ctx, p, move |info| {
            let result = crate::plugins::details(p, info, &plugin, &stop);
            drop(working);
            Event::Details(asked, result.map_err(|e| told(&e)))
        });
    }

    /// Read the details again if the lists now say something else about the open plugin.
    fn look_again(&mut self, p: Provider, ctx: &Context) {
        let i = p as usize;
        let side = &mut self.plugins.sides[i];
        let Some(open) = &self.plugins.open else {
            return;
        };
        let now = open.ids[i].as_deref().and_then(|id| side.index(id));
        let (Some(now), Some(seen)) = (now, &open.seen[i]) else {
            return;
        };
        let now = &side.plugins[now];
        let offered = |plugin: &Plugin| {
            let version = plugin.version.clone();
            let (source, remote) = (plugin.source.clone(), plugin.remote.clone());
            (source, remote, plugin.along.clone(), version)
        };
        let moved = now.state.is_none() && seen.state.is_none() && offered(now) != offered(seen);
        if moved {
            side.result = Some((now.id.clone(), Err(MOVED.into())));
        }
        if moved || now.state.is_some() != seen.state.is_some() || now.remote != seen.remote {
            self.look_at(p, ctx);
        }
    }

    pub(super) fn change_plugin(&mut self, ctx: &Context) {
        let Some(open) = &mut self.plugins.open else {
            return;
        };
        let Some(question) = open.question.take() else {
            return;
        };
        let ids = open.ids.clone();
        let reviews = BOTH.map(|p| {
            let details = open.details(p);
            Some(Review {
                plugin: open.seen[p as usize].clone()?,
                needs: details.map_or(vec![], |details| details.needs.clone()),
                marks: details.map_or(vec![], |details| details.marks.clone()),
            })
        });
        for p in BOTH {
            let i = p as usize;
            if !question.sides[i] || !self.plugins.ready(p, &self.setup) {
                continue;
            }
            let side = &mut self.plugins.sides[i];
            let (Some(_), Some(review)) = (&ids[i], reviews[i].clone()) else {
                continue;
            };
            let change = question.change;
            side.changing = Some((review.plugin.id.clone(), change));
            // As the question named them, also when the details were not known.
            let along = &review.plugin.along;
            side.named = match change {
                Change::Install => along.all().cloned().collect(),
                _ => along.needs.clone(),
            };
            side.named.extend(review.needs.iter().cloned());
            side.turn += 1;
            side.result = None;
            side.accounts.clear();
            let accept = question.command.as_ref().map(|(_, hash)| hash.clone());
            self.plugin_work(ctx, p, move |info| {
                let result = crate::plugins::change(p, info, &review, change, accept.as_deref());
                Event::Changed(review.plugin.id, change, result.map_err(|e| told(&e)))
            });
        }
    }

    fn sign_in_to(&mut self, p: Provider, server: Server, ctx: &Context) {
        if self.plugins.sign_in.is_some() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let name = server.name.clone();
        self.plugins.sign_in = Some(SignIn {
            provider: p,
            server,
            page: None,
            stop: stop.clone(),
        });
        let (tx, repaint) = (self.tx.clone(), ctx.clone());
        self.plugin_work(ctx, p, move |info| {
            let result = crate::plugins::sign_in(p, info, &name, &stop, |page| {
                if !stop.load(Ordering::Acquire) {
                    let _ = tx.send(Message::Plugins(p, Event::SignInPage(page)));
                    repaint.request_repaint();
                }
            });
            Event::SignedIn(if stop.load(Ordering::Acquire) {
                Err(String::new())
            } else {
                result.map_err(|e| told(&e))
            })
        });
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
            Event::Catalogue(result) => {
                side.loading = false;
                match result {
                    Ok(list) => {
                        side.checked = Some(Instant::now());
                        side.saved = list.saved;
                        if side.opened {
                            side.plugins = list.plugins;
                            side.mark();
                        }
                    }
                    Err(error) => fail(side, error),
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
                self.plugins.version += 1;
                return;
            }
            Event::Details(asked, result) => {
                if let Some(open) = &mut view.open
                    && open.asked[p as usize] == asked
                {
                    open.looks[p as usize] = Some(match result {
                        Ok(details) => Look::Ready(details.into()),
                        Err(error) => Look::Failed(error),
                    });
                }
                return;
            }
            Event::Changed(id, change, result) => {
                side.changing = None;
                side.turn += 1;
                let mut moved = false;
                let name = side
                    .index(&id)
                    .map_or(id.as_str(), |i| side.plugins[i].title())
                    .to_owned();
                let result = match result {
                    Ok((outcome, plugins)) => {
                        side.installed = plugins;
                        if side.opened {
                            side.mark();
                        }
                        match outcome {
                            Outcome::Moved(plugin) => {
                                moved = true;
                                if let Some(i) = side.index(&id) {
                                    side.plugins[i] = *plugin;
                                    side.mark();
                                }
                                Err(MOVED.to_owned())
                            }
                            Outcome::Done { note, apps, also } => {
                                side.accounts = apps;
                                let done = match change {
                                    Change::Install => "Installed.",
                                    Change::Remove => "Removed.",
                                    Change::TurnOn => "Turned on.",
                                    Change::TurnOff => "Turned off.",
                                };
                                let mut text = if note.is_empty() {
                                    format!("{done} New chats use this.")
                                } else {
                                    format!("{done} {note}")
                                };
                                if !also.is_empty() {
                                    text += &format!(" {} also on now.", list_of(&also));
                                }
                                let mut new = also;
                                new.retain(|id| !side.named.contains(id));
                                if new.is_empty() {
                                    Ok(text)
                                } else {
                                    // Not a failure, but nobody said yes to these.
                                    Err(format!(
                                        "{text} The question did not name {}. Check what it does, or turn it off.",
                                        new.join(", ")
                                    ))
                                }
                            }
                            Outcome::Command { command, hash } => match &mut view.open {
                                Some(open)
                                    if open.ids[p as usize].as_ref() == Some(&id)
                                        && open.question.is_none() =>
                                {
                                    let mut sides = [false; 2];
                                    sides[p as usize] = true;
                                    open.question = Some(Question {
                                        command: Some((command, hash)),
                                        ..Question::new(change, sides)
                                    });
                                    view.version += 1;
                                    return;
                                }
                                _ => Err("Not installed. The marketplace wants to run a command first. Install it again to see it.".to_owned()),
                            },
                        }
                    }
                    Err(error) => Err(error),
                };
                if !shown {
                    let (Ok(text) | Err(text)) = &result;
                    let text = format!("{name} · {} · {text}", p.name());
                    // Both CLIs can finish while the page is closed.
                    self.notice = if !view.told.is_empty() && self.notice == view.told {
                        format!("{}\n{text}", view.told)
                    } else {
                        text
                    };
                    view.told = self.notice.clone();
                }
                let failed = result.is_err();
                side.result = Some((id, result));
                view.version += 1;
                if moved {
                    self.look_at(p, ctx);
                } else {
                    self.look_again(p, ctx);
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
            Event::SignInPage(page) => {
                if let Some(now) = &mut view.sign_in {
                    ctx.open_url(egui::OpenUrl::new_tab(&page));
                    now.page = Some(page);
                }
                return;
            }
            Event::SignedIn(result) => {
                if result == Err(String::new()) {
                    return; // Cancelled, and another one may be on its way.
                }
                let name = view.sign_in.take().map(|now| now.server.label().to_owned());
                let name = name.unwrap_or_default();
                match result {
                    Ok(()) => {
                        side.servers.retain(|server| server.label() != name);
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

    /// The page keeps its heading and search in place, so it scrolls by itself.
    pub(super) fn plugins_body(&mut self, ui: &mut Ui, ctx: &Context, area: Rect) {
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            ui.spacing_mut().item_spacing.x = 10.;
            self.plugins_page(ui, ctx);
        });
    }
}
