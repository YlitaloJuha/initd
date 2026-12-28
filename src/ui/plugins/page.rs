//! Provider sections, filtering and actions on the Plugins page.
mod details;
mod line;
use super::*;
use egui::{Align, FontId, Layout, Rect, Response, Sense, UiBuilder, vec2};
use line::{controls, draw, fold};
use rows::{ROW, ago, boxed, contents, first, from_key, within};

/// Rows at first, and then with each click.
const FIRST: usize = 10;
const STEP: usize = 40;
pub(super) const OUTSIDE: &str = "Also applies outside initd.";
const CONNECTORS: &str = "https://claude.ai/settings/connectors";
/// An answer of the marketplaces that is older says little about today.
const DAY: i64 = 86400;
/// More of them than this fold into one line.
const FEW: usize = 3;

struct Line<'a> {
    name: &'a str,
    about: &'a str,
    /// All of it for a screen reader.
    said: String,
    dot: Option<Color32>,
    place: Provider,
    first: bool,
}

/// What stands on the right of a row.
#[derive(Default)]
struct Right<'a> {
    status: &'a str,
    warn: bool,
    button: Option<(String, bool)>,
    /// What is being done to it now.
    change: Option<Change>,
    /// Whether it is on, and whether that can be changed.
    switch: Option<(bool, bool)>,
}

#[derive(PartialEq)]
enum Hit {
    Row,
    Button,
    Switch,
}

