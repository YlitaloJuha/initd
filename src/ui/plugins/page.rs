//! What the Plugins page shows: a section for each CLI with one line for each plugin, and the page
//! of one plugin with its facts.
use super::*;
use egui::{Align, FontId, Layout, Rect, Response, Sense, UiBuilder, vec2};

const ROW: f32 = 32.;
/// Rows at first, and then with each click.
const FIRST: usize = 10;
const STEP: usize = 40;
/// Where the values of the facts start.
const NAMES: f32 = 84.;
pub(super) const OUTSIDE: &str = "Also applies outside initd.";
const CONNECTORS: &str = "https://claude.ai/settings/connectors";
/// More of them than this fold into one line.
const FEW: usize = 3;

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
                        self.section(ui, ctx, setup, p, more, &mut folds, act);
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
                ui.add_sized([28., 28.], egui::Spinner::new().size(14.));
            } else {
                let button = Icon::Refresh.button(ui, 28., false, "Check for updates");
                if button.on_hover_text(self.checked()).clicked() {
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
                        "Sign in to {} at {host} in your browser.",
                        now.server.label()
                    ),
                    None => format!("Asking {} for the sign-in page…", now.provider.name()),
                });
                if let Some(page) = &now.page
                    && ui.button("Open again").clicked()
                {
                    ctx.open_url(egui::OpenUrl::new_tab(page));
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
        if side.checked > 0 && p == Provider::Claude && own.peek().is_some() && own.all(current) {
            "Up to date".into()
        } else {
            String::new()
        }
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
        let room = if self.tab == Tab::Browse {
            FIRST + *more
        } else {
            usize::MAX
        };
        for &row in own.iter().take(room) {
            self.plugin(ui, ctx, setup, p, row, act);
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
                "No match"
            } else {
                "None"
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
        let menu = |ui: &mut Ui, act: &mut Option<Act>, back: &Response| {
            self.menu(ui, ctx, p, row, ready, back, act);
        };
        let hit = ui.push_id(&plugin.id, |ui| draw(ui, &line, &right, ready, menu, act));
        if let Some((hit, resp)) = hit.inner {
            self.hit(ui, setup, p, row, hit, &resp, act);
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
        } else if side.waiting(plugin).is_some() {
            (right.status, right.warn) = ("Sign-in needed", true);
            if update.is_none() {
                right.button = Some(("Sign in".into(), false));
            }
        }
        right
    }

    #[allow(clippy::too_many_arguments)]
    fn hit(
        &self,
        ui: &Ui,
        setup: &Setup,
        p: Provider,
        row: usize,
        hit: Hit,
        resp: &Response,
        act: &mut Option<Act>,
    ) {
        let side = &self.sides[p as usize];
        let plugin = &side.plugins[row];
        let question = match (hit, &plugin.state) {
            (Hit::Row, _) => {
                *act = Some(Act::Open(p, row, from_key(ui, resp)));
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
        *act = Some(ask(ui, resp, question));
    }

    #[allow(clippy::too_many_arguments)]
    fn menu(
        &self,
        ui: &mut Ui,
        ctx: &Context,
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
            ctx.open_url(egui::OpenUrl::new_tab(&plugin.website));
        }
        if removable(plugin) && ready {
            chrome::menu_separator(ui);
            if chrome::menu_row(ui, Icon::Close, "Remove…", None, false).clicked() {
                *act = Some(ask(ui, back, Question::one(Change::Remove, p, plugin)));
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
            ..Default::default()
        };
        let line = Line {
            name,
            about: if connector {
                "Claude connector"
            } else {
                "MCP server"
            },
            said: format!("{name} · {} · Sign-in needed", p.name()),
            dot: Some(colors().warn),
            place: p,
            first: first(ui),
        };
        let none = |_: &mut Ui, _: &mut Option<Act>, _: &Response| {};
        let hit = ui
            .push_id(("server", &server.name), |ui| {
                draw(ui, &line, &right, self.sign_in.is_none(), none, act)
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

    /// The page of one plugin: a block for each CLI, and what can be done with it.
    pub(super) fn details(&self, ui: &mut Ui, ctx: &Context, setup: &Setup, act: &mut Option<Act>) {
        let Some(open) = &self.open else { return };
        ui.spacing_mut().item_spacing = vec2(8., 6.);
        self.foot(ui, setup, Some(open), act);
        ScrollArea::vertical()
            .id_salt("plugin page")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                let abouts = open.blocks.iter().flat_map(|(_, read)| {
                    let long = read.details().map(|details| details.about.as_str());
                    [long.unwrap_or_default(), &read.plugin.about]
                });
                if let Some(about) = abouts.into_iter().find(|about| !about.is_empty()) {
                    let about = RichText::new(about).size(13.).color(colors().muted);
                    ui.add(egui::Label::new(about).wrap());
                }
                self.signing_in(ui, ctx, act);
                for (p, read) in &open.blocks {
                    ui.push_id(p, |ui| {
                        self.block(ui, ctx, setup, *p, read, open.more, act);
                    });
                }
            });
    }

    #[allow(clippy::too_many_arguments)]
    fn block(
        &self,
        ui: &mut Ui,
        ctx: &Context,
        setup: &Setup,
        p: Provider,
        read: &Reading,
        more: Option<(Provider, Fact)>,
        act: &mut Option<Act>,
    ) {
        let c = colors();
        let side = &self.sides[p as usize];
        let Some(row) = side.index(&read.plugin.id) else {
            return;
        };
        let plugin = &side.plugins[row];
        let ready = self.ready(p, setup) && self.question.is_none();
        ui.add_space(12.);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
        let (icon, ink) = Icon::route(Route::Single(p));
        icon.draw(ui.painter(), r.left_center() + vec2(9., 0.), 15., ink);
        let mut right = self.right(p, plugin);
        let unknown = side.offer(plugin).map(|offer| &offer.new) == Some(&Some(New::Unknown));
        if unknown && right.button.is_none() {
            right.button = Some(("Check for update…".into(), false));
        }
        let (edge, hit) = controls(ui, r, plugin.title(), p, &right, ready);
        let font = FontId::new(14., bold());
        let name = ui.painter().layout_no_wrap(p.name().to_owned(), font, c.fg);
        let at = r.left_center() + vec2(24., -name.size().y / 2.);
        let left = at.x + name.size().x + 8.;
        ui.painter().galley(at, name, c.fg);
        let version = r.with_min_x(left).with_max_x(edge);
        let text = short(&plugin.version);
        chrome::line(
            ui.painter(),
            version,
            text,
            FontId::proportional(12.),
            c.muted,
        );
        if let Some((hit, resp)) = hit {
            if hit == Hit::Button && unknown && side.waiting(plugin).is_none() {
                *act = Some(ask(ui, &resp, Question::update(p, side, &[plugin])));
            } else {
                self.hit(ui, setup, p, row, hit, &resp, act);
            }
        }
        ui.add_space(4.);
        let warn = |ui: &mut Ui, text: &str| {
            ui.colored_label(c.warn, text);
            ui.add_space(4.);
        };
        self.results(ui, ctx, p, act);
        if plugin.state.is_none() && !plugin.refused.is_empty() {
            warn(ui, &plugin.refused);
        }
        if let Some(fixed) = plugin.state.as_ref().and_then(|state| state.fixed) {
            ui.label(label(fixed));
            ui.add_space(4.);
        }
        if let Look::Failed(error) = &read.look {
            warn(ui, error);
        }
        if let Some(details) = read.details() {
            let gaps = details.gaps.iter().chain([&details.note]);
            for gap in gaps.filter(|gap| !gap.is_empty()) {
                warn(ui, gap);
            }
        }
        let width = ui.available_width();
        Frame::new()
            .corner_radius(8)
            .fill(c.bar)
            .stroke(Stroke::new(1_f32, c.edge))
            .show(ui, |ui| {
                ui.set_width(width - 2.);
                self.facts(ui, p, row, read, more, act);
            });
    }

    fn facts(
        &self,
        ui: &mut Ui,
        p: Provider,
        row: usize,
        read: &Reading,
        more: Option<(Provider, Fact)>,
        act: &mut Option<Act>,
    ) {
        let plugin = &self.sides[p as usize].plugins[row];
        let mut list = |ui: &mut Ui, what: Fact, name: &str, value: &str, lines: &[String]| {
            let open = more == Some((p, what));
            let end = if lines.is_empty() {
                End::Nothing
            } else {
                End::List(open)
            };
            if fact(ui, name, value, end) {
                *act = Some(Act::More((!open).then_some((p, what))));
            }
            if open {
                contents(ui, lines, what == Fact::Runs);
            }
        };
        if read.loading() {
            fact(ui, "Adds", "Reading…", End::Nothing);
        }
        if let Some(details) = read.details() {
            if details.note.is_empty() {
                list(ui, Fact::Adds, "Adds", &adds(details), &parts(details));
            }
            if !details.permissions.is_empty() {
                let runs = runs(&details.permissions);
                // Commands are the first thing to know.
                let hooks = details.permissions.iter().any(|line| does(line) == "Runs");
                let name = if hooks { "Runs" } else { "May use" };
                list(ui, Fact::Runs, name, &runs, &details.permissions);
            }
            if let Some((always, uses)) = &details.cost {
                let uses: Vec<_> = uses
                    .iter()
                    .map(|(name, n)| format!("{name} · {n}"))
                    .collect();
                list(ui, Fact::Cost, "Cost", &format!("{always} per chat"), &uses);
            }
            if !details.needs.is_empty() {
                let count = model::count(details.needs.len(), "plugin");
                list(ui, Fact::Brings, "Brings", &count, &details.needs);
            }
        }
        if builtin(plugin) {
            fact(ui, "From", "Claude Code", End::Nothing);
            return;
        }
        let (from, page) = place(plugin);
        let end = page.as_deref().map_or(End::Nothing, End::Page);
        if fact(ui, "From", &from, end)
            && let Some(page) = &page
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(page));
        }
        // A title can copy another one, and the full name cannot.
        let mut lines = vec![plugin.id.clone(), plugin.source.describe()];
        let own = [("Website", plugin.website.clone())];
        let links = match read.details() {
            Some(details) if !details.links.is_empty() => details.links.as_slice(),
            _ => &own,
        };
        let links = links.iter().filter(|(_, page)| !page.is_empty());
        lines.extend(links.map(|(name, page)| format!("{name} · {page}")));
        let other = BOTH[1 - p as usize].name();
        if let Some((_, why)) = self.pair(p, row) {
            lines.push(why.to_owned());
        } else if let Some(namesake) = self.namesake(p, row) {
            let by = by(namesake);
            lines.push(format!("{other} has another plugin with this name · {by}"));
        }
        list(ui, Fact::By, "By", by(plugin), &lines);
    }

    fn removal(&self, ui: &mut Ui, setup: &Setup, open: &Open, act: &mut Option<Act>) {
        let of = |(p, read): &(Provider, Reading)| {
            let plugin = self.sides[*p as usize].find(&read.plugin.id)?;
            removable(plugin).then_some((*p, plugin))
        };
        let own: Vec<_> = open.blocks.iter().filter_map(of).collect();
        for (p, plugin) in own.iter().rev() {
            let text = if own.len() > 1 {
                format!("Remove from {}…", p.name())
            } else {
                "Remove…".into()
            };
            let text = RichText::new(text).color(colors().red);
            let button = ui.add_enabled(self.ready(*p, setup), Button::new(text));
            let name = format!("Remove {} from {}…", plugin.title(), p.name());
            art::field_name(&button, &name);
            if button.clicked() {
                *act = Some(ask(ui, &button, Question::one(Change::Remove, *p, plugin)));
            }
        }
    }
}

fn by(plugin: &Plugin) -> &str {
    match plugin.publisher.as_str() {
        "" => "Not stated",
        by => by,
    }
}

/// Where the files come from in short, and the page of that place.
fn place(plugin: &Plugin) -> (String, Option<String>) {
    let page = match &plugin.source {
        crate::plugins::Source::Git { url, .. } => url.starts_with("https://").then(|| url.clone()),
        _ => None,
    };
    let from = plugin.source.repository();
    (from.unwrap_or_else(|| plugin.source.describe()), page)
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

/// What the keyboard was on, for someone who uses it.
fn from_key(ui: &Ui, resp: &Response) -> Option<egui::Id> {
    let keys = [egui::Key::Enter, egui::Key::Space];
    // A screen reader clicks without a pointer as well.
    let pointer =
        ui.input(|i| i.pointer.any_click() && !keys.iter().any(|key| i.key_pressed(*key)));
    (!pointer).then_some(resp.id)
}

fn ask(ui: &Ui, resp: &Response, mut question: Question) -> Act {
    question.back = from_key(ui, resp);
    Act::Ask(question)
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
    about: &'a str,
    /// All of it for a screen reader.
    said: String,
    dot: Option<Color32>,
    place: Provider,
    first: bool,
}

/// One line of about 32 points: a dot, the name and the description, and on the right what the
/// plugin needs and a menu.
fn draw(
    ui: &mut Ui,
    line: &Line,
    right: &Right,
    ready: bool,
    menu: impl Fn(&mut Ui, &mut Option<Act>, &Response),
    act: &mut Option<Act>,
) -> Option<(Hit, Response)> {
    let c = colors();
    let server = right.switch.is_none() && line.dot == Some(c.warn);
    let (sense, kind) = if server {
        (Sense::hover(), egui::WidgetType::Label)
    } else {
        (Sense::click(), egui::WidgetType::Button)
    };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), sense);
    resp.widget_info(|| egui::WidgetInfo::labeled(kind, resp.enabled(), &line.said));
    // The keyboard also reaches rows beyond the edge.
    if resp.gained_focus() {
        resp.scroll_to_me(None);
    }
    if !ui.is_rect_visible(r) {
        return None;
    }
    if !server {
        choice_background(ui, r, &resp, false, Color32::TRANSPARENT);
    }
    let p = ui.painter().clone();
    if !line.first {
        p.hline(r.x_range(), r.top(), Stroke::new(1_f32, c.edge));
    }
    let mut area = r.with_max_x(r.right() - 8.);
    let slot = area.with_min_x(area.right() - 24.);
    if !server {
        area.max.x = slot.left() - 8.;
    }
    let (edge, mut hit) = controls(ui, area, line.name, line.place, right, ready);
    if !server {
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
    text.min.x += width + 10.;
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

fn within(ui: &mut Ui, slot: Rect) -> Ui {
    ui.new_child(
        UiBuilder::new()
            .max_rect(slot)
            .layout(Layout::left_to_right(Align::Center)),
    )
}

/// The status, the button and the switch at the right end of a line. Returns where they start.
fn controls(
    ui: &mut Ui,
    r: Rect,
    name: &str,
    place: Provider,
    right: &Right,
    ready: bool,
) -> (f32, Option<(Hit, Response)>) {
    let c = colors();
    let p = ui.painter().clone();
    let small = FontId::proportional(12.);
    let word = |text: &str, ink| p.layout_no_wrap(text.to_owned(), small.clone(), ink);
    let mut edge = r.right();
    // From the right to know their places, and then from the left for the keyboard.
    let mut slot = |width: f32| {
        let slot = r.with_max_x(edge).with_min_x(edge - width);
        edge -= width + 8.;
        slot
    };
    if let Some(change) = right.change {
        let text = match change {
            Change::Install => "Installing…",
            Change::Remove => "Removing…",
            Change::TurnOn => "Turning on…",
            Change::TurnOff => "Turning off…",
            Change::Update => "Updating…",
        };
        let text = word(text, c.muted);
        let at = slot(text.size().x);
        p.galley(
            at.left_center() - vec2(0., text.size().y / 2.),
            text,
            c.muted,
        );
        let at = slot(14.);
        within(ui, at).add(egui::Spinner::new().size(14.));
        return (edge, None);
    }
    let mut hit = None;
    let switch = right.switch.map(|on| (slot(30.), on));
    let button = right.button.as_ref().map(|(text, main)| {
        let mut font = egui::TextStyle::Button.resolve(ui.style());
        if *main {
            font.family = bold();
        }
        let width = p.layout_no_wrap(text.clone(), font, c.fg).size().x + 18.;
        (slot(width), text, *main)
    });
    if !right.status.is_empty() {
        let ink = if right.warn { c.warn } else { c.muted };
        let text = word(right.status, ink);
        let at = slot(text.size().x);
        p.galley(at.left_center() - vec2(0., text.size().y / 2.), text, ink);
    }
    if let Some((at, text, main)) = button {
        let mut child = within(ui, at);
        let button = if main {
            child.add_enabled(ready, primary(text))
        } else {
            child.add_enabled(ready, Button::new(text.as_str()))
        };
        let what = text.trim_end_matches('…');
        art::field_name(&button, &format!("{what} · {name} · {}", place.name()));
        if button.clicked() {
            hit = Some((Hit::Button, button));
        }
    }
    if let Some((at, (on, free))) = switch {
        let name = format!("{name} in {}", place.name());
        let switch = preferences::switch(&mut within(ui, at), on, free && ready, &name);
        if switch.clicked() {
            hit = Some((Hit::Switch, switch));
        }
    }
    (edge, hit)
}

/// What a line of facts does when it is selected.
enum End<'a> {
    Nothing,
    /// Whether its list is open.
    List(bool),
    Page(&'a str),
}

/// One short fact. Returns whether it was selected.
fn fact(ui: &mut Ui, name: &str, value: &str, end: End) -> bool {
    let c = colors();
    let first = first(ui);
    let (sense, kind) = match end {
        End::Nothing => (Sense::hover(), egui::WidgetType::Label),
        End::List(_) => (Sense::click(), egui::WidgetType::Button),
        End::Page(_) => (Sense::click(), egui::WidgetType::Link),
    };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), sense);
    let said = format!("{name} · {value}");
    resp.widget_info(|| egui::WidgetInfo::labeled(kind, resp.enabled(), &said));
    if resp.gained_focus() {
        resp.scroll_to_me(None);
    }
    if let End::List(open) = end {
        ui.ctx()
            .accesskit_node_builder(resp.id, |node| node.set_expanded(open));
    }
    if ui.is_rect_visible(r) {
        if !matches!(end, End::Nothing) {
            choice_background(ui, r, &resp, false, Color32::TRANSPARENT);
        }
        let p = ui.painter();
        if !first {
            p.hline(r.x_range(), r.top(), Stroke::new(1_f32, c.edge));
        }
        let font = FontId::proportional(13.);
        let at = r.with_min_x(r.left() + 12.);
        chrome::line(
            p,
            at.with_max_x(r.left() + NAMES),
            name,
            font.clone(),
            c.muted,
        );
        let at = r.with_min_x(r.left() + NAMES).with_max_x(r.right() - 34.);
        chrome::line(p, at, value, font, c.fg);
        let icon = match end {
            End::Nothing => None,
            End::List(true) => Some(Icon::Down),
            End::List(false) => Some(Icon::Right),
            End::Page(_) => Some(Icon::Globe),
        };
        if let Some(icon) = icon {
            icon.draw(p, r.right_center() - vec2(17., 0.), 13., c.muted);
        }
    }
    match end {
        End::Nothing => false,
        End::List(_) => resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked(),
        End::Page(page) => resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(page)
            .clicked(),
    }
}

