//! What the Plugins page shows: a toolbar, a section for each CLI and one line for each plugin.
use super::*;
use egui::{Align, FontId, Layout, Rect, Response, Sense, UiBuilder, vec2};

const ROW: f32 = 32.;
/// Rows at first, with both CLIs on the page and with one, and then with each click.
const FIRST: [usize; 2] = [10, 40];
const STEP: usize = 40;
const CONNECTORS: &str = "https://claude.ai/settings/connectors";
/// More of them than this fold into one line.
const FEW: usize = 3;

/// What stands on the right of a row.
#[derive(Default)]
struct Right<'a> {
    status: &'a str,
    warn: bool,
    button: Option<(String, bool)>,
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
    pub(super) fn page(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        setup: &Setup,
        act: &mut Option<Act>,
    ) {
        ui.spacing_mut().item_spacing = vec2(8., 6.);
        self.toolbar(ui, act);
        self.signing_in(ui, ctx, act);
        self.list();
        let room = ui.available_height();
        egui::TopBottomPanel::bottom("plugins foot")
            .frame(Frame::new().inner_margin(egui::Margin {
                top: 10,
                ..Default::default()
            }))
            .show_separator_line(false)
            .show_inside(ui, |ui| {
                self.ask(ui, setup, room, act);
                let text = "Changes also apply to Claude Code and Codex outside initd. Running chats see them after a restart.";
                ui.add(egui::Label::new(label(text)).wrap());
            });
        let mut more = self.more;
        let mut folds = (self.builtin, self.connectors);
        ScrollArea::vertical()
            .id_salt(("plugins", self.tab == Tab::Browse, self.only, &self.query))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                for p in BOTH {
                    if self.only.is_none_or(|only| only == p) {
                        ui.push_id(p, |ui| {
                            let more = &mut more[p as usize];
                            self.section(ui, ctx, setup, p, more, &mut folds, act);
                        });
                    }
                }
            });
        self.more = more;
        (self.builtin, self.connectors) = folds;
    }

    fn toolbar(&mut self, ui: &mut Ui, act: &mut Option<Act>) {
        ui.horizontal(|ui| {
            let old = self.tab;
            chrome::segments(
                ui,
                &mut self.tab,
                &[(Tab::Installed, "Installed"), (Tab::Browse, "Browse")],
            );
            if old != self.tab {
                self.open = None;
            }
            chrome::segments(
                ui,
                &mut self.only,
                &[
                    (None, "All"),
                    (Some(Provider::Claude), "Claude"),
                    (Some(Provider::Codex), "Codex"),
                ],
            );
            let (short, long) = self.checked();
            let font = FontId::proportional(12.);
            let text = ui
                .painter()
                .layout_no_wrap(short.clone(), font, colors().muted);
            let room = ui.available_width() - 36.;
            // The search counts more than the time, which the button also says.
            let time = room - text.size().x - 8. >= 170.;
            let width = if time {
                room - text.size().x - 8.
            } else {
                room
            };
            let field = ui.add(
                TextEdit::singleline(&mut self.query)
                    .id_salt("search plugins")
                    .hint_text("Search plugins")
                    .char_limit(200)
                    .min_size(vec2(0., 28.))
                    .vertical_align(Align::Center)
                    .desired_width(width.max(60.) - 8.),
            );
            art::field_name(&field, "Search plugins");
            if time {
                ui.label(label(short)).on_hover_text(&long);
            }
            if self.sides.iter().any(|side| side.loading) {
                ui.add_sized([28., 28.], egui::Spinner::new().size(14.));
            } else {
                let button = Icon::Refresh.button(ui, 28., false, "Check for updates");
                if button.on_hover_text(long).clicked() {
                    *act = Some(Act::Refresh);
                }
            }
        });
    }

    /// When the lists on the page were checked, in short and for each CLI.
    fn checked(&self) -> (String, String) {
        let now = jiff::Timestamp::now().as_second();
        let shown = |p: &Provider| self.only.is_none_or(|only| only == *p);
        let times = BOTH.into_iter().filter(shown).map(|p| {
            let side = &self.sides[p as usize];
            (p, side.checked, side.loading)
        });
        let times: Vec<_> = times.collect();
        let oldest = times.iter().map(|time| time.1).min().unwrap_or_default();
        let short = if times.iter().any(|time| time.2) {
            "Checking…".into()
        } else if oldest == 0 {
            "Not checked yet".into()
        } else {
            format!("Checked {}", ago(now - oldest))
        };
        let long = times.iter().map(|(p, at, _)| {
            let when = model::local_time(*at).filter(|_| *at > 0);
            match when {
                Some(when) => format!("{} · {}", p.name(), when.strftime("%d %b %H:%M")),
                None => format!(
                    "{} · Not asked for new versions yet. This list is the copy it keeps on this computer.",
                    p.name()
                ),
            }
        });
        (short, long.collect::<Vec<_>>().join("\n"))
    }

    fn signing_in(&self, ui: &mut Ui, ctx: &Context, act: &mut Option<Act>) {
        let Some(now) = &self.sign_in else { return };
        inset().inner_margin(8).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let host = now
                .page
                .as_deref()
                .and_then(|page| Some(url::Url::parse(page).ok()?.host_str()?.to_owned()));
            ui.horizontal_wrapped(|ui| {
                ui.label(match host {
                    Some(host) => format!(
                        "Finish signing in to {} at {host} in your browser.",
                        now.server.label()
                    ),
                    None => format!("Asking {} for the sign-in page…", now.provider.name()),
                });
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
    }

    /// The line behind the name of a CLI.
    fn summary(&self, p: Provider) -> String {
        let side = &self.sides[p as usize];
        if self.tab == Tab::Browse {
            let offered = |plugin: &&Plugin| !plugin.loose && !builtin(plugin);
            let all = side.plugins.iter().filter(offered).count();
            let found = self.rows[p as usize].len();
            let number = |n: usize| stats::number(n as u64);
            let mut text = match (all, model::local_time(side.saved)) {
                (0, _) if side.loading => {
                    return "Loading the list. The first time can take minutes…".into();
                }
                _ if self.query.trim().is_empty() => format!("{} available", number(all)),
                _ => format!("{} of {}", number(found), number(all)),
            };
            if side.loading && side.saved > 0 {
                text += " · Looking for changes…";
            }
            return text;
        }
        let own = side.plugins.iter().filter(|p| p.state.is_some());
        let own: Vec<_> = own.filter(|plugin| !builtin(plugin)).collect();
        let mut parts = vec![if !side.known && side.loading {
            "Loading…".into()
        } else {
            format!("{} installed", own.len())
        }];
        let updates = side.updates().count();
        if updates > 0 {
            parts.push(model::count(updates, "update"));
        } else if side.comparing {
            parts.push("Looking for updates…".into());
        } else if side.checked > 0 && p == Provider::Claude {
            // Only where all of them were compared with a list that was asked for.
            let current =
                |plugin: &&Plugin| side.offer(plugin).is_some_and(|offer| offer.new.is_none());
            let counted: Vec<_> = own.iter().filter(|plugin| !plugin.live).collect();
            if !counted.is_empty() && counted.into_iter().all(current) {
                parts.push("up to date".into());
            }
        }
        match side.servers.len() {
            0 => {}
            1 => parts.push("1 needs sign-in".into()),
            n => parts.push(format!("{n} need sign-in")),
        }
        parts.join(" · ")
    }

    #[allow(clippy::too_many_arguments)]
    fn section(
        &self,
        ui: &mut Ui,
        ctx: &Context,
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
            let update = there && self.tab == Tab::Installed && side.updates().next().is_some();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if update {
                    let ready = self.ready(p, setup) && self.question.is_none();
                    let button = ui.add_enabled(ready, Button::new("Update all…"));
                    art::field_name(&button, &format!("Update all plugins in {}…", p.name()));
                    if button.clicked() {
                        let all: Vec<_> = side.updates().collect();
                        *act = Some(Act::Ask(from_key(
                            ui,
                            &button,
                            Question::update(p, side, &all),
                        )));
                    }
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let text = if there {
                        label(self.summary(p))
                    } else if setup.checking[i] {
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
        self.results(ui, ctx, p, act);
        let width = ui.available_width();
        Frame::new()
            .corner_radius(8)
            .fill(c.bar)
            .stroke(Stroke::new(1_f32, c.edge))
            .show(ui, |ui| {
                ui.set_width(width - 2.);
                self.rows(ui, ctx, setup, p, more, folds, act);
            });
        ui.add_space(6.);
    }

    fn results(&self, ui: &mut Ui, ctx: &Context, p: Provider, act: &mut Option<Act>) {
        let side = &self.sides[p as usize];
        if side.results.is_empty() {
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
                        ui.label(format!("{name} needs an account."));
                        if ui.button("Sign in").on_hover_text(page).clicked() {
                            ctx.open_url(egui::OpenUrl::new_tab(page));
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

    #[allow(clippy::too_many_arguments)]
    fn rows(
        &self,
        ui: &mut Ui,
        ctx: &Context,
        setup: &Setup,
        p: Provider,
        more: &mut usize,
        folds: &mut (bool, bool),
        act: &mut Option<Act>,
    ) {
        let i = p as usize;
        let side = &self.sides[i];
        let searching = !self.query.trim().is_empty();
        let (own, folded): (Vec<usize>, Vec<_>) = self.rows[i]
            .iter()
            .partition(|&&row| self.tab == Tab::Browse || !builtin(&side.plugins[row]));
        let first = FIRST[usize::from(self.only.is_some())];
        let room = if self.tab == Tab::Browse {
            first + *more
        } else {
            usize::MAX
        };
        for &row in own.iter().take(room) {
            self.plugin(ui, ctx, setup, p, row, act);
        }
        if own.len() > room {
            let left = own.len() - room;
            let text = format!(
                "Show {} more of {}",
                STEP.min(left),
                stats::number(own.len() as u64)
            );
            if fold(ui, &text, None) {
                *more += STEP;
            }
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
                    for row in folded {
                        self.plugin(ui, ctx, setup, p, row, act);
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
                "No plugin matches."
            } else {
                "No plugins here."
            }));
        }
    }

    fn plugin(
        &self,
        ui: &mut Ui,
        ctx: &Context,
        setup: &Setup,
        p: Provider,
        row: usize,
        act: &mut Option<Act>,
    ) {
        let side = &self.sides[p as usize];
        let plugin = &side.plugins[row];
        let name = plugin.title();
        let open = self
            .open
            .as_ref()
            .filter(|open| open.provider == p && open.read.plugin.id == plugin.id);
        let browse = self.tab == Tab::Browse;
        let ready = self.ready(p, setup) && self.question.is_none();
        let waiting = side.waiting(plugin);
        let update = side.update(plugin);
        let mut right = Right::default();
        let mut version = "";
        if browse {
            if plugin.state.is_some() {
                right.status = "Installed";
            } else if !plugin.refused.is_empty() {
                right.status = "Not available";
            } else {
                right.button = Some(("Install…".into(), false));
                if self.pair(p, row).is_some() {
                    right.status = "In both";
                }
            }
        } else if let Some(state) = &plugin.state {
            version = short(&plugin.version);
            right.switch = Some((state.enabled, state.fixed.is_none()));
            if let Some(offer) = update {
                right.button = Some((
                    match &offer.new {
                        Some(New::Version(to)) => format!("Update to {}…", model::short(to, 16)),
                        _ => "Update…".into(),
                    },
                    true,
                ));
            }
            if waiting.is_some() && state.enabled {
                (right.status, right.warn) = ("Sign-in needed", true);
                if update.is_none() {
                    right.button = Some(("Sign in".into(), false));
                }
            } else if !state.enabled {
                right.status = "Off";
            }
        }
        let change = side.change_of(&plugin.id);
        let dot = plugin.state.as_ref().filter(|_| !browse).map(|state| {
            let c = colors();
            if !state.enabled {
                c.faint
            } else if waiting.is_some() {
                c.warn
            } else {
                c.good
            }
        });
        let mut said = vec![name.to_owned(), p.name().to_owned()];
        if let (Some(state), false) = (&plugin.state, browse) {
            said.push(if state.enabled { "On" } else { "Off" }.into());
        }
        if !right.status.is_empty() && right.status != "Off" {
            said.push(right.status.into());
        }
        if update.is_some() {
            said.push("Update available".into());
        }
        let about = match plugin.about.as_str() {
            "" if builtin(plugin) => "Comes with Claude Code",
            about => about,
        };
        let line = Line {
            name,
            version,
            about,
            said: said.join(" · "),
            dot,
            place: p,
            open: open.is_some(),
            first: first(ui),
        };
        let menu = |ui: &mut Ui, act: &mut Option<Act>, back: &Response| {
            self.menu(ui, ctx, p, row, ready, open.is_some(), back, act);
        };
        let hit = ui
            .push_id(&plugin.id, |ui| {
                draw(ui, &line, &right, change, ready, menu, act)
            })
            .inner;
        if let Some((hit, resp)) = hit {
            match (hit, &plugin.state) {
                (Hit::Row, _) => *act = Some(Act::Toggle(p, row)),
                (Hit::Button, None) => {
                    let mut question = Question::one(Change::Install, p, plugin);
                    question.other = self
                        .pair(p, row)
                        .filter(|(other, _)| other.state.is_none() && other.refused.is_empty())
                        .filter(|_| self.ready(BOTH[1 - p as usize], setup))
                        .map(|(other, why)| (other.id.clone(), why.to_owned()));
                    *act = Some(Act::Ask(from_key(ui, &resp, question)));
                }
                (Hit::Button, Some(_)) => {
                    if update.is_some() {
                        let question = Question::update(p, side, &[plugin]);
                        *act = Some(Act::Ask(from_key(ui, &resp, question)));
                    } else if let (Some(server), None) = (waiting, &self.sign_in) {
                        *act = Some(Act::SignIn(p, server.clone()));
                    }
                }
                (Hit::Switch, state) => {
                    let on = state.as_ref().is_some_and(|state| state.enabled);
                    let change = if on { Change::TurnOff } else { Change::TurnOn };
                    let question = Question::one(change, p, plugin);
                    *act = Some(Act::Ask(from_key(ui, &resp, question)));
                }
            }
        }
        if let Some(open) = open {
            ui.push_id(("details", &plugin.id), |ui| {
                self.details(ui, p, row, open, ready, act);
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn menu(
        &self,
        ui: &mut Ui,
        ctx: &Context,
        p: Provider,
        row: usize,
        ready: bool,
        open: bool,
        back: &Response,
        act: &mut Option<Act>,
    ) {
        let side = &self.sides[p as usize];
        let plugin = &side.plugins[row];
        ui.set_width(200.);
        ui.spacing_mut().item_spacing.y = 0.;
        let details = if open { "Hide details" } else { "Show details" };
        if chrome::menu_row(ui, Icon::Info, details, None, false).clicked() {
            *act = Some(Act::Toggle(p, row));
        }
        let ask = |ui: &Ui, question| Some(Act::Ask(from_key(ui, back, question)));
        let unknown = side
            .offer(plugin)
            .is_some_and(|offer| offer.new == Some(New::Unknown));
        if unknown
            && ready
            && chrome::menu_row(ui, Icon::Refresh, "Check for update…", None, false).clicked()
        {
            *act = ask(ui, Question::update(p, side, &[plugin]));
        }
        if !plugin.website.is_empty()
            && chrome::menu_row(ui, Icon::Globe, "Open website", None, false)
                .on_hover_text(&plugin.website)
                .clicked()
        {
            ctx.open_url(egui::OpenUrl::new_tab(&plugin.website));
        }
        if removable(plugin) && ready {
            chrome::menu_separator(ui);
            if chrome::menu_row(ui, Icon::Close, "Remove…", None, false).clicked() {
                *act = ask(ui, Question::one(Change::Remove, p, plugin));
            }
        }
    }

    /// A server or connector that belongs to no plugin in the list.
    fn server(&self, ui: &mut Ui, p: Provider, server: &Server, act: &mut Option<Act>) {
        let name = server.label().trim_start_matches("claude.ai ");
        let connector = server.connector();
        let waiting = self
            .sign_in
            .as_ref()
            .is_some_and(|now| now.provider == p && now.server == *server);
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
            switch: None,
        };
        let line = Line {
            name,
            version: "",
            about: if connector {
                "Connector of your Claude account"
            } else {
                "MCP server"
            },
            said: format!("{name} · {} · Sign-in needed", p.name()),
            dot: Some(colors().warn),
            place: p,
            open: false,
            first: first(ui),
        };
        let none = |_: &mut Ui, _: &mut Option<Act>, _: &Response| {};
        let hit = ui
            .push_id(("server", &server.name), |ui| {
                draw(ui, &line, &right, None, self.sign_in.is_none(), none, act)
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

    fn details(
        &self,
        ui: &mut Ui,
        p: Provider,
        row: usize,
        open: &Open,
        ready: bool,
        act: &mut Option<Act>,
    ) {
        let plugin = &open.read.plugin;
        let c = colors();
        let shown = Frame::new()
            .fill(mix(c.bar, c.canvas, 0.5))
            .inner_margin(egui::Margin {
                left: 28,
                right: 14,
                top: 8,
                bottom: 10,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing = vec2(8., 3.);
                let details = open.read.details();
                let about = details.map_or("", |details| details.about.as_str());
                let about = [about, &plugin.about].into_iter().find(|a| !a.is_empty());
                if let Some(about) = about {
                    ui.add(egui::Label::new(RichText::new(about).size(13.)).wrap());
                }
                match &open.read.look {
                    Look::Loading => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(label(reading(p, plugin)));
                        });
                    }
                    Look::Failed(error) => {
                        ui.colored_label(c.warn, error);
                    }
                    Look::Ready(details) => contents(ui, details),
                }
                let publisher = match plugin.publisher.as_str() {
                    "" => "Publisher not stated",
                    by => by,
                };
                let from = if builtin(plugin) {
                    "Comes with Claude Code".into()
                } else {
                    // A title can copy another one, and the full name cannot.
                    format!("{} · {publisher} · {}", plugin.source.describe(), plugin.id)
                };
                fact(ui, "From", &from);
                let kept = if plugin.state.is_none() || builtin(plugin) {
                    ""
                } else if p == Provider::Codex {
                    "Codex has no command to update one plugin. It looks for new versions itself."
                } else if plugin.live {
                    "Read from its folder, so it is always the current one."
                } else {
                    ""
                };
                // The row shortens or leaves out some versions.
                let shown = plugin.state.is_some() && short(&plugin.version) == plugin.version;
                let version = [plugin.version.as_str(), kept];
                let version: Vec<_> = version.into_iter().filter(|t| !t.is_empty()).collect();
                if !version.is_empty() && !(shown && kept.is_empty()) {
                    fact(ui, "Version", &version.join(" · "));
                }
                if let Some((other, why)) = self.pair(p, row) {
                    let other_name = BOTH[1 - p as usize].name();
                    let by = match other.publisher.as_str() {
                        "" => "publisher not stated",
                        by => by,
                    };
                    fact(ui, "In both", &format!("{other_name} has it too, by {by}. {why}"));
                } else if let Some(other) = self.namesake(p, row) {
                    let by = if other.publisher.is_empty() {
                        other.source.describe()
                    } else {
                        other.publisher.clone()
                    };
                    ui.add(egui::Label::new(label(format!(
                        "{} has a plugin with the same name ({by}). initd can’t tell whether it is the same one.",
                        BOTH[1 - p as usize].name()
                    ))).wrap());
                }
                if let Some(fixed) = plugin.state.as_ref().and_then(|state| state.fixed) {
                    ui.label(label(fixed));
                }
                if plugin.state.is_none() && !plugin.refused.is_empty() {
                    ui.colored_label(c.warn, &plugin.refused);
                }
                ui.add_space(3.);
                self.actions(ui, p, plugin, open, ready, act);
                match (open.more, details) {
                    (Some(More::Parts), Some(details)) => parts(ui, details),
                    (Some(More::Runs), Some(details)) => {
                        for line in &details.permissions {
                            let text = RichText::new(line).monospace().size(12.);
                            ui.add(egui::Label::new(text).wrap());
                        }
                    }
                    _ => {}
                }
            });
        let edge = shown.response.rect;
        ui.painter()
            .hline(edge.x_range(), edge.top(), Stroke::new(1_f32, c.edge));
        // A long one starts at its top.
        if open.reveal.replace(false) {
            ui.scroll_to_rect(edge.with_min_y(edge.top() - ROW), None);
        }
    }

    fn actions(
        &self,
        ui: &mut Ui,
        p: Provider,
        plugin: &Plugin,
        open: &Open,
        ready: bool,
        act: &mut Option<Act>,
    ) {
        let details = open.read.details();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            let mut more = |ui: &mut Ui, what: More, text: String| {
                let on = open.more == Some(what);
                let button = ui.add(choice_button(on, text));
                ui.ctx()
                    .accesskit_node_builder(button.id, |node| node.set_expanded(on));
                if button.clicked() {
                    *act = Some(Act::More((!on).then_some(what)));
                }
            };
            if let Some(details) = details {
                if details.parts.iter().any(|part| part.count > 0) {
                    more(ui, More::Parts, "All parts".into());
                }
                let runs = details.permissions.len();
                if runs > 0 {
                    more(ui, More::Runs, format!("What it runs or may do ({runs})"));
                }
            }
            if removable(plugin) {
                let text = RichText::new("Remove…").color(colors().red);
                let button = ui.add_enabled(ready, Button::new(text));
                art::field_name(
                    &button,
                    &format!("Remove {} from {}…", plugin.title(), p.name()),
                );
                if button.clicked() {
                    let question = Question::one(Change::Remove, p, plugin);
                    *act = Some(Act::Ask(from_key(ui, &button, question)));
                }
            }
            let own = [("Website", plugin.website.clone())];
            let links = match details {
                Some(details) if !details.links.is_empty() => details.links.as_slice(),
                _ if plugin.website.is_empty() => &[],
                _ => &own,
            };
            for (name, page) in links {
                let name = RichText::new(*name).size(13.).underline();
                ui.hyperlink_to(name, page).on_hover_text(page);
            }
        });
    }
}

/// The first part of a commit is enough to tell it from another.
fn short(version: &str) -> &str {
    if version.len() >= 12 && version.chars().all(|c| c.is_ascii_hexdigit()) {
        &version[..7]
    } else {
        version
    }
}

fn removable(plugin: &Plugin) -> bool {
    let state = plugin.state.as_ref();
    state.is_some_and(|state| !state.builtin && state.fixed.is_none())
}

/// Someone who asked with the keyboard goes on with it, and comes back to the same place.
fn from_key(ui: &Ui, resp: &Response, mut question: Question) -> Question {
    let keys = [egui::Key::Enter, egui::Key::Space];
    // A screen reader clicks without a pointer as well.
    let pointer =
        ui.input(|i| i.pointer.any_click() && !keys.iter().any(|key| i.key_pressed(*key)));
    question.back = (!pointer).then_some(resp.id);
    question
}

fn ago(seconds: i64) -> String {
    match seconds {
        ..60 => "just now".into(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86400 => format!("{} h ago", seconds / 3600),
        _ => format!("{} ago", model::count((seconds / 86400) as usize, "day")),
    }
}

/// Whether nothing stands above in the box, which has an edge of its own.
fn first(ui: &Ui) -> bool {
    ui.min_rect().height() < 1.
}

/// One of the few lines that open or show more.
fn fold(ui: &mut Ui, text: &str, open: Option<bool>) -> bool {
    let c = colors();
    let first = first(ui);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    if ui.is_rect_visible(r) {
        choice_background(ui, r, &resp, false, Color32::TRANSPARENT);
        if !first {
            ui.painter()
                .hline(r.x_range(), r.top(), Stroke::new(1_f32, c.edge));
        }
        let icon = if open == Some(true) || open.is_none() {
            Icon::Down
        } else {
            Icon::Right
        };
        icon.draw(ui.painter(), r.left_center() + vec2(15., 0.), 12., c.muted);
        let font = FontId::proportional(13.);
        chrome::line(
            ui.painter(),
            r.with_min_x(r.left() + 28.),
            text,
            font,
            c.muted,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, resp.enabled(), text));
    if resp.gained_focus() {
        resp.scroll_to_me(None);
    }
    if let Some(open) = open {
        ui.ctx()
            .accesskit_node_builder(resp.id, |node| node.set_expanded(open));
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

struct Line<'a> {
    name: &'a str,
    version: &'a str,
    about: &'a str,
    /// All of it for a screen reader.
    said: String,
    dot: Option<Color32>,
    place: Provider,
    open: bool,
    first: bool,
}

/// One line of about 32 points: a dot, the name, the version and the description, and on the
/// right a status, a button, a switch and a menu.
fn draw(
    ui: &mut Ui,
    line: &Line,
    right: &Right,
    change: Option<Change>,
    ready: bool,
    menu: impl Fn(&mut Ui, &mut Option<Act>, &Response),
    act: &mut Option<Act>,
) -> Option<(Hit, Response)> {
    let c = colors();
    let server = right.switch.is_none() && line.dot == Some(c.warn);
    let sense = if server {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), sense);
    let kind = if server {
        egui::WidgetType::Label
    } else {
        egui::WidgetType::Button
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(kind, resp.enabled(), &line.said));
    if !server {
        ui.ctx()
            .accesskit_node_builder(resp.id, |node| node.set_expanded(line.open));
    }
    // The keyboard also reaches rows beyond the edge.
    if resp.gained_focus() {
        resp.scroll_to_me(None);
    }
    if !ui.is_rect_visible(r) {
        return None;
    }
    let mut hit = None;
    if !server {
        choice_background(ui, r, &resp, line.open, Color32::TRANSPARENT);
    }
    let p = ui.painter().clone();
    if !line.first {
        p.hline(r.x_range(), r.top(), Stroke::new(1_f32, c.edge));
    }
    let small = FontId::proportional(12.);
    let word = |text: &str, ink| p.layout_no_wrap(text.to_owned(), small.clone(), ink);
    let mut edge = r.right() - 8.;
    // From the right to know their places, and then from the left for the keyboard.
    let mut place = |width: f32| {
        let slot = Rect::from_min_max(
            egui::pos2(edge - width, r.top()),
            egui::pos2(edge, r.bottom()),
        );
        edge -= width + 8.;
        slot
    };
    let within = |ui: &mut Ui, slot: Rect| {
        ui.new_child(
            UiBuilder::new()
                .max_rect(slot)
                .layout(Layout::left_to_right(Align::Center)),
        )
    };
    let menu_slot = (!server).then(|| place(24.));
    if let Some(change) = change {
        let text = match change {
            Change::Install => "Installing…",
            Change::Remove => "Removing…",
            Change::TurnOn => "Turning on…",
            Change::TurnOff => "Turning off…",
            Change::Update => "Updating…",
        };
        let text = word(text, c.muted);
        let slot = place(text.size().x);
        p.galley(
            slot.left_center() - vec2(0., text.size().y / 2.),
            text,
            c.muted,
        );
        let slot = place(14.);
        within(ui, slot).add(egui::Spinner::new().size(14.));
    } else {
        let switch_slot = right.switch.map(|_| place(30.));
        let button_slot = right.button.as_ref().map(|(text, main)| {
            let mut font = egui::TextStyle::Button.resolve(ui.style());
            if *main {
                font.family = bold();
            }
            place(p.layout_no_wrap(text.clone(), font, c.fg).size().x + 18.)
        });
        if !right.status.is_empty() {
            let ink = if right.warn { c.warn } else { c.muted };
            let text = word(right.status, ink);
            let slot = place(text.size().x);
            p.galley(slot.left_center() - vec2(0., text.size().y / 2.), text, ink);
        }
        if let (Some(slot), Some((text, main))) = (button_slot, &right.button) {
            let mut child = within(ui, slot);
            let button = if *main {
                child.add_enabled(ready, primary(text))
            } else {
                child.add_enabled(ready, Button::new(text.as_str()))
            };
            let what = text.trim_end_matches('…');
            let name = format!("{what} · {} · {}", line.name, line.place.name());
            art::field_name(&button, &name);
            if button.clicked() {
                hit = Some((Hit::Button, button));
            }
        }
        if let (Some(slot), Some((on, free))) = (switch_slot, right.switch) {
            let name = format!("{} in {}", line.name, line.place.name());
            let switch = preferences::switch(&mut within(ui, slot), on, free && ready, &name);
            if switch.clicked() {
                hit = Some((Hit::Switch, switch));
            }
        }
    }
    if let Some(slot) = menu_slot {
        let hint = format!("More · {} · {}", line.name, line.place.name());
        let button = Icon::More.button(&mut within(ui, slot), 24., false, &hint);
        egui::Popup::menu(&button)
            .frame(chrome::menu_frame(ui.ctx()))
            .show(|ui| menu(ui, act, &button));
    }
    if let Some(dot) = line.dot {
        p.circle_filled(r.left_center() + vec2(14., 0.), 3.5, dot);
    }
    let left = r.left() + if line.dot.is_some() { 27. } else { 12. };
    let mut text = Rect::from_min_max(egui::pos2(left, r.top()), egui::pos2(edge, r.bottom()));
    let font = FontId::new(13., bold());
    let name = p.layout_no_wrap(line.name.to_owned(), font.clone(), c.fg);
    // A long name leaves some room for what the plugin is about.
    let width = name
        .size()
        .x
        .min((text.width() * 0.6).max(120.))
        .min(text.width());
    chrome::line(&p, text.with_max_x(left + width), line.name, font, c.fg);
    text.min.x += width + 8.;
    if !line.version.is_empty() {
        let version = word(line.version, c.muted);
        let size = version.size();
        if size.x <= text.width() {
            p.galley(text.left_center() - vec2(0., size.y / 2.), version, c.muted);
            text.min.x += size.x + 10.;
        }
    }
    if text.width() > 40. {
        chrome::line(&p, text, line.about, FontId::proportional(13.), c.muted);
    }
    if !server && hit.is_none() && resp.clicked() {
        hit = Some((Hit::Row, resp.clone()));
    }
    if !server {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    hit
}

/// What is going on while the details are on their way.
pub(super) fn reading(p: Provider, plugin: &Plugin) -> String {
    match plugin.source.repository() {
        Some(source) if p == Provider::Claude && plugin.state.is_none() => {
            format!("Reading its files from {source}. Nothing runs.")
        }
        _ => format!("Asking {}…", p.name()),
    }
}

fn fact(ui: &mut Ui, name: &str, value: &str) {
    wide_fact(ui, 52., name, value);
}

/// A name in a column of its own, and what there is to say.
pub(super) fn wide_fact(ui: &mut Ui, column: f32, name: &str, value: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().interact_size.y = 0.;
        let font = FontId::proportional(12.);
        let text = ui
            .painter()
            .layout_no_wrap(name.to_owned(), font.clone(), colors().muted);
        let (r, _) = ui.allocate_exact_size(vec2(text.size().x.max(column), 17.), Sense::hover());
        chrome::line(ui.painter(), r, name, font, colors().muted);
        ui.add(egui::Label::new(RichText::new(value).size(13.)).wrap());
    });
}

/// Such as `2 skills (write, find) · 1 hook (Stop)`, with at most `most` names of each kind.
pub(super) fn adds(details: &Details, most: usize) -> String {
    let mut kinds = vec![];
    for part in details.parts.iter().filter(|part| part.count > 0) {
        // `Skills` counts as `skills`, and `MCP servers` keeps its capitals.
        let mut kind = part.kind.clone();
        if kind.chars().nth(1).is_some_and(char::is_lowercase) {
            kind = kind.to_lowercase();
        }
        if part.count == 1 {
            kind = kind.strip_suffix('s').unwrap_or(&kind).to_owned();
        }
        let mut names: Vec<_> = part.names.iter().take(most).cloned().collect();
        if part.count > names.len() && !names.is_empty() {
            names.push(format!("{} more", part.count - names.len()));
        }
        kinds.push(if names.is_empty() {
            format!("{} {kind}", part.count)
        } else {
            format!("{} {kind} ({})", part.count, names.join(", "))
        });
    }
    if kinds.is_empty() {
        "It names no skills, hooks or servers.".into()
    } else {
        kinds.join(" · ")
    }
}

fn contents(ui: &mut Ui, details: &Details) {
    if details.note.is_empty() {
        fact(ui, "Adds", &adds(details, 4));
    } else {
        ui.add(egui::Label::new(label(&details.note)).wrap());
    }
    if let Some((always, _)) = &details.cost {
        let text = format!("{always} in every session, as an estimate");
        fact(ui, "Costs", &text);
    }
    if !details.needs.is_empty() {
        let names = details.needs.join(", ");
        fact(
            ui,
            "Brings",
            &format!("{names}. They are installed and turned on along with it."),
        );
    }
    for gap in &details.gaps {
        ui.colored_label(colors().warn, gap);
    }
}

/// Every name, and the tokens of each part.
fn parts(ui: &mut Ui, details: &Details) {
    for part in details.parts.iter().filter(|part| part.count > 0) {
        let mut names = part.names.clone();
        if part.count > names.len() {
            names.push(format!("{} more", part.count - names.len()));
        }
        fact(ui, &part.kind, &names.join(", "));
    }
    let uses = details.cost.iter().flat_map(|(_, uses)| uses);
    let uses: Vec<_> = uses.map(|(name, n)| format!("{name} {n}")).collect();
    if !uses.is_empty() {
        fact(ui, "Tokens when used", &uses.join(" · "));
    }
}