impl View {
    pub(super) fn page(&mut self, ui: &mut Ui, setup: &Setup, act: &mut Option<Act>) {
        ui.spacing_mut().item_spacing = vec2(8., 6.);
        self.toolbar(ui, act);
        self.signing_in(ui, act);
        self.list();
        self.foot(ui, setup, None, act);
        let mut more = self.more;
        let mut folds = (self.builtin, self.connectors);
        ScrollArea::vertical()
            .id_salt(("plugins", self.tab == Tab::Browse, &self.query))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                for p in BOTH {
                    ui.push_id(p, |ui| {
                        let more = &mut more[p as usize];
                        self.section(ui, setup, p, more, &mut folds, act);
                    });
                }
            });
        self.more = more;
        (self.builtin, self.connectors) = folds;
    }

    /// The question when there is one, and where a change counts. `open` is the page that this is
    /// on, and without a picture the list below it is drawn as well.
    fn foot(&self, ui: &mut Ui, setup: &Setup, open: Option<&Open>, act: &mut Option<Act>) {
        let room = ui.available_height();
        egui::TopBottomPanel::bottom(ui.id().with(("plugins foot", open.is_some())))
            .frame(Frame::new().inner_margin(egui::Margin {
                top: 10,
                ..Default::default()
            }))
            .show_separator_line(false)
            .show_inside(ui, |ui| {
                if self.question.is_some() && open.is_some() == self.open.is_some() {
                    self.ask(ui, setup, room, act);
                    return;
                }
                ui.horizontal(|ui| {
                    ui.label(label(OUTSIDE));
                    if let Some(open) = open {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            self.removal(ui, setup, open, act);
                        });
                    }
                });
            });
    }

    fn toolbar(&mut self, ui: &mut Ui, act: &mut Option<Act>) {
        ui.horizontal(|ui| {
            chrome::segments(
                ui,
                &mut self.tab,
                &[(Tab::Installed, "Installed"), (Tab::Browse, "Browse")],
            );
            let field = ui.add(
                TextEdit::singleline(&mut self.query)
                    .id_salt("search plugins")
                    .hint_text("Search")
                    .char_limit(200)
                    .min_size(vec2(0., 28.))
                    .vertical_align(Align::Center)
                    .margin(vec2(10., 2.))
                    .desired_width(ui.available_width() - 44.),
            );
            art::field_name(&field, "Search plugins");
            if self.sides.iter().any(|side| side.loading) {
                let (r, _) = ui.allocate_exact_size(vec2(28., 28.), Sense::hover());
                let at = Rect::from_center_size(r.center(), egui::Vec2::splat(dots::SIZE));
                dots::named(&mut within(ui, at), Sign::Load, "Loading the plugins");
            } else {
                let button = Icon::Refresh.button(ui, 28., false, "Check for updates");
                if button.tip(self.checked()).clicked() {
                    *act = Some(Act::Refresh);
                }
            }
        });
    }

    /// When the marketplaces of each CLI were asked.
    fn checked(&self) -> String {
        let now = jiff::Timestamp::now().as_second();
        let times = BOTH.map(|p| match self.sides[p as usize].checked {
            0 => format!("{} · Not checked yet", p.name()),
            at => format!("{} · Checked {}", p.name(), ago(now - at)),
        });
        times.join("\n")
    }

    fn signing_in(&self, ui: &mut Ui, act: &mut Option<Act>) {
        let Some(now) = &self.sign_in else { return };
        inset().inner_margin(8).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let host = now
                .page
                .as_deref()
                .and_then(|page| Some(url::Url::parse(page).ok()?.host_str()?.to_owned()));
            ui.horizontal_wrapped(|ui| {
                if host.is_none() {
                    dots::show(ui, Sign::Load);
                }
                ui.label(match host {
                    Some(host) => format!(
                        "Sign in to {} at {host} in your browser.",
                        now.server.label()
                    ),
                    None => format!("Asking {} for the sign-in page…", now.provider.name()),
                });
                if let Some(page) = &now.page
                    && ui.button("Open again").clicked()
                {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(page));
                }
                if ui.button("Cancel").clicked() {
                    *act = Some(Act::StopSignIn);
                }
            });
        });
    }

    /// The words behind the name of a CLI, if there is something to say.
    fn summary(&self, p: Provider) -> String {
        let side = &self.sides[p as usize];
        if self.tab == Tab::Browse {
            return match side.loading && side.plugins.iter().all(|plugin| plugin.loose) {
                true => "Loading. The first time can take minutes.".into(),
                false => String::new(),
            };
        }
        if !side.known && side.loading {
            return "Loading…".into();
        }
        match side.updates().count() {
            0 => {}
            n => return model::count(n, "update"),
        }
        if side.comparing {
            return "Checking…".into();
        }
        // Only when all of them were compared with a list that was asked for. Codex does not say.
        let own = side.plugins.iter().filter(|plugin| plugin.state.is_some());
        let mut own = own
            .filter(|plugin| !builtin(plugin) && !plugin.live)
            .peekable();
        let current = |plugin: &Plugin| side.offer(plugin).is_some_and(|offer| offer.new.is_none());
        if side.checked == 0 || p == Provider::Codex || own.peek().is_none() || !own.all(current) {
            return String::new();
        }
        let since = jiff::Timestamp::now().as_second() - side.checked;
        // There can be something new since then.
        if side.refused || since > DAY {
            format!("Checked {}", ago(since))
        } else {
            "Up to date".into()
        }
    }

    fn section(
        &self,
        ui: &mut Ui,
        setup: &Setup,
        p: Provider,
        more: &mut usize,
        folds: &mut (bool, bool),
        act: &mut Option<Act>,
    ) {
        let i = p as usize;
        let side = &self.sides[i];
        let c = colors();
        ui.add_space(8.);
        let there = setup.info[i].fingerprint.is_some();
        ui.horizontal(|ui| {
            ui.set_height(26.);
            mark(ui, p);
            ui.label(title(p.name()));
            let update = there && self.tab == Tab::Installed && side.updates().nth(1).is_some();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if update {
                    let ready = self.ready(p, setup) && self.question.is_none();
                    let button = ui.add_enabled(ready, Button::new("Update all…"));
                    art::field_name(&button, &format!("Update all plugins in {}…", p.name()));
                    if button.clicked() {
                        let all: Vec<_> = side.updates().collect();
                        *act = Some(ask(ui, &button, Question::update(p, side, &all)));
                    }
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let text = if there {
                        label(self.summary(p))
                    } else if setup.checking[i] {
                        dots::show(ui, Sign::Load);
                        label("Checking…")
                    } else {
                        label("Not set up").color(c.warn)
                    };
                    ui.add(egui::Label::new(text).truncate());
                    if !there && !setup.checking[i] && ui.button("Open Providers").clicked() {
                        *act = Some(Act::Providers);
                    }
                });
            });
        });
        if !there {
            return;
        }
        for error in &side.errors {
            ui.colored_label(c.warn, error);
            ui.add_space(4.);
        }
        self.results(ui, p, act);
        boxed(ui, |ui| self.rows(ui, setup, p, more, folds, act));
        ui.add_space(6.);
    }

    fn results(&self, ui: &mut Ui, p: Provider, act: &mut Option<Act>) {
        let side = &self.sides[p as usize];
        if side.results.is_empty() && side.accounts.is_empty() {
            return;
        }
        let c = colors();
        ui.horizontal_top(|ui| {
            let width = ui.available_width() - 32.;
            ui.vertical(|ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 2.;
                for (title, result) in &side.results {
                    let (ink, text) = match result {
                        Ok(text) => (c.good, text),
                        Err(text) => (c.warn, text),
                    };
                    ui.colored_label(ink, format!("{title} · {text}"));
                }
                for (name, page) in &side.accounts {
                    ui.horizontal(|ui| {
                        ui.colored_label(c.warn, format!("{name} · Sign-in needed"));
                        if ui.button("Sign in").on_hover_text(page).clicked() {
                            ui.ctx().open_url(egui::OpenUrl::new_tab(page));
                        }
                    });
                }
            });
            if Icon::Close
                .button(ui, 20., false, "Hide this message")
                .clicked()
            {
                *act = Some(Act::Forget(p));
            }
        });
        ui.add_space(6.);
    }

    fn rows(
        &self,
        ui: &mut Ui,
        setup: &Setup,
        p: Provider,
        more: &mut usize,
        folds: &mut (bool, bool),
        act: &mut Option<Act>,
    ) {
        let i = p as usize;
        let side = &self.sides[i];
        let searching = !self.query.trim().is_empty();
        // list() sorts built-ins last. Borrow the cached ranges, even for
        // a catalogue with thousands of entries and only ten on screen.
        let rows = &self.rows[i];
        let split = rows.partition_point(|&row| !builtin(&side.plugins[row]));
        let (own, folded) = rows.split_at(split);
        let room = if self.tab == Tab::Browse {
            FIRST + *more
        } else {
            usize::MAX
        };
        for &row in own.iter().take(room) {
            self.plugin(ui, setup, p, row, act);
        }
        if own.len() > room && fold(ui, "Show more", None) {
            *more += STEP;
        }
        let mut empty = own.is_empty();
        if self.tab == Tab::Installed {
            let words = self.query.trim().to_lowercase();
            let alone = side
                .alone()
                .filter(|server| server.name.to_lowercase().contains(&words));
            let (connectors, servers): (Vec<_>, Vec<_>) =
                alone.partition(|server| server.connector());
            empty &= connectors.is_empty() && servers.is_empty();
            for server in servers {
                self.server(ui, p, server, act);
            }
            let few = connectors.len() <= FEW || searching;
            if !few {
                let text = format!(
                    "{} need sign-in",
                    model::count(connectors.len(), "connector")
                );
                if fold(ui, &text, Some(folds.1)) {
                    folds.1 = !folds.1;
                }
            }
            if few || folds.1 {
                for server in connectors {
                    self.server(ui, p, server, act);
                }
            }
            if !folded.is_empty() {
                empty = false;
                if !searching && fold(ui, &format!("{} built in", folded.len()), Some(folds.0)) {
                    folds.0 = !folds.0;
                }
                if folds.0 || searching {
                    for &row in folded {
                        self.plugin(ui, setup, p, row, act);
                    }
                }
            }
        }
        if empty {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
            let mut line = ui.new_child(
                UiBuilder::new()
                    .max_rect(r.shrink2(vec2(12., 0.)))
                    .layout(Layout::left_to_right(Align::Center)),
            );
            line.label(label(if side.loading {
                "Loading…"
            } else if searching {
                "No match"
            } else {
                "None"
            }));
        }
    }

    fn plugin(&self, ui: &mut Ui, setup: &Setup, p: Provider, row: usize, act: &mut Option<Act>) {
        let side = &self.sides[p as usize];
        let plugin = &side.plugins[row];
        let name = plugin.title();
        let browse = self.tab == Tab::Browse;
        let ready = self.ready(p, setup) && self.question.is_none();
        let mut right = self.right(p, plugin);
        if browse && plugin.state.is_some() {
            right = Right {
                status: "Installed",
                ..Default::default()
            };
        }
        let mut said = vec![name.to_owned(), p.name().to_owned()];
        if let (Some(state), false) = (&plugin.state, browse) {
            said.push(if state.enabled { "On" } else { "Off" }.into());
        }
        if !right.status.is_empty() && right.status != "Off" {
            said.push(right.status.into());
        }
        if side.update(plugin).is_some() {
            said.push("Update available".into());
        }
        let line = Line {
            name,
            about: &plugin.about,
            said: said.join(" · "),
            dot: plugin.state.as_ref().filter(|_| !browse).map(|state| {
                let c = colors();
                if !state.enabled {
                    c.faint
                } else if right.warn {
                    c.warn
                } else {
                    c.good
                }
            }),
            place: p,
            first: first(ui),
        };
        let hit = ui.push_id(&plugin.id, |ui| {
            let mut menu = |ui: &mut Ui, back: &Response| self.menu(ui, p, row, ready, back, act);
            draw(ui, &line, &right, ready, Some(&mut menu))
        });
        if let Some(hit) = hit.inner {
            self.hit(ui, setup, p, row, hit, act);
        }
    }

    /// What a plugin needs from the user, for its row and for its page.
    fn right(&self, p: Provider, plugin: &Plugin) -> Right<'_> {
        let side = &self.sides[p as usize];
        let mut right = Right {
            change: side.change_of(&plugin.id),
            ..Default::default()
        };
        let Some(state) = &plugin.state else {
            if plugin.refused.is_empty() {
                right.button = Some(("Install…".into(), false));
            } else {
                right.status = "Not available";
            }
            return right;
        };
        right.switch = Some((state.enabled, state.fixed.is_none()));
        let update = side.update(plugin);
        if let Some(offer) = update {
            right.button = Some((
                match &offer.new {
                    Some(New::Version(to)) => format!("Update to {}…", model::short(to, 16)),
                    _ => "Update…".into(),
                },
                true,
            ));
        }
        if !state.enabled {
            right.status = "Off";
        } else if let Some(server) = side.waiting(plugin) {
            if self.signing_in_to(p, server) {
                right.status = "Signing in…";
                return right;
            }
            (right.status, right.warn) = ("Sign-in needed", true);
            if update.is_none() && self.sign_in.is_none() {
                right.button = Some(("Sign in".into(), false));
            }
        }
        right
    }

    fn hit(
        &self,
        ui: &Ui,
        setup: &Setup,
        p: Provider,
        row: usize,
        (hit, resp): (Hit, Response),
        act: &mut Option<Act>,
    ) {
        let side = &self.sides[p as usize];
        let plugin = &side.plugins[row];
        let question = match (hit, &plugin.state) {
            (Hit::Row, _) => {
                *act = Some(Act::Open(p, row, from_key(ui, &resp)));
                return;
            }
            (Hit::Button, None) => {
                let mut question = Question::one(Change::Install, p, plugin);
                question.other = self
                    .pair(p, row)
                    .filter(|(other, _)| other.state.is_none() && other.refused.is_empty())
                    .filter(|_| self.ready(BOTH[1 - p as usize], setup))
                    .map(|(other, why)| (other.id.clone(), why.to_owned()));
                question
            }
            (Hit::Button, Some(_)) => {
                if side.update(plugin).is_none() {
                    if let (Some(server), None) = (side.waiting(plugin), &self.sign_in) {
                        *act = Some(Act::SignIn(p, server.clone()));
                    }
                    return;
                }
                Question::update(p, side, &[plugin])
            }
            (Hit::Switch, state) => {
                let on = state.as_ref().is_some_and(|state| state.enabled);
                let change = if on { Change::TurnOff } else { Change::TurnOn };
                Question::one(change, p, plugin)
            }
        };
        *act = Some(ask(ui, &resp, question));
    }

    fn menu(
        &self,
        ui: &mut Ui,
        p: Provider,
        row: usize,
        ready: bool,
        back: &Response,
        act: &mut Option<Act>,
    ) {
        let side = &self.sides[p as usize];
        let plugin = &side.plugins[row];
        ui.set_width(200.);
        ui.spacing_mut().item_spacing.y = 0.;
        if chrome::menu_row(ui, Icon::Info, "Show details", None, false).clicked() {
            *act = Some(Act::Open(p, row, from_key(ui, back)));
        }
        let unknown = side
            .offer(plugin)
            .is_some_and(|offer| offer.new == Some(New::Unknown));
        if unknown
            && ready
            && chrome::menu_row(ui, Icon::Refresh, "Check for update…", None, false).clicked()
        {
            *act = Some(ask(ui, back, Question::update(p, side, &[plugin])));
        }
        if !plugin.website.is_empty()
            && chrome::menu_row(ui, Icon::Globe, "Open website", None, false)
                .on_hover_text(&plugin.website)
                .clicked()
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(&plugin.website));
        }
        if removable(plugin) && ready {
            chrome::menu_separator(ui);
            if chrome::menu_row(ui, Icon::Close, "Remove…", None, false).clicked() {
                *act = Some(ask(ui, back, Question::one(Change::Remove, p, plugin)));
            }
        }
    }

    fn signing_in_to(&self, p: Provider, server: &Server) -> bool {
        self.sign_in
            .as_ref()
            .is_some_and(|now| now.provider == p && now.server == *server)
    }

    /// A server or connector that belongs to no plugin in the list.
    fn server(&self, ui: &mut Ui, p: Provider, server: &Server, act: &mut Option<Act>) {
        let name = server.label().trim_start_matches("claude.ai ");
        let connector = server.connector();
        let waiting = self.signing_in_to(p, server);
        let right = Right {
            status: if waiting {
                "Signing in…"
            } else {
                "Sign-in needed"
            },
            warn: !waiting,
            button: (!waiting).then(|| {
                let text = if connector { "Manage" } else { "Sign in" };
                (text.into(), false)
            }),
            ..Default::default()
        };
        let line = Line {
            name,
            about: if connector {
                "Claude connector"
            } else {
                "MCP server"
            },
            said: format!("{name} · {} · {}", p.name(), right.status),
            dot: Some(colors().warn),
            place: p,
            first: first(ui),
        };
        let hit = ui
            .push_id(("server", &server.name), |ui| {
                draw(ui, &line, &right, self.sign_in.is_none(), None)
            })
            .inner;
        if hit.is_some_and(|(hit, _)| hit == Hit::Button) {
            if connector {
                ui.ctx().open_url(egui::OpenUrl::new_tab(CONNECTORS));
            } else {
                *act = Some(Act::SignIn(p, server.clone()));
            }
        }
    }
}

pub(super) fn by(plugin: &Plugin) -> &str {
    match plugin.publisher.as_str() {
        "" => "Not stated",
        by => by,
    }
}

fn removable(plugin: &Plugin) -> bool {
    let state = plugin.state.as_ref();
    state.is_some_and(|state| !state.builtin && state.fixed.is_none())
}

fn ask(ui: &Ui, resp: &Response, mut question: Question) -> Act {
    question.back = from_key(ui, resp);
    Act::Ask(question)
}

/// `Skills` counts as `skills`, and `MCP servers` as `servers`.
fn kind(kind: &str, count: usize) -> String {
    let kind = kind.trim_start_matches("MCP ").to_lowercase();
    match count {
        1 => kind.strip_suffix('s').unwrap_or(&kind).to_owned(),
        _ => kind,
    }
}

/// Such as `2 skills, 1 hook, 1 server`.
pub(super) fn adds(details: &Details) -> String {
    let parts = details.parts.iter().filter(|part| part.count > 0);
    let parts: Vec<_> = parts
        .map(|part| format!("{} {}", part.count, kind(&part.kind, part.count)))
        .collect();
    if parts.is_empty() {
        "Nothing listed".into()
    } else {
        parts.join(", ")
    }
}