/// The list below a fact.
fn contents(ui: &mut Ui, lines: &[String], code: bool) {
    let margin = egui::Margin {
        left: NAMES as i8,
        right: 14,
        top: 0,
        bottom: 10,
    };
    Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 3.;
        for line in lines {
            let mut text = RichText::new(line).size(12.).color(colors().muted);
            if code {
                text = text.monospace();
            }
            ui.add(egui::Label::new(text).selectable(true).wrap());
        }
    });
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

/// Every name, by kind.
fn parts(details: &Details) -> Vec<String> {
    let parts = details.parts.iter().filter(|part| part.count > 0);
    let line = |part: &crate::plugins::Part| {
        let mut names = part.names.clone();
        if part.count > names.len() {
            names.push(format!("{} more", part.count - names.len()));
        }
        format!("{} · {}", part.kind, names.join(", "))
    };
    parts.map(line).collect()
}

/// Such as `1 command, 2 permissions`.
fn runs(permissions: &[String]) -> String {
    let hooks = permissions.iter().filter(|line| does(line) == "Runs");
    let hooks = hooks.count();
    let mut text = vec![];
    if hooks > 0 {
        text.push(model::count(hooks, "command"));
    }
    if permissions.len() > hooks {
        text.push(model::count(permissions.len() - hooks, "permission"));
    }
    text.join(", ")
}
